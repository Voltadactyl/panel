//! An SFTP server for the files of services, for programs such as FileZilla and WinSCP.
//!
//! People log in with their panel account, and a username such as ben.12 for service 12.

use std::{
    collections::HashMap,
    env,
    error::Error,
    net::IpAddr,
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use russh::{
    Channel, ChannelId, Disconnect, MethodKind, MethodSet,
    keys::{PrivateKey, decode_secret_key},
    server::{Auth, ChannelOpenHandle, Config, Handler, Msg, Response, Session, run_stream},
};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::{interval, sleep},
};

use crate::{
    AppState, activity::Log, auth::MAX_PASSWORD_BYTES, docker, members, secrets::Sealed, services,
    tunnel, two_factor,
};

/// Serves SFTP until the panel stops. An empty address turns it off.
pub async fn serve(state: AppState) -> Result<(), Box<dyn Error + Send + Sync>> {
    let address = env::var("VOLTADACTYL_SFTP_ADDR").unwrap_or_else(|_| "127.0.0.1:2022".into());
    if address.is_empty() {
        tracing::info!("SFTP is off");
        return Ok(());
    }
    serve_on(state, TcpListener::bind(address).await?).await
}

pub async fn serve_on(
    state: AppState,
    listener: TcpListener,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut config = Config::default();
    config.keys = vec![host_key(&state).await?];
    config.methods = MethodSet::from(&[MethodKind::Password][..]);
    // Slows down guessing passwords.
    config.auth_rejection_time = Duration::from_secs(2);
    config.auth_rejection_time_initial = Some(Duration::ZERO);
    config.max_auth_attempts = 4;
    config.max_channels = 20;
    config.inactivity_timeout = Some(Duration::from_secs(15 * 60));
    config.keepalive_interval = Some(Duration::from_secs(60));
    config.nodelay = true;
    let config = Arc::new(config);
    tracing::info!("serving SFTP on {}", listener.local_addr()?);
    let slots = Arc::new(Semaphore::new(100));
    loop {
        let slot = slots.clone().acquire_owned().await?;
        let Ok((socket, address)) = listener.accept().await else {
            sleep(Duration::from_secs(1)).await;
            continue;
        };
        let (state, config) = (state.clone(), config.clone());
        tokio::spawn(async move {
            let _slot = slot;
            if let Err(error) = welcome(state, config, socket, address.ip()).await {
                tracing::debug!(%error, "an SFTP connection ended");
            }
        });
    }
}

async fn welcome(
    state: AppState,
    config: Arc<Config>,
    socket: TcpStream,
    address: IpAddr,
) -> Result<(), russh::Error> {
    let is_in = Arc::new(AtomicBool::new(false));
    let visitor = Visitor {
        state,
        is_in: is_in.clone(),
        address,
        login: None,
        needs_code: None,
        channels: Vec::new(),
    };
    let too_late = sleep(Duration::from_secs(60));
    tokio::pin!(too_late);
    let start = run_stream(config, socket, visitor);
    let mut session = tokio::select! {
        session = start => session?,
        () = &mut too_late => return Ok(()),
    };
    tokio::select! {
        ended = &mut session => return ended,
        () = too_late => {}
    }
    // Otherwise strangers could keep all slots taken.
    if !is_in.load(Ordering::Relaxed) {
        let handle = session.handle();
        let _ = handle
            .disconnect(
                Disconnect::ByApplication,
                "Log in sooner.".into(),
                "en".into(),
            )
            .await;
        return Ok(());
    }
    session.await
}

async fn host_key(state: &AppState) -> Result<PrivateKey, Box<dyn Error + Send + Sync>> {
    let select = "SELECT private_key FROM sftp_key";
    let mut saved: Option<Sealed> = sqlx::query_scalar(select).fetch_optional(&state.db).await?;
    if saved.is_none() {
        sqlx::query("INSERT INTO sftp_key (private_key) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(Sealed(tunnel::new_key().await?))
            .execute(&state.db)
            .await?;
        saved = sqlx::query_scalar(select).fetch_optional(&state.db).await?;
    }
    Ok(decode_secret_key(&saved.ok_or("no SFTP key")?, None)?)
}

/// Someone who may use the files of a service.
#[derive(Clone)]
pub struct Login {
    pub user: i64,
    pub username: String,
    /// Changes with the password, which ends the connection.
    pub password_hash: String,
    service: i64,
}

impl Login {
    /// Whether the account still has access with the same password.
    async fn is_valid(&self, state: &AppState) -> bool {
        let same: Result<Option<bool>, _> =
            sqlx::query_scalar("SELECT password_hash = $2 FROM users WHERE id = $1")
                .bind(self.user)
                .bind(&self.password_hash)
                .fetch_optional(&state.db)
                .await;
        matches!(same, Ok(Some(true)))
            && members::still_may(&state.db, self.user, self.service, "files").await
    }
}

struct Visitor {
    state: AppState,
    is_in: Arc<AtomicBool>,
    address: IpAddr,
    login: Option<Login>,
    /// Someone who entered the right password, but still needs a code.
    needs_code: Option<Login>,
    channels: Vec<Channel<Msg>>,
}

/// Where people recently entered a code, with their password at that time. Programs open several
/// connections, and a code only works once.
type Known = HashMap<(i64, IpAddr), (String, Instant)>;

fn known() -> MutexGuard<'static, Known> {
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
    let mut known = KNOWN.lock().unwrap_or_else(|error| error.into_inner());
    known.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(4 * 60 * 60));
    known
}

fn ask_for_code(password_was_right: bool) -> Auth {
    Auth::Reject {
        proceed_with_methods: Some(MethodSet::from(&[MethodKind::KeyboardInteractive][..])),
        partial_success: password_was_right,
    }
}

impl Visitor {
    fn is_known(&self, login: &Login) -> bool {
        known()
            .get(&(login.user, self.address))
            .is_some_and(|(password, _)| *password == login.password_hash)
    }

    fn let_in(&mut self, login: Login) -> Auth {
        self.login = Some(login);
        self.is_in.store(true, Ordering::Relaxed);
        Auth::Accept
    }
}

/// Checks a username with the service behind it, such as `ben.12`, and the account's password.
/// There may be no such service, and then this takes just as long.
pub async fn check(
    state: &AppState,
    user: &str,
    service: Option<i64>,
    password: &str,
) -> Option<Login> {
    if password.len() > MAX_PASSWORD_BYTES {
        return None;
    }
    let (username, _) = user.rsplit_once('.').unwrap_or((user, ""));
    let found: Option<(i64, String, String)> =
        sqlx::query_as("SELECT id, username, password_hash FROM users WHERE username = $1")
            .bind(username.to_lowercase())
            .fetch_optional(&state.db)
            .await
            .ok()?;
    let hash = found.as_ref().map(|(_, _, hash)| hash.clone());
    // Also takes its time for accounts that don't exist.
    let password = password.to_owned();
    if !state.passwords.verify(password, hash).await.ok()? {
        return None;
    }
    let (user, username, password_hash) = found?;
    let login = Login {
        user,
        username,
        password_hash,
        service: service?,
    };
    login.is_valid(state).await.then_some(login)
}

impl Handler for Visitor {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        let service = user.rsplit_once('.').and_then(|(_, id)| id.parse().ok());
        let Some(login) = check(&self.state, user, service, password).await else {
            return Ok(Auth::reject());
        };
        match two_factor::is_on(&self.state.db, login.user).await {
            Ok(true) if !self.is_known(&login) => {
                self.needs_code = Some(login);
                Ok(ask_for_code(true))
            }
            Ok(_) => Ok(self.let_in(login)),
            Err(_) => Ok(Auth::reject()),
        }
    }

    /// Asks for the code of two-factor login, after the password.
    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _: &str,
        _: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        let Some(login) = self.needs_code.clone() else {
            return Ok(Auth::reject());
        };
        let Some(code) = response.and_then(|mut answers| answers.next()) else {
            return Ok(Auth::Partial {
                name: "".into(),
                instructions: "".into(),
                prompts: vec![("Two-factor code: ".into(), true)].into(),
            });
        };
        let code = String::from_utf8_lossy(&code);
        if two_factor::check(&self.state, login.user, &code)
            .await
            .is_err()
        {
            return Ok(ask_for_code(false));
        }
        known().insert(
            (login.user, self.address),
            (login.password_hash.clone(), Instant::now()),
        );
        Ok(self.let_in(login))
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.push(channel);
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let found = self.channels.iter().position(|channel| channel.id() == id);
        let (Some(index), Some(login), "sftp") = (found, self.login.clone(), name) else {
            return session.channel_failure(id);
        };
        let channel = self.channels.swap_remove(index);
        session.channel_success(id)?;
        let (state, handle) = (self.state.clone(), session.handle());
        tokio::spawn(async move {
            if let Err(reason) = connect(&state, &login, channel).await {
                tracing::warn!(reason, service = login.service, "SFTP failed");
                let _ = handle
                    .disconnect(Disconnect::ByApplication, reason, "en".into())
                    .await;
            }
        });
        Ok(())
    }
}

/// Connects someone to the files of the service they logged in for.
async fn connect(state: &AppState, login: &Login, channel: Channel<Msg>) -> Result<(), String> {
    let place = services::files(state, login.service)
        .await
        .map_err(|error| error.to_string())?;
    let docker = place
        .host
        .docker()
        .map_err(|_| "Wings has its own SFTP server for this service.")?;
    let (mut files, _) = docker::open_files(docker, &place.container).await?;
    Log::of(state, &login.username)
        .on(login.service)
        .write("Opened SFTP for", &place.name)
        .await;
    let mut channel = channel.into_stream();
    let recheck = async {
        let mut check = interval(Duration::from_secs(30));
        loop {
            check.tick().await;
            if !login.is_valid(state).await {
                break;
            }
        }
    };
    tokio::select! {
        // How it ends doesn't matter, because programs often just hang up.
        _ = copy_bidirectional(&mut channel, &mut files) => Ok(()),
        () = recheck => Err("You no longer have access.".into()),
    }
}

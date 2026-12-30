//! An SFTP server for the files of services, for programs such as FileZilla and WinSCP.
//!
//! People log in with their panel account, and a username such as ben.12 for service 12.

use std::{
    env,
    error::Error,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use russh::{
    Channel, ChannelId, Disconnect, MethodKind, MethodSet,
    keys::{PrivateKey, decode_secret_key},
    server::{Auth, ChannelOpenHandle, Config, Handler, Msg, Session, run_stream},
};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::{interval, sleep},
};

use crate::{
    AppState, activity::Log, auth::MAX_PASSWORD_BYTES, docker, members, secrets::Sealed, services,
    tunnel,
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
        let Ok((socket, _)) = listener.accept().await else {
            sleep(Duration::from_secs(1)).await;
            continue;
        };
        let (state, config) = (state.clone(), config.clone());
        tokio::spawn(async move {
            let _slot = slot;
            if let Err(error) = welcome(state, config, socket).await {
                tracing::debug!(%error, "an SFTP connection ended");
            }
        });
    }
}

async fn welcome(
    state: AppState,
    config: Arc<Config>,
    socket: TcpStream,
) -> Result<(), russh::Error> {
    let is_in = Arc::new(AtomicBool::new(false));
    let visitor = Visitor {
        state,
        is_in: is_in.clone(),
        login: None,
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

#[derive(Clone)]
struct Login {
    user: i64,
    username: String,
    /// Changes with the password, which ends the connection.
    password_hash: String,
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
    login: Option<Login>,
    channels: Vec<Channel<Msg>>,
}

impl Visitor {
    async fn check(&self, user: &str, password: &str) -> Option<Login> {
        if password.len() > MAX_PASSWORD_BYTES {
            return None;
        }
        let (username, service) = user.rsplit_once('.').unwrap_or((user, ""));
        let found: Option<(i64, String, String)> =
            sqlx::query_as("SELECT id, username, password_hash FROM users WHERE username = $1")
                .bind(username.to_lowercase())
                .fetch_optional(&self.state.db)
                .await
                .ok()?;
        let hash = found.as_ref().map(|(_, _, hash)| hash.clone());
        // Also takes its time for accounts that don't exist.
        let password = password.to_owned();
        if !self.state.passwords.verify(password, hash).await.ok()? {
            return None;
        }
        let (user, username, password_hash) = found?;
        let login = Login {
            user,
            username,
            password_hash,
            service: service.parse().ok()?,
        };
        login.is_valid(&self.state).await.then_some(login)
    }
}

impl Handler for Visitor {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.login = self.check(user, password).await;
        if self.login.is_none() {
            return Ok(Auth::reject());
        }
        self.is_in.store(true, Ordering::Relaxed);
        Ok(Auth::Accept)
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
    let (mut files, _) = docker::open_files(&place.docker, &place.container).await?;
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

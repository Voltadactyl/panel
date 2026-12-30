//! Reaches Docker on other servers, by forwarding its socket over SSH.

use std::{
    fs::{self, Permissions},
    io,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use bollard::{API_DEFAULT_VERSION, Docker};
use sqlx::PgPool;
use tokio::{
    io::AsyncReadExt,
    process::{Child, Command},
    sync::OnceCell,
    time::{Instant, sleep, timeout},
};

use crate::{auth::random_hex, error::ApiError, secrets::Sealed};

pub struct Address {
    pub host: String,
    pub port: i32,
    pub username: String,
    /// The server's identity. Empty the first time, when any identity is accepted.
    pub known_hosts: String,
}

/// A connection to a node's Docker, which lasts until this is dropped.
pub struct Tunnel {
    pub docker: Docker,
    pub known_hosts: String,
    ssh: Child,
    /// Where the node's Docker is on this server.
    pub socket: PathBuf,
}

impl Tunnel {
    pub async fn is_open(&mut self) -> bool {
        matches!(self.ssh.try_wait(), Ok(None))
            && matches!(
                timeout(Duration::from_secs(5), self.docker.ping()).await,
                Ok(Ok(_))
            )
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.socket);
    }
}

/// The panel's SSH key, in a folder that only the backend can open.
struct Keys {
    folder: PathBuf,
    public: String,
}

#[derive(Default)]
pub struct Tunnels {
    keys: OnceCell<Keys>,
}

impl Tunnels {
    pub async fn public_key(&self, db: &PgPool) -> Result<&str, ApiError> {
        Ok(&self.keys(db).await?.public)
    }

    async fn keys(&self, db: &PgPool) -> Result<&Keys, ApiError> {
        self.keys.get_or_try_init(|| load_keys(db)).await
    }

    /// Connects to a server, or says why that didn't work.
    pub async fn open(
        &self,
        db: &PgPool,
        address: &Address,
    ) -> Result<Result<Tunnel, String>, ApiError> {
        let folder = &self.keys(db).await?.folder;
        dial(folder, address).await.map_err(ApiError::internal)
    }
}

async fn load_keys(db: &PgPool) -> Result<Keys, ApiError> {
    let folder = std::env::temp_dir().join(format!("voltadactyl-{}", random_hex(8)?));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&folder)
        .map_err(ApiError::internal)?;

    let select = "SELECT private_key, public_key FROM ssh_key";
    let mut saved: Option<(Sealed, String)> = sqlx::query_as(select).fetch_optional(db).await?;
    if saved.is_none() {
        let (private, public) = generate(&folder).await.map_err(ApiError::internal)?;
        sqlx::query(
            "INSERT INTO ssh_key (private_key, public_key) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(Sealed(private))
        .bind(public)
        .execute(db)
        .await?;
        saved = sqlx::query_as(select).fetch_optional(db).await?;
    }
    let (private, public) = saved.ok_or(ApiError::internal("no SSH key"))?;
    let path = folder.join("key");
    fs::write(&path, &*private).map_err(ApiError::internal)?;
    fs::set_permissions(&path, Permissions::from_mode(0o600)).map_err(ApiError::internal)?;
    Ok(Keys { folder, public })
}

/// Makes a private key that isn't kept on disk.
pub async fn new_key() -> io::Result<String> {
    let name = random_hex(8).map_err(|_| io::Error::other("no randomness"))?;
    let folder = std::env::temp_dir().join(format!("voltadactyl-{name}"));
    fs::DirBuilder::new().mode(0o700).create(&folder)?;
    let made = generate(&folder).await;
    fs::remove_dir(&folder)?;
    Ok(made?.0)
}

async fn generate(folder: &Path) -> io::Result<(String, String)> {
    let path = folder.join("new");
    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "voltadactyl", "-f"])
        .arg(&path)
        .stdin(Stdio::null())
        .status()
        .await?;
    if !made.success() {
        return Err(io::Error::other("ssh-keygen failed"));
    }
    let public = path.with_extension("pub");
    let pair = (
        fs::read_to_string(&path)?,
        fs::read_to_string(&public)?.trim().to_owned(),
    );
    fs::remove_file(path)?;
    fs::remove_file(public)?;
    Ok(pair)
}

async fn dial(folder: &Path, address: &Address) -> io::Result<Result<Tunnel, String>> {
    let id = random_hex(6).map_err(|_| io::Error::other("no randomness"))?;
    let socket = folder.join(format!("{id}.sock"));
    let known_hosts = folder.join(format!("{id}.hosts"));
    fs::write(&known_hosts, &address.known_hosts)?;
    let checking = if address.known_hosts.is_empty() {
        "accept-new"
    } else {
        "yes"
    };

    let mut ssh = Command::new("ssh")
        // Ignores any SSH settings of the machine this runs on.
        .args(["-F", "/dev/null", "-N", "-T"])
        .args(["-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes"])
        .args(["-o", "ConnectTimeout=8", "-o", "ExitOnForwardFailure=yes"])
        .args(["-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3"])
        .args(["-o", "LogLevel=ERROR"])
        .args(["-o", &format!("StrictHostKeyChecking={checking}")])
        .arg("-o")
        .arg(format!("UserKnownHostsFile={}", known_hosts.display()))
        .arg("-i")
        .arg(folder.join("key"))
        .arg("-L")
        .arg(format!("{}:/var/run/docker.sock", socket.display()))
        .args(["-p", &address.port.to_string(), "-l", &address.username])
        .args(["--", &address.host])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;

    // The socket appears once the login has worked.
    let deadline = Instant::now() + Duration::from_secs(15);
    while !socket.exists() {
        if ssh.try_wait()?.is_some() || Instant::now() > deadline {
            let _ = ssh.kill().await;
            let mut reason = String::new();
            if let Some(mut stderr) = ssh.stderr.take() {
                stderr.read_to_string(&mut reason).await?;
            }
            let _ = fs::remove_file(&known_hosts);
            tracing::warn!(host = address.host, reason, "couldn't connect to a node");
            return Ok(Err(explain(&reason)));
        }
        sleep(Duration::from_millis(50)).await;
    }
    let identity = fs::read_to_string(&known_hosts)?;
    let _ = fs::remove_file(&known_hosts);

    let docker = async {
        Docker::connect_with_unix(&socket.to_string_lossy(), 120, API_DEFAULT_VERSION)?
            .negotiate_version()
            .await
    };
    match timeout(Duration::from_secs(10), docker).await {
        Ok(Ok(docker)) => Ok(Ok(Tunnel {
            docker,
            known_hosts: identity,
            ssh,
            socket,
        })),
        _ => {
            let _ = fs::remove_file(&socket);
            Ok(Err(
                "Logged in, but couldn't use Docker there. Check that it's installed and running, and that this user can use it.".into(),
            ))
        }
    }
}

fn explain(reason: &str) -> String {
    let message = if reason.contains("Permission denied") {
        "The server refused the panel's key. Run the command from the Add node page on it, as the same user."
    } else if reason.contains("IDENTIFICATION HAS CHANGED")
        || reason.contains("Host key verification failed")
    {
        "The server's identity has changed since it was added. If you reinstalled it, remove the node and add it again."
    } else if reason.contains("resolve hostname") {
        "Couldn't find a server with this address."
    } else if reason.contains("Connection refused") {
        "The server refused the connection. Check the SSH port."
    } else if reason.contains("forward") {
        "The server doesn't allow the panel to reach Docker through SSH. Check AllowStreamLocalForwarding in its SSH settings."
    } else {
        "The server didn't answer. Check its address, SSH port and firewall."
    };
    message.into()
}

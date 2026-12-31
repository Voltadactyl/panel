//! Reaches Docker on other servers, by forwarding its socket over SSH. Only nodes that were added
//! before all new ones got Wings still use this.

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
    /// What the server identified itself with when it was added.
    pub known_hosts: String,
}

/// A connection to a node's Docker, which lasts until this is dropped.
pub struct Tunnel {
    pub docker: Docker,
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
}

#[derive(Default)]
pub struct Tunnels {
    keys: OnceCell<Keys>,
}

impl Tunnels {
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

    let saved: Option<Sealed> = sqlx::query_scalar("SELECT private_key FROM ssh_key")
        .fetch_optional(db)
        .await?;
    let private = saved.ok_or(ApiError::internal("no SSH key"))?;
    let path = folder.join("key");
    fs::write(&path, &*private).map_err(ApiError::internal)?;
    fs::set_permissions(&path, Permissions::from_mode(0o600)).map_err(ApiError::internal)?;
    Ok(Keys { folder })
}

/// Makes a private key that isn't kept on disk.
pub async fn new_key() -> io::Result<String> {
    let name = random_hex(8).map_err(|_| io::Error::other("no randomness"))?;
    let folder = std::env::temp_dir().join(format!("voltadactyl-{name}"));
    fs::DirBuilder::new().mode(0o700).create(&folder)?;
    let made = generate(&folder).await;
    fs::remove_dir(&folder)?;
    made
}

async fn generate(folder: &Path) -> io::Result<String> {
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
    let key = fs::read_to_string(&path)?;
    fs::remove_file(path.with_extension("pub"))?;
    fs::remove_file(path)?;
    Ok(key)
}

async fn dial(folder: &Path, address: &Address) -> io::Result<Result<Tunnel, String>> {
    let id = random_hex(6).map_err(|_| io::Error::other("no randomness"))?;
    let socket = folder.join(format!("{id}.sock"));
    let known_hosts = folder.join(format!("{id}.hosts"));
    fs::write(&known_hosts, &address.known_hosts)?;

    let mut ssh = Command::new("ssh")
        // Ignores any SSH settings of the machine this runs on.
        .args(["-F", "/dev/null", "-N", "-T"])
        .args(["-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes"])
        .args(["-o", "ConnectTimeout=8", "-o", "ExitOnForwardFailure=yes"])
        .args(["-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3"])
        .args(["-o", "LogLevel=ERROR"])
        .args(["-o", "StrictHostKeyChecking=yes"])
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
    let _ = fs::remove_file(&known_hosts);

    let docker = async {
        Docker::connect_with_unix(&socket.to_string_lossy(), 120, API_DEFAULT_VERSION)?
            .negotiate_version()
            .await
    };
    match timeout(Duration::from_secs(10), docker).await {
        Ok(Ok(docker)) => Ok(Ok(Tunnel {
            docker,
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

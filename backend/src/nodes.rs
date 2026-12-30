use std::{
    collections::HashMap,
    error::Error,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bollard::Docker;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tokio::sync::{Mutex as AsyncMutex, OnceCell};

use crate::{
    AppState,
    activity::Log,
    auth::{CurrentUser, random_hex},
    docker,
    error::ApiError,
    remote,
    secrets::Sealed,
    tunnel::{Address, Tunnel, Tunnels},
    wings::{self, About, Desk, Wings},
};

/// The connections to every node's Docker.
pub struct Nodes {
    /// The panel's own server.
    pub local: i64,
    local_docker: OnceCell<Docker>,
    tunnels: Tunnels,
    remote: Mutex<HashMap<i64, Remote>>,
    pub desk: Arc<Desk>,
    /// For Wings, which can take its time with many files.
    client: reqwest::Client,
}

/// What runs the services of a node.
#[derive(Clone)]
pub enum Host {
    Docker(Docker),
    /// Only runs game servers from eggs.
    Wings(Wings),
}

const NOT_ON_WINGS: &str =
    "This node runs Wings, which only runs game servers from eggs. Choose another node.";

impl Host {
    pub fn docker(&self) -> Result<&Docker, ApiError> {
        match self {
            Self::Docker(docker) => Ok(docker),
            Self::Wings(_) => Err(ApiError::Conflict(NOT_ON_WINGS)),
        }
    }
}

#[derive(Clone)]
enum Remote {
    Online(Docker, Arc<AsyncMutex<Tunnel>>),
    Wings(Wings, About),
    Offline(String),
}

impl Nodes {
    pub async fn load(db: &PgPool) -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            local: sqlx::query_scalar("SELECT id FROM nodes WHERE host IS NULL")
                .fetch_one(db)
                .await?,
            local_docker: OnceCell::new(),
            tunnels: Tunnels::default(),
            remote: Mutex::default(),
            desk: Arc::default(),
            client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        })
    }

    fn remote(&self) -> MutexGuard<'_, HashMap<i64, Remote>> {
        self.remote
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// A node's Docker. Never waits for a connection to another server.
    pub async fn docker(&self, node: i64) -> Result<Docker, ApiError> {
        if node != self.local {
            return match self.remote().get(&node) {
                Some(Remote::Online(docker, _)) => Ok(docker.clone()),
                Some(Remote::Wings(..)) => Err(ApiError::Conflict(NOT_ON_WINGS)),
                _ => Err(ApiError::Unavailable(
                    "The node this service runs on is offline.",
                )),
            };
        }
        self.local_docker
            .get_or_try_init(docker::connect)
            .await
            .cloned()
            .map_err(|error| {
                tracing::error!(%error, "couldn't connect to Docker");
                ApiError::Unavailable(
                    "The panel can't reach Docker. Check that /var/run/docker.sock is mounted.",
                )
            })
    }

    /// What runs the services of a node, if it can be reached.
    pub async fn host(&self, node: i64) -> Result<Host, ApiError> {
        match self.wings(node) {
            Ok(wings) => Ok(Host::Wings(wings)),
            Err(_) => Ok(Host::Docker(self.docker(node).await?)),
        }
    }

    /// The Wings of a node, if it has that and can be reached.
    pub fn wings(&self, node: i64) -> Result<Wings, ApiError> {
        match self.remote().get(&node) {
            Some(Remote::Wings(wings, _)) => Ok(wings.clone()),
            _ => Err(ApiError::Unavailable("This node can't be reached.")),
        }
    }

    /// The socket of a node's Docker on the panel's own server.
    pub async fn socket(&self, node: i64) -> Option<PathBuf> {
        if node == self.local {
            let host = std::env::var("DOCKER_HOST").ok();
            let path = host.as_deref().unwrap_or("unix:///var/run/docker.sock");
            return path.strip_prefix("unix://").map(Into::into);
        }
        let Some(Remote::Online(_, tunnel)) = self.remote().get(&node).cloned() else {
            return None;
        };
        Some(tunnel.lock().await.socket.clone())
    }

    fn about(&self, node: i64) -> Option<About> {
        match self.remote().get(&node) {
            Some(Remote::Wings(_, about)) => Some(about.clone()),
            _ => None,
        }
    }

    /// Why a node is offline, if the panel knows.
    fn problem(&self, node: i64) -> Option<String> {
        match self.remote().get(&node) {
            Some(Remote::Offline(reason)) => Some(reason.clone()),
            _ => None,
        }
    }

    /// Reconnects to a node if its connection was lost.
    async fn check(&self, db: &PgPool, node: Row) {
        if node.has_wings {
            let state = match self.check_wings(db, node.id).await {
                Ok(state) => state,
                Err(error) => {
                    tracing::error!(%error, "couldn't load a node");
                    Remote::Offline("The panel couldn't load this node. Check its logs.".into())
                }
            };
            self.remote().insert(node.id, state);
            return;
        }
        let Some(address) = node.address() else {
            return;
        };
        let current = self.remote().get(&node.id).cloned();
        if let Some(Remote::Online(_, tunnel)) = current
            && tunnel.lock().await.is_open().await
        {
            return;
        }
        let state = match self.tunnels.open(db, &address).await {
            Ok(Ok(tunnel)) => online(tunnel),
            Ok(Err(reason)) => Remote::Offline(reason),
            Err(error) => {
                tracing::error!(?error, "couldn't open a tunnel");
                Remote::Offline("The panel couldn't start SSH. Check its logs.".into())
            }
        };
        self.remote().insert(node.id, state);
    }

    async fn check_wings(&self, db: &PgPool, node: i64) -> Result<Remote, sqlx::Error> {
        let address = find_wings(db, node).await?;
        let wings = Wings::new(address, self.client.clone(), self.desk.clone(), db.clone());
        Ok(match wings.about().await {
            Ok(about) => Remote::Wings(wings, about),
            Err(problem) => Remote::Offline(problem.into()),
        })
    }
}

async fn find_wings(db: &PgPool, node: i64) -> Result<wings::Address, sqlx::Error> {
    let query = format!("SELECT {} FROM wings WHERE node_id = $1", wings::COLUMNS);
    sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(node)
        .fetch_one(db)
        .await
}

/// The first node with Wings, if there is one.
pub async fn first_wings(db: &PgPool) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT node_id FROM wings JOIN nodes ON nodes.id = node_id ORDER BY nodes.name LIMIT 1",
    )
    .fetch_optional(db)
    .await
}

pub async fn has_wings(db: &PgPool, node: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM wings WHERE node_id = $1)")
        .bind(node)
        .fetch_one(db)
        .await
}

fn online(tunnel: Tunnel) -> Remote {
    Remote::Online(tunnel.docker.clone(), Arc::new(AsyncMutex::new(tunnel)))
}

/// Keeps the panel connected to every node, for as long as it runs.
pub async fn stay_connected(state: AppState) {
    loop {
        match all(&state.db).await {
            Ok(rows) => {
                state
                    .nodes
                    .remote()
                    .retain(|id, _| rows.iter().any(|row| row.id == *id));
                join_all(
                    rows.into_iter()
                        .map(|row| state.nodes.check(&state.db, row)),
                )
                .await;
                if let Err(error) = remote::check_logins(&state).await {
                    tracing::error!(?error, "couldn't check who uses SFTP on Wings");
                }
            }
            Err(error) => tracing::error!(%error, "couldn't load the nodes"),
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    name: String,
    host: Option<String>,
    port: i32,
    username: String,
    known_hosts: String,
    services: i64,
    bucket_id: Option<i64>,
    has_wings: bool,
    sftp_port: Option<i32>,
    wings_url: Option<String>,
}

impl Row {
    /// Where its Docker is reached over SSH, if that's how it works.
    fn address(&self) -> Option<Address> {
        if self.has_wings {
            return None;
        }
        Some(Address {
            host: self.host.clone()?,
            port: self.port,
            username: self.username.clone(),
            known_hosts: self.known_hosts.clone(),
        })
    }
}

async fn all(db: &PgPool) -> Result<Vec<Row>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, host, port, username, known_hosts, bucket_id,
                (SELECT count(*) FROM services WHERE node_id = nodes.id) AS services,
                wings.node_id IS NOT NULL AS has_wings, sftp_port, url AS wings_url
         FROM nodes LEFT JOIN wings ON wings.node_id = nodes.id
         ORDER BY host IS NOT NULL, name",
    )
    .fetch_all(db)
    .await
}

#[derive(Serialize)]
pub struct Node {
    id: i64,
    name: String,
    /// The panel's own server.
    local: bool,
    online: bool,
    /// Whether it only runs game servers from eggs, with Wings.
    wings: bool,
    /// The port of its own SFTP server, if it has Wings.
    sftp_port: Option<i32>,
    services: i64,
    cpus: Option<i64>,
    memory: Option<i64>,
    /// Only for admins, like everything below.
    address: Option<String>,
    docker_version: Option<String>,
    /// Such as "Wings 1.13.6".
    wings_version: Option<String>,
    /// The bucket for new backups. Nothing means the node itself.
    bucket_id: Option<i64>,
    error: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<Node>>, ApiError> {
    let describe = async |row: Row| {
        let about = match state.nodes.host(row.id).await {
            Ok(Host::Wings(_)) => state.nodes.about(row.id),
            Ok(Host::Docker(docker)) => {
                let info = tokio::time::timeout(Duration::from_secs(4), docker.info());
                let info = info.await.ok().and_then(Result::ok);
                info.map(|info| About {
                    name: String::new(),
                    cpus: info.ncpu,
                    memory: info.mem_total,
                    docker_version: info.server_version,
                })
            }
            Err(_) => None,
        };
        let online = about.is_some();
        let about = about.unwrap_or_default();
        let address = row
            .address()
            .map(|to| format!("{}@{}:{}", to.username, to.host, to.port))
            .or(row.wings_url);
        Node {
            error: (user.is_admin && !online).then(|| {
                state.nodes.problem(row.id).unwrap_or_else(|| {
                    if row.host.is_none() {
                        "The panel can't reach Docker.".into()
                    } else {
                        "Connecting…".into()
                    }
                })
            }),
            id: row.id,
            name: row.name,
            local: row.host.is_none(),
            wings: row.has_wings,
            sftp_port: row.sftp_port,
            online,
            services: row.services,
            bucket_id: row.bucket_id.filter(|_| user.is_admin),
            cpus: about.cpus,
            memory: about.memory,
            address: address.filter(|_| user.is_admin),
            docker_version: about.docker_version.filter(|_| user.is_admin),
            wings_version: Some(about.name).filter(|name| user.is_admin && !name.is_empty()),
        }
    };
    let rows = all(&state.db).await?;
    Ok(Json(join_all(rows.into_iter().map(describe)).await))
}

#[derive(Serialize)]
pub struct Key {
    /// The line that lets the panel in, for a server's authorized_keys file.
    authorized_key: String,
}

pub async fn key(State(state): State<AppState>) -> Result<Json<Key>, ApiError> {
    let key = state.nodes.tunnels.public_key(&state.db).await?;
    // The panel only forwards Docker's socket, so the key can't run commands.
    Ok(Json(Key {
        authorized_key: format!(r#"restrict,port-forwarding,command="false" {key}"#),
    }))
}

#[derive(Deserialize)]
pub struct NewNode {
    name: String,
    host: String,
    port: u16,
    username: String,
}

impl NewNode {
    fn validate(&self) -> Result<(), ApiError> {
        if !(1..=40).contains(&self.name.trim().chars().count()) {
            return Err(ApiError::Invalid("Use 1 to 40 characters for the name."));
        }
        // These are passed to ssh, so they can't look like options.
        let host_ok = (1..=253).contains(&self.host.len())
            && self
                .host
                .starts_with(|c: char| c.is_ascii_alphanumeric() || c == ':')
            && self
                .host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b));
        if !host_ok {
            return Err(ApiError::Invalid(
                "Enter the server's IP address or hostname, such as 203.0.113.10.",
            ));
        }
        if self.port == 0 {
            return Err(ApiError::Invalid("Enter a port from 1 to 65535."));
        }
        let user_ok = (1..=32).contains(&self.username.len())
            && self
                .username
                .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && self
                .username
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b));
        if !user_ok {
            return Err(ApiError::Invalid("Enter a username such as root."));
        }
        Ok(())
    }
}

/// Adds a server once the panel can use its Docker.
pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Json(new): Json<NewNode>,
) -> Result<StatusCode, ApiError> {
    new.validate()?;
    let address = Address {
        host: new.host.to_lowercase(),
        port: new.port.into(),
        username: new.username,
        known_hosts: String::new(),
    };
    let tunnel = state
        .nodes
        .tunnels
        .open(&state.db, &address)
        .await?
        .map_err(ApiError::Refused)?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO nodes (name, host, port, username, known_hosts)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(new.name.trim())
    .bind(address.host)
    .bind(address.port)
    .bind(address.username)
    .bind(&tunnel.known_hosts)
    .fetch_one(&state.db)
    .await
    .map_err(|error| ApiError::unique(error, "A node with this name already exists."))?;
    state.nodes.remote().insert(id, online(tunnel));
    log.write("Added node", new.name.trim()).await;
    Ok(StatusCode::CREATED)
}

#[derive(Deserialize)]
pub struct NewWings {
    name: String,
    /// Where the panel reaches it, such as `https://node.example.com:8080`.
    url: String,
    /// Where Wings reaches the panel.
    panel_url: String,
    /// Whether a proxy in front of Wings takes care of HTTPS.
    #[serde(default)]
    behind_proxy: bool,
    #[serde(default = "usual_sftp")]
    sftp_port: u16,
}

fn usual_sftp() -> u16 {
    2022
}

/// Checks an address without a path, and returns it in its shortest form.
fn read_url(text: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(text.trim()).ok()?;
    let is_plain = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some_and(|host| host.len() <= 253)
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none();
    is_plain.then_some(url)
}

fn write_url(url: &reqwest::Url) -> String {
    url.as_str().trim_end_matches('/').into()
}

impl NewWings {
    /// The addresses of Wings and of the panel.
    fn read(&self) -> Result<(String, String), ApiError> {
        if !(1..=40).contains(&self.name.trim().chars().count()) {
            return Err(ApiError::Invalid("Use 1 to 40 characters for the name."));
        }
        if self.sftp_port == 0 {
            return Err(ApiError::Invalid("Enter an SFTP port from 1 to 65535."));
        }
        let mut url = read_url(&self.url).ok_or(ApiError::Invalid(
            "Enter the address of Wings, such as https://node.example.com:8080.",
        ))?;
        // A proxy uses the usual port, and Wings itself 8080.
        let has_port =
            url.port().is_some() || self.url.trim().trim_end_matches('/').ends_with(":443");
        if !has_port && !self.behind_proxy {
            let _ = url.set_port(Some(8080));
        }
        let panel = read_url(&self.panel_url).ok_or(ApiError::Invalid(
            "Enter the address of the panel, such as https://panel.example.com.",
        ))?;
        Ok((write_url(&url), write_url(&panel)))
    }
}

#[derive(Serialize)]
pub struct Created {
    id: i64,
}

/// Adds a server with Wings, which still has to be installed there with the config from
/// [`show_wings`].
pub async fn create_wings(
    State(state): State<AppState>,
    log: Log,
    Json(new): Json<NewWings>,
) -> Result<(StatusCode, Json<Created>), ApiError> {
    let (url, panel_url) = new.read()?;
    let mut transaction = state.db.begin().await?;
    let id: i64 = sqlx::query_scalar("INSERT INTO nodes (name, host) VALUES ($1, $2) RETURNING id")
        .bind(new.name.trim())
        .bind(wings::host(&url))
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| ApiError::unique(error, "A node with this name already exists."))?;
    sqlx::query(
        "INSERT INTO wings (node_id, url, panel_url, behind_proxy, sftp_port, token_id, token)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(url)
    .bind(panel_url)
    .bind(new.behind_proxy)
    .bind(i32::from(new.sftp_port))
    .bind(random_hex(8)?)
    .bind(Sealed(random_hex(32)?))
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    log.write("Added node", new.name.trim()).await;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

#[derive(Serialize)]
pub struct Setup {
    /// What goes in `config.yml` on the node. It has the node's token.
    config: String,
    is_encrypted: bool,
    behind_proxy: bool,
    host: Option<String>,
}

/// What someone needs to install Wings on a node.
pub async fn show_wings(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Setup>, ApiError> {
    if !has_wings(&state.db, id).await? {
        return Err(ApiError::NotFound("This node doesn't run Wings."));
    }
    let address = find_wings(&state.db, id).await?;
    Ok(Json(Setup {
        config: address.config(),
        is_encrypted: address.url.starts_with("https://")
            && address.panel_url.starts_with("https://"),
        behind_proxy: address.behind_proxy,
        host: wings::host(&address.url),
    }))
}

/// Disconnects a server. Nothing on it changes.
pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    if id == state.nodes.local {
        return Err(ApiError::Conflict(
            "The panel runs on this server, so it can't be removed.",
        ));
    }
    let name: Option<String> = sqlx::query_scalar("DELETE FROM nodes WHERE id = $1 RETURNING name")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| match error.as_database_error() {
            Some(db) if db.is_foreign_key_violation() => {
                ApiError::Conflict("This node still has services or backups. Remove those first.")
            }
            _ => error.into(),
        })?;
    let name = name.ok_or(ApiError::NotFound("This node no longer exists."))?;
    state.nodes.remote().remove(&id);
    log.write("Removed node", &name).await;
    Ok(StatusCode::NO_CONTENT)
}

/// A node's name, for the activity log.
pub async fn name(db: &PgPool, id: i64) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT name FROM nodes WHERE id = $1")
        .bind(id)
        .fetch_one(db)
        .await
}

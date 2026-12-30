use std::{
    collections::HashMap,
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
    auth::CurrentUser,
    docker,
    error::ApiError,
    tunnel::{Address, Tunnel, Tunnels},
};

/// The connections to every node's Docker.
pub struct Nodes {
    /// The panel's own server.
    pub local: i64,
    local_docker: OnceCell<Docker>,
    tunnels: Tunnels,
    remote: Mutex<HashMap<i64, Remote>>,
}

#[derive(Clone)]
enum Remote {
    Online(Docker, Arc<AsyncMutex<Tunnel>>),
    Offline(String),
}

impl Nodes {
    pub async fn load(db: &PgPool) -> Result<Self, sqlx::Error> {
        Ok(Self {
            local: sqlx::query_scalar("SELECT id FROM nodes WHERE host IS NULL")
                .fetch_one(db)
                .await?,
            local_docker: OnceCell::new(),
            tunnels: Tunnels::default(),
            remote: Mutex::default(),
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

    /// Why a node is offline, if the panel knows.
    fn problem(&self, node: i64) -> Option<String> {
        match self.remote().get(&node) {
            Some(Remote::Offline(reason)) => Some(reason.clone()),
            _ => None,
        }
    }

    /// Reconnects to a node if its connection was lost.
    async fn check(&self, db: &PgPool, node: Row) {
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
}

impl Row {
    fn address(&self) -> Option<Address> {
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
                (SELECT count(*) FROM services WHERE node_id = nodes.id) AS services
         FROM nodes ORDER BY host IS NOT NULL, name",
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
    services: i64,
    cpus: Option<i64>,
    memory: Option<i64>,
    /// Only for admins, like everything below.
    address: Option<String>,
    docker_version: Option<String>,
    /// The bucket for new backups. Nothing means the node itself.
    bucket_id: Option<i64>,
    error: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<Node>>, ApiError> {
    let describe = async |row: Row| {
        let docker = state.nodes.docker(row.id).await;
        let info = match docker {
            Ok(docker) => tokio::time::timeout(Duration::from_secs(4), docker.info())
                .await
                .ok()
                .and_then(Result::ok),
            Err(_) => None,
        };
        let online = info.is_some();
        let info = info.unwrap_or_default();
        let address = row
            .address()
            .map(|to| format!("{}@{}:{}", to.username, to.host, to.port));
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
            online,
            services: row.services,
            bucket_id: row.bucket_id.filter(|_| user.is_admin),
            cpus: info.ncpu,
            memory: info.mem_total,
            address: address.filter(|_| user.is_admin),
            docker_version: info.server_version.filter(|_| user.is_admin),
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

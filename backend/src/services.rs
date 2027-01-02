mod on_wings;

pub use on_wings::{by_short, egg_for_wings, for_wings};

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bollard::{Docker, auth::DockerCredentials, query_parameters::RestartContainerOptions};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Row as _};
use tokio::{sync::Mutex as AsyncMutex, time::timeout};

use crate::{
    AppState,
    activity::Log,
    addons, allocations,
    auth::{CurrentUser, random_hex},
    backups, compose,
    compose::Stack,
    databases, disk, dns, docker, eggs,
    eggs::Egg,
    error::ApiError,
    github::{NewRepo, Repo, SOURCE, Source},
    members,
    nodes::{self, Host},
    players, properties, registries,
    secrets::Sealed,
    templates::{self, Detail, Env},
    wings::{self, Wings},
};

/// Something the panel is doing to a service, or the reason that starting it failed.
#[derive(Clone)]
enum Work {
    Busy(&'static str),
    Failed(String),
}

/// What the panel knows about services beyond the database.
#[derive(Default)]
pub struct Runtime {
    work: Mutex<HashMap<i64, Work>>,
    /// The output of builds that are still running.
    builds: Mutex<HashMap<i64, String>>,
    /// Builds take turns, because they can use everything a server has.
    build_turn: AsyncMutex<()>,
    /// The disk space that each container uses, in bytes.
    disks: Mutex<HashMap<String, u64>>,
    /// Why moving a service to another node failed.
    move_errors: Mutex<HashMap<i64, String>>,
    /// What the last install of services from eggs printed.
    installs: Mutex<HashMap<i64, String>>,
    /// Why the panel couldn't look for new commits.
    check_errors: Mutex<HashMap<i64, String>>,
}

/// The most of a build's output to keep, in bytes.
const MOST_LOG: usize = 200_000;

impl Runtime {
    fn work(&self) -> MutexGuard<'_, HashMap<i64, Work>> {
        self.work.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn builds(&self) -> MutexGuard<'_, HashMap<i64, String>> {
        self.builds
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn check_errors(&self) -> MutexGuard<'_, HashMap<i64, String>> {
        self.check_errors
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn disks(&self) -> MutexGuard<'_, HashMap<String, u64>> {
        self.disks.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn move_errors(&self) -> MutexGuard<'_, HashMap<i64, String>> {
        self.move_errors
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn installs(&self) -> MutexGuard<'_, HashMap<i64, String>> {
        self.installs
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn report(&self, id: i64, text: &str) {
        let mut builds = self.builds();
        let log = builds.entry(id).or_default();
        log.push_str(text);
        if log.len() > MOST_LOG {
            // Drops the oldest half, up to the end of a line.
            let half = log.ceil_char_boundary(log.len() / 2);
            let start = log[half..].find('\n').map_or(half, |end| half + end + 1);
            log.drain(..start);
        }
    }

    /// Claims a service, so that only one thing happens to it at a time.
    fn claim(self: &Arc<Self>, id: i64, doing: &'static str) -> Result<Claim, ApiError> {
        let mut work = self.work();
        if let Some(Work::Busy(_)) = work.get(&id) {
            return Err(ApiError::Conflict(
                "This service is still busy. Try again in a moment.",
            ));
        }
        work.insert(id, Work::Busy(doing));
        Ok(Claim {
            runtime: self.clone(),
            id,
        })
    }
}

impl Runtime {
    /// Waits while something else happens to a service, but not forever.
    pub async fn wait_until_free(&self, id: i64) {
        let is_busy = || matches!(self.work().get(&id), Some(Work::Busy(_)));
        let free = async {
            while is_busy() {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        };
        let _ = timeout(Duration::from_secs(60 * 60), free).await;
    }

    /// Whether anything happens to any service right now.
    pub fn is_busy(&self) -> bool {
        let work = self.work();
        work.values().any(|work| matches!(work, Work::Busy(_)))
    }

    /// Why the last thing that happened to a service failed, if it did.
    pub fn failure(&self, id: i64) -> Option<String> {
        match self.work().get(&id) {
            Some(Work::Failed(reason)) => Some(reason.clone()),
            _ => None,
        }
    }
}

/// Releases the service when dropped.
pub struct Claim {
    runtime: Arc<Runtime>,
    id: i64,
}

impl Claim {
    pub fn fail(self, message: String) {
        self.runtime.work().insert(self.id, Work::Failed(message));
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut work = self.runtime.work();
        if let Some(Work::Busy(_)) = work.get(&self.id) {
            work.remove(&self.id);
        }
    }
}

const COLUMNS: &str = "id, name, template, image, port, public_port, domain, env, container,
                       memory_mb, cpu_millis, disk_mb, suspended, node_id,
                       egg, installed, extra_ports, address, domain_id,
                       (SELECT name FROM nodes WHERE nodes.id = node_id) AS node_name,
                       (SELECT host FROM nodes WHERE nodes.id = node_id) AS node_host,
                       (SELECT image FROM sources WHERE service_id = services.id) AS built_image,
                       extract(epoch FROM created_at)::bigint AS created_at";

#[derive(Clone, sqlx::FromRow)]
struct Row {
    id: i64,
    name: String,
    template: String,
    image: String,
    port: i32,
    public_port: Option<i32>,
    domain: Option<String>,
    env: Sealed<Env>,
    container: String,
    memory_mb: Option<i32>,
    cpu_millis: Option<i32>,
    disk_mb: Option<i32>,
    suspended: bool,
    node_id: i64,
    /// Where it came from, if that's an egg.
    egg: Option<sqlx::types::Json<Egg>>,
    /// Whether the egg's own script has run.
    installed: bool,
    /// More public ports, for games from eggs.
    extra_ports: Vec<i32>,
    /// The name that players join with.
    address: Option<String>,
    /// The panel's domain that it's on, if any.
    domain_id: Option<i64>,
    node_name: String,
    node_host: Option<String>,
    /// The image the panel made, for services that are built from code.
    built_image: Option<String>,
    created_at: i64,
}

impl Row {
    /// Refuses to run a suspended service.
    fn check_active(&self) -> Result<(), ApiError> {
        if self.suspended {
            return Err(ApiError::Conflict(
                "This service is suspended. Unsuspend it first.",
            ));
        }
        Ok(())
    }

    /// Whether players of this game only need a name, because it looks up the port by itself.
    fn finds_port(&self) -> bool {
        let is_java = ["minecraft", "velocity", "bungeecord", "waterfall"];
        is_java.contains(&self.template.as_str())
            || self.egg.as_ref().is_some_and(|egg| egg.needs_eula)
    }

    /// What players enter to join, if it has a name.
    fn join(&self) -> Option<String> {
        let (address, port) = (self.address.as_ref()?, self.public_port?);
        Some(if self.finds_port() {
            address.clone()
        } else {
            format!("{address}:{port}")
        })
    }

    fn place(&self, docker: &Docker) -> Place {
        Place {
            host: Host::Docker(docker.clone()),
            container: self.container.clone(),
            name: self.name.clone(),
        }
    }

    /// The environment of a game from this egg.
    fn egg_env(&self, egg: &Egg) -> Env {
        egg.env(&self.env, self.port, self.memory_mb, &self.container)
    }

    fn spec(mut self) -> docker::Spec {
        if let Some(egg) = self.egg.take() {
            return self.egg_spec(&egg);
        }
        self.env.0.extend(templates::derived_env(
            &self.template,
            self.domain.as_deref(),
            self.public_port,
            self.memory_mb,
        ));
        // Many apps look here for the port to listen on.
        if self.template == GITHUB {
            let port = self.port.to_string();
            self.env.0.entry("PORT".into()).or_insert(port);
        }
        let template = templates::find(&self.template);
        let game = template.and_then(|template| template.game.as_ref());
        docker::Spec {
            open: game.map_or_else(
                || vec![format!("{}/tcp", self.port)],
                |game| game.ports.iter().map(|&port| port.into()).collect(),
            ),
            is_game: game.is_some(),
            same_ports: Vec::new(),
            user: None,
            stop: None,
            entrypoint: templates::entrypoint(&self.template),
            command: templates::command(&self.template, &self.env),
            data: template.and_then(|template| template.data),
            env: lines(&self.env),
            container: self.container,
            name: self.name,
            is_built: self.built_image.is_some(),
            login: None,
            image: self.built_image.unwrap_or(self.image),
            port: self.port,
            public_port: self.public_port,
            domain: self.domain,
            limits: docker::Limits {
                memory_mb: self.memory_mb,
                cpu_millis: self.cpu_millis,
            },
            is_suspended: self.suspended,
        }
    }

    fn egg_spec(self, egg: &Egg) -> docker::Spec {
        let mut same_ports = self.extra_ports.clone();
        same_ports.extend(self.public_port);
        docker::Spec {
            open: Vec::new(),
            same_ports,
            is_game: true,
            user: Some(eggs::USER),
            stop: eggs::stop(egg),
            entrypoint: None,
            command: None,
            data: Some(eggs::HOME),
            env: lines(&self.egg_env(egg)),
            container: self.container,
            name: self.name,
            is_built: false,
            login: None,
            image: self.image,
            port: self.port,
            public_port: None,
            domain: None,
            limits: docker::Limits {
                memory_mb: self.memory_mb,
                cpu_millis: self.cpu_millis,
            },
            is_suspended: self.suspended,
        }
    }

    fn describe(self, work: Option<&Work>, states: Option<&HashMap<String, String>>) -> Service {
        let (status, error) = match work {
            Some(Work::Busy(doing)) => (*doing, None),
            _ if self.suspended => ("suspended", None),
            Some(Work::Failed(message)) => ("failed", Some(message.clone())),
            None => match states {
                None => ("unknown", None),
                Some(states) => match states.get(&self.container).map(String::as_str) {
                    Some("running") => ("running", None),
                    Some("restarting") => ("crashing", None),
                    _ => ("stopped", None),
                },
            },
        };
        Service {
            join: self.join(),
            id: self.id,
            name: self.name,
            template: self.template,
            image: self.image,
            port: self.port,
            public_port: self.public_port,
            domain: self.domain,
            node: self.node_host.map(|_| self.node_name),
            created_at: self.created_at,
            status,
            error,
        }
    }
}

#[derive(Serialize)]
pub struct Service {
    id: i64,
    name: String,
    template: String,
    image: String,
    port: i32,
    public_port: Option<i32>,
    domain: Option<String>,
    /// What players enter to join, if it has a name.
    join: Option<String>,
    /// The name of the node it runs on, unless that's the panel's own server.
    node: Option<String>,
    /// Unix timestamp in seconds.
    created_at: i64,
    /// building, installing, starting, moving, reinstalling, backing_up, restoring, stopping, removing, running,
    /// crashing, stopped, suspended, failed or unknown.
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
struct WingsLogin {
    sftp_port: i32,
    /// What comes after someone's own username.
    name: String,
}

#[derive(Serialize)]
pub struct ServiceDetails {
    #[serde(flatten)]
    service: Service,
    node_id: i64,
    /// The address of the node, unless it's the panel's own server.
    node_host: Option<String>,
    /// How to log in to its files, if Wings does that.
    wings: Option<WingsLogin>,
    connection: Vec<Detail>,
    memory_mb: Option<i32>,
    cpus: Option<f64>,
    disk_mb: Option<i32>,
    /// How much disk space it uses, in bytes. Measured about once a minute.
    disk_used: Option<u64>,
    /// The environment as NAME=value lines, if it's not up to the template.
    variables: Option<String>,
    /// What was chosen for a game, by the names of its settings.
    settings: Env,
    /// The repository it's built from, if any.
    source: Option<Source>,
    /// The versions it can go back to, with the newest first.
    deploys: Vec<Deploy>,
    /// The Compose file it runs, if any.
    stack: Option<StackView>,
    /// Why the panel can't look for new commits.
    check_error: Option<String>,
    /// Why moving it to another node failed.
    move_error: Option<String>,
    /// The services that have databases on this one.
    used_by: Vec<String>,
    /// The name that players join with, also while it isn't used.
    address: Option<String>,
    /// Databases and games don't speak HTTP, so they can't have a domain.
    can_have_domain: bool,
    /// What the account that asks can do with it. Admins also have "admin".
    permissions: Vec<String>,
    /// "database", "app" or "game", if it's from a template.
    kind: Option<&'static str>,
    has_software: bool,
    /// Whether it keeps settings in a server.properties file.
    has_properties: bool,
    /// Whether the panel can show its players.
    has_players: bool,
    /// The name of the egg it's from.
    egg: Option<String>,
    /// What can be chosen for a game from an egg.
    egg_settings: Option<Vec<eggs::Setting>>,
    extra_ports: Vec<i32>,
    /// What the egg's script printed, until the panel restarts.
    install_log: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Deploy {
    id: i64,
    repo: String,
    commit: String,
    message: String,
    /// Unix timestamp in seconds.
    created_at: i64,
    /// Whether it's what runs now.
    is_current: bool,
}

#[derive(Serialize)]
pub struct StackView {
    file: Option<String>,
    main: String,
    error: Option<String>,
    log: String,
    parts: Vec<PartView>,
}

#[derive(Serialize)]
pub struct PartView {
    name: String,
    /// What Docker calls it, or "missing" if there's no container.
    state: String,
}

async fn find(state: &AppState, id: i64) -> Result<Row, ApiError> {
    let query = format!("SELECT {COLUMNS} FROM services WHERE id = $1");
    sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("This service no longer exists."))
}

/// What runs a service, and the name of its container there.
pub async fn locate(state: &AppState, id: i64) -> Result<(Host, String), ApiError> {
    let row = find(state, id).await?;
    Ok((state.nodes.host(row.node_id).await?, row.container))
}

/// Whether a service's container runs right now.
pub async fn is_up(state: &AppState, id: i64) -> Result<bool, ApiError> {
    let (host, container) = locate(state, id).await?;
    match host {
        Host::Docker(docker) => docker::is_running(&docker, &container)
            .await
            .map_err(ApiError::internal),
        Host::Wings(wings) => Ok(wings.is_running(&container).await?),
    }
}

/// Stops a service's container, wherever it is.
async fn stop_on(host: &Host, container: &str) -> Result<(), ApiError> {
    match host {
        Host::Docker(docker) => docker::stop(docker, container)
            .await
            .map_err(ApiError::internal),
        Host::Wings(wings) => Ok(wings.stop(container).await?),
    }
}

/// Checks that a service can get this command, without sending it.
pub async fn takes_command(state: &AppState, id: i64, command: &str) -> Result<(), ApiError> {
    let row = find(state, id).await?;
    check_command(&row, command).map(drop)
}

/// A service that nothing else can happen to in the meantime.
pub struct Claimed {
    pub host: Host,
    pub container: String,
    pub name: String,
    pub template: String,
    pub node_id: i64,
    pub claim: Claim,
}

pub async fn claim(state: &AppState, id: i64, doing: &'static str) -> Result<Claimed, ApiError> {
    let claim = state.runtime.claim(id, doing)?;
    // Loaded after claiming it, because it could have just moved.
    let row = find(state, id).await?;
    Ok(Claimed {
        host: state.nodes.host(row.node_id).await?,
        container: row.container,
        name: row.name,
        template: row.template,
        node_id: row.node_id,
        claim,
    })
}

/// The name of a service, also while its node is offline.
pub async fn name_of(state: &AppState, id: i64) -> Result<String, ApiError> {
    Ok(find(state, id).await?.name)
}

/// What a game server runs, by the names of its variables.
pub async fn software(state: &AppState, id: i64) -> Result<(String, Env), ApiError> {
    let row = find(state, id).await?;
    Ok((row.template, row.env.0))
}

/// The egg a service is from, if any.
pub async fn egg(state: &AppState, id: i64) -> Result<Option<Egg>, ApiError> {
    Ok(find(state, id).await?.egg.map(|egg| egg.0))
}

/// Changes the variables of a service, which replaces its container.
pub async fn change_env(
    state: &AppState,
    id: i64,
    edit: impl FnOnce(&mut Env) + Send + 'static,
) -> Result<(), ApiError> {
    change(state.clone(), id, move |row| edit(&mut row.env.0)).await
}

/// Where the files of a service are.
pub struct Place {
    pub host: Host,
    pub container: String,
    pub name: String,
}

/// Where the files of a service are, unless they're about to be moved or deleted.
pub async fn files(state: &AppState, id: i64) -> Result<Place, ApiError> {
    let row = find(state, id).await?;
    if let Some(Work::Busy("moving" | "removing" | "reinstalling" | "restoring")) =
        state.runtime.work().get(&id)
    {
        return Err(ApiError::Conflict(
            "This service is still busy. Try again in a moment.",
        ));
    }
    Ok(Place {
        host: state.nodes.host(row.node_id).await?,
        container: row.container,
        name: row.name,
    })
}

/// The name of a service on a node that can be reached.
pub async fn name(state: &AppState, id: i64) -> Result<String, ApiError> {
    let row = find(state, id).await?;
    state.nodes.host(row.node_id).await?;
    Ok(row.name)
}

/// The state of every container on a node, or nothing if it's offline.
async fn states(state: &AppState, node: i64) -> Option<HashMap<String, String>> {
    let docker = match state.nodes.host(node).await.ok()? {
        Host::Docker(docker) => docker,
        Host::Wings(wings) => return Some(states_of(&servers(&wings).await?)),
    };
    match timeout(Duration::from_secs(4), docker::states(&docker)).await {
        Ok(Ok(states)) => Some(states),
        Ok(Err(error)) => {
            tracing::error!(%error, node, "couldn't list containers");
            None
        }
        Err(_) => None,
    }
}

/// The servers on a node with Wings, or nothing if that doesn't answer soon.
async fn servers(wings: &Wings) -> Option<Vec<wings::Server>> {
    match timeout(Duration::from_secs(4), wings.servers()).await {
        Ok(Ok(servers)) => Some(servers),
        Ok(Err(problem)) => {
            tracing::warn!(?problem, "couldn't list the servers on Wings");
            None
        }
        Err(_) => None,
    }
}

/// The states of servers on Wings, in the words of Docker.
fn states_of(servers: &[wings::Server]) -> HashMap<String, String> {
    let state = |server: &wings::Server| match server.is_offline() {
        true => "exited",
        false => "running",
    };
    let servers = servers.iter();
    servers
        .map(|server| (server.uuid().into(), state(server).into()))
        .collect()
}

/// A game server that has a name to join with.
pub struct Addressed {
    pub id: i64,
    pub address: String,
    /// The panel's domain that it's on, if any.
    pub domain_id: Option<i64>,
    /// The address of its node, unless that's the panel's own server.
    pub host: Option<String>,
    pub port: i32,
    pub finds_port: bool,
}

/// The game servers that use a name, or only this one if it does.
pub async fn addressed(state: &AppState, id: Option<i64>) -> Result<Vec<Addressed>, ApiError> {
    let query = format!(
        "SELECT {COLUMNS} FROM services
         WHERE address IS NOT NULL AND public_port IS NOT NULL AND ($1 IS NULL OR id = $1)"
    );
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(id)
        .fetch_all(&state.db)
        .await?;
    let read = |row: Row| {
        Some(Addressed {
            finds_port: row.finds_port(),
            id: row.id,
            address: row.address?,
            domain_id: row.domain_id,
            host: row.node_host,
            port: row.public_port?,
        })
    };
    Ok(rows.into_iter().filter_map(read).collect())
}

/// Whether it's a game that players join directly.
fn can_have_address(row: &Row) -> bool {
    row.public_port.is_some() && (row.egg.is_some() || game(&row.template).is_some())
}

/// The game servers that could have a name but don't, with what they're called.
pub async fn without_address(state: &AppState) -> Result<Vec<(i64, String)>, ApiError> {
    let query = format!("SELECT {COLUMNS} FROM services WHERE address IS NULL ORDER BY id");
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .fetch_all(&state.db)
        .await?;
    let rows = rows.into_iter().filter(can_have_address);
    Ok(rows.map(|row| (row.id, row.name)).collect())
}

/// Changes the name that players join with, and returns what the service is called. The
/// container stays, because it doesn't know about this.
pub async fn set_address(
    state: &AppState,
    id: i64,
    address: Option<String>,
    domain_id: Option<i64>,
) -> Result<String, ApiError> {
    let row = find(state, id).await?;
    if address.is_some() && !can_have_address(&row) {
        return Err(ApiError::Conflict(
            "Only game servers with a public port can have an address.",
        ));
    }
    sqlx::query("UPDATE services SET address = $2, domain_id = $3 WHERE id = $1")
        .bind(id)
        .bind(address)
        .bind(domain_id)
        .execute(&state.db)
        .await
        .map_err(taken)?;
    Ok(row.name)
}

/// Where to find out what a running service uses. Wings measures that itself.
pub enum Measured {
    Docker(Docker),
    Wings(wings::Usage),
}

/// The same for all services of a node.
enum Known {
    Docker(Docker),
    Wings(HashMap<String, wings::Usage>),
}

/// A service whose container runs right now.
pub struct Running {
    pub id: i64,
    pub template: String,
    pub port: i32,
    pub container: String,
    pub source: Measured,
}

/// Every service that runs on a node that can be reached.
pub async fn running(state: &AppState) -> Result<Vec<Running>, ApiError> {
    let query = format!("SELECT {COLUMNS} FROM services");
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .fetch_all(&state.db)
        .await?;
    let nodes: HashSet<i64> = rows.iter().map(|row| row.node_id).collect();
    let load = async |node| {
        Some(match state.nodes.host(node).await.ok()? {
            Host::Docker(docker) => {
                let states = states(state, node).await?;
                (node, (states, Known::Docker(docker)))
            }
            Host::Wings(wings) => {
                let servers = servers(&wings).await?;
                let states = states_of(&servers);
                let usage = servers.into_iter();
                let usage = usage.map(|server| (server.uuid().to_owned(), server.utilization));
                (node, (states, Known::Wings(usage.collect())))
            }
        })
    };
    let nodes: HashMap<_, _> = join_all(nodes.into_iter().map(load))
        .await
        .into_iter()
        .flatten()
        .collect();
    let running = rows.into_iter().filter_map(|row| {
        let (states, known) = nodes.get(&row.node_id)?;
        if states.get(&row.container)? != "running" {
            return None;
        }
        Some(Running {
            id: row.id,
            template: row.template,
            port: row.port,
            source: match known {
                Known::Docker(docker) => Measured::Docker(docker.clone()),
                Known::Wings(usage) => Measured::Wings(usage.get(&row.container)?.clone()),
            },
            container: row.container,
        })
    });
    Ok(running.collect())
}

/// The services an account has access to. Error messages can hold details, so they're left out.
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<Service>>, ApiError> {
    // Read before the rest, so that what just finished isn't shown with details from before.
    let work = state.runtime.work().clone();
    let query = format!(
        "SELECT {COLUMNS} FROM services
         WHERE $1 OR id IN (SELECT service_id FROM members WHERE user_id = $2)
         ORDER BY name"
    );
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(user.is_admin)
        .bind(user.id)
        .fetch_all(&state.db)
        .await?;
    let nodes: HashSet<i64> = rows.iter().map(|row| row.node_id).collect();
    let state = &state;
    let states = nodes
        .into_iter()
        .map(async |node| (node, states(state, node).await));
    let states: HashMap<_, _> = join_all(states).await.into_iter().collect();
    Ok(Json(
        rows.into_iter()
            .map(|row| {
                let states = states.get(&row.node_id).and_then(Option::as_ref);
                let id = row.id;
                Service {
                    error: None,
                    ..row.describe(work.get(&id), states)
                }
            })
            .collect(),
    ))
}

pub async fn show(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<ServiceDetails>, ApiError> {
    let permissions = members::permissions(&state.db, &user, id).await?;
    // Read before the rest, so that what just finished isn't shown with details from before.
    let work = state.runtime.work().get(&id).cloned();
    let row = find(&state, id).await?;
    let query = format!("SELECT {SOURCE} FROM sources WHERE service_id = $1");
    let mut source: Option<Source> = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if let (Some(source), Some(log)) = (&mut source, state.runtime.builds().get(&id)) {
        source.log.clone_from(log);
        source.error = None;
    }
    let deploys = sqlx::query_as(
        "SELECT id, repo, commit, message, extract(epoch FROM created_at)::bigint AS created_at,
                image = (SELECT image FROM sources s WHERE s.service_id = $1) AS is_current
         FROM deploys WHERE service_id = $1 ORDER BY deploys.id DESC",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let stack = if row.template == compose::TEMPLATE {
        Some(show_stack(&state, &row).await?)
    } else {
        None
    };
    let used_by = databases::used_by(&state, id).await?;
    let move_error = state.runtime.move_errors().get(&id).cloned();
    let check_error = state.runtime.check_errors().get(&id).cloned();
    let can_have_domain = can_have_domain(&row.template);
    let address = row.address.clone();
    let connection = templates::connection(&row.template, &row.name, row.port, &row.env);
    let states = states(&state, row.node_id).await;
    let egg = row.egg.as_ref();
    let sftp_port: Option<i32> =
        sqlx::query_scalar("SELECT sftp_port FROM wings WHERE node_id = $1")
            .bind(row.node_id)
            .fetch_optional(&state.db)
            .await?;
    let wings = sftp_port.map(|sftp_port| WingsLogin {
        sftp_port,
        name: wings::short(&row.container).into(),
    });
    let install_log = state.runtime.installs().get(&id).cloned();
    let has_properties = egg.map_or_else(
        || properties::path(&row.template).is_some(),
        |egg| egg.has_properties(),
    );
    let of_egg = egg.map(|egg| egg.chosen(&row.image, &row.env));
    let of_game = |game: &templates::Game| {
        let names = game.settings.iter().map(|setting| setting.name);
        names
            .filter_map(|name| Some((name.into(), row.env.get(name)?.clone())))
            .collect()
    };
    let settings = of_egg.or_else(|| game(&row.template).map(of_game));
    let settings = settings.unwrap_or_default();
    let variables = is_custom(&row.template).then(|| write_variables(&row.env));
    let memory_mb = row.memory_mb;
    let disk_mb = row.disk_mb;
    let disk_used = state.runtime.disks().get(&row.container).copied();
    let cpus = row.cpu_millis.map(|millis| f64::from(millis) / 1000.0);
    let (node_id, node_host) = (row.node_id, row.node_host.clone());
    let mut details = ServiceDetails {
        wings,
        permissions: permissions.unwrap_or_default(),
        kind: match egg {
            Some(_) => Some("game"),
            None => templates::find(&row.template).map(|template| template.kind),
        },
        egg: egg.map(|egg| egg.name.clone()),
        egg_settings: egg.map(|egg| egg.settings()),
        extra_ports: row.extra_ports.clone(),
        install_log,
        has_software: addons::is_for(&row.template),
        has_properties,
        has_players: players::is_for(&row.template),
        service: row.describe(work.as_ref(), states.as_ref()),
        node_id,
        node_host,
        connection,
        memory_mb,
        cpus,
        disk_mb,
        disk_used,
        variables,
        settings,
        source,
        deploys,
        stack,
        check_error,
        move_error,
        used_by,
        address,
        can_have_domain,
    };
    // These hold passwords, or are about other services.
    if user.is_admin {
        details.permissions.push("admin".into());
    } else {
        details.connection.clear();
        details.variables = None;
        details.source = None;
        details.deploys.clear();
        if let Some(stack) = &mut details.stack {
            stack.file = None;
            stack.error = None;
            stack.log.clear();
        }
        details.check_error = None;
        details.move_error = None;
        details.used_by.clear();
        if details.egg_settings.take().is_some() {
            details.settings.clear();
        }
        if !details.permissions.iter().any(|one| one == "console") {
            details.install_log = None;
        }
    }
    Ok(Json(details))
}

/// The template of services that are built from a repository.
const GITHUB: &str = "github";

/// Whether an admin chooses the variables, instead of a template.
fn is_custom(template: &str) -> bool {
    matches!(template, "custom" | GITHUB | compose::TEMPLATE)
}

fn game(template: &str) -> Option<&'static templates::Game> {
    templates::find(template)?.game.as_ref()
}

fn can_have_domain(template: &str) -> bool {
    template != eggs::TEMPLATE
        && templates::find(template).is_none_or(|template| template.kind == "app")
}

/// How to reach a service from outside.
#[derive(Deserialize)]
pub struct Access {
    public_port: Option<u16>,
    #[serde(default)]
    domain: String,
    /// More ports for a game from an egg, such as `27016, 28016`.
    extra_ports: Option<String>,
}

impl Access {
    /// The extra ports to save, or nothing if they stay the same. They have to be free for this
    /// service, which has no id yet if it's new.
    async fn check_extra(
        &self,
        state: &AppState,
        node: i64,
        id: Option<i64>,
    ) -> Result<Option<Vec<i32>>, ApiError> {
        let text = match &self.extra_ports {
            None => return Ok(None),
            Some(text) if text.trim().is_empty() => return Ok(Some(Vec::new())),
            Some(text) => text,
        };
        let ports = allocations::read_ports(text)?;
        if ports.len() > 20 {
            return Err(ApiError::Invalid("Use at most 20 extra ports."));
        }
        let public_port = self.public_port.map(i32::from);
        if ports.iter().any(|port| Some(*port) == public_port) {
            return Err(ApiError::Invalid(
                "The public port is already open. Leave it out of the extra ports.",
            ));
        }
        let taken: Option<i32> = sqlx::query_scalar(
            "SELECT port FROM unnest($1::INTEGER[]) AS port
             WHERE NOT EXISTS (SELECT 1 FROM allocations a WHERE a.node_id = $2 AND a.port = port.port)
                OR EXISTS (SELECT 1 FROM services s
                           WHERE s.node_id = $2 AND s.id IS DISTINCT FROM $3
                             AND (s.public_port = port.port OR port.port = ANY(s.extra_ports)))
             LIMIT 1",
        )
        .bind(&ports)
        .bind(node)
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
        match taken {
            Some(port) => Err(ApiError::Refused(format!(
                "Port {port} isn't free on this node. Add it on the node's page, or use another one."
            ))),
            None => Ok(Some(ports)),
        }
    }

    /// The public port and domain to save.
    async fn check(
        &self,
        state: &AppState,
        template: &str,
        env: &Env,
        node: i64,
        id: Option<i64>,
    ) -> Result<(Option<i32>, Option<String>), ApiError> {
        if self.public_port == Some(0) {
            return Err(ApiError::Invalid("Enter a public port from 1 to 65535."));
        }
        let is_extra: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM services WHERE node_id = $1 AND $2 = ANY(extra_ports)
                                                     AND id IS DISTINCT FROM $3)",
        )
        .bind(node)
        .bind(self.public_port.map(i32::from))
        .bind(id)
        .fetch_one(&state.db)
        .await?;
        if is_extra {
            return Err(ApiError::Conflict(
                "Another service on this node already uses this public port.",
            ));
        }
        if game(template).is_some() || template == eggs::TEMPLATE {
            if templates::is_behind_proxy(env) {
                return Ok((None, None));
            }
            if self.public_port.is_none() {
                return Err(ApiError::Invalid(
                    "Choose a public port, so that players can join.",
                ));
            }
        }
        let domain = read_domain(&self.domain)?;
        if domain.is_some() {
            if !can_have_domain(template) {
                return Err(ApiError::Invalid(
                    "Only web apps can have a domain. Use a public port instead.",
                ));
            }
            let docker = state.nodes.docker(node).await?;
            if !docker::has_proxy(&docker)
                .await
                .map_err(ApiError::internal)?
            {
                return Err(ApiError::Conflict(
                    "Domains need Dokploy's proxy, which isn't running on this node.",
                ));
            }
        }
        Ok((self.public_port.map(i32::from), domain))
    }
}

/// Accepts a domain, or the address of a page on it, and returns the domain.
pub fn read_domain(text: &str) -> Result<Option<String>, ApiError> {
    let text = text.trim().to_lowercase();
    let domain = text
        .strip_prefix("https://")
        .or(text.strip_prefix("http://"))
        .unwrap_or(&text);
    let domain = domain.split('/').next().unwrap_or_default();
    if domain.is_empty() && text.is_empty() {
        return Ok(None);
    }
    let labels: Vec<&str> = domain.split('.').collect();
    let label_ok = |label: &&str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    // Certificates aren't issued for IP addresses here, and those end in a number.
    let is_name = labels.last().is_some_and(|last| {
        last.len() > 1 && last.starts_with(|first: char| first.is_ascii_lowercase())
    });
    if domain.len() > 253 || labels.len() < 2 || !is_name || !labels.iter().all(label_ok) {
        return Err(ApiError::Invalid("Enter a domain such as app.example.com."));
    }
    Ok(Some(domain.into()))
}

/// Says which value another service already uses, or that the port isn't allocated.
fn taken(error: sqlx::Error) -> ApiError {
    let message = match error.as_database_error().and_then(|db| db.constraint()) {
        Some("services_allocation_fkey") => {
            return ApiError::Conflict(
                "This port isn't allocated to the node. Add it on the node's page first.",
            );
        }
        Some("services_public_port_key") => {
            "Another service on this node already uses this public port."
        }
        Some("services_address_key") => "Another service already uses this address.",
        Some("services_domain_key") => "Another service already uses this domain.",
        _ => "A service with this name already exists.",
    };
    ApiError::unique(error, message)
}

/// How much of its node a service may use.
#[derive(Deserialize)]
pub struct Limits {
    memory_mb: Option<i32>,
    cpus: Option<f64>,
    disk_mb: Option<i32>,
}

impl Limits {
    /// The memory in MB and thousandths of CPU cores to save.
    fn check(&self) -> Result<(Option<i32>, Option<i32>), ApiError> {
        if self.disk_mb.is_some_and(|mb| mb < 64) {
            return Err(ApiError::Invalid("Use a disk limit of at least 64 MB."));
        }
        if self
            .memory_mb
            .is_some_and(|mb| !(64..=16 * 1024 * 1024).contains(&mb))
        {
            return Err(ApiError::Invalid("Use a memory limit of at least 64 MB."));
        }
        if self
            .cpus
            .is_some_and(|cpus| !(0.1..=1024.0).contains(&cpus))
        {
            return Err(ApiError::Invalid("Use a CPU limit of at least 0.1 cores."));
        }
        #[expect(clippy::cast_possible_truncation, reason = "checked above")]
        let millis = self.cpus.map(|cpus| (cpus * 1000.0).round() as i32);
        Ok((self.memory_mb, millis))
    }
}

#[derive(Deserialize)]
pub struct NewService {
    name: String,
    /// A template's id, or "custom" to use the image, port and variables below.
    template: String,
    /// The panel's own server if left out.
    node_id: Option<i64>,
    #[serde(flatten)]
    access: Access,
    #[serde(flatten)]
    limits: Limits,
    #[serde(default)]
    image: String,
    #[serde(default)]
    port: u16,
    /// One NAME=value per line.
    #[serde(default)]
    variables: String,
    /// What to choose for a game.
    #[serde(default)]
    settings: Env,
    #[serde(default)]
    accept_eula: bool,
    /// What to build, for the template "github".
    #[serde(default)]
    source: NewRepo,
    /// The file to run, for the template "compose".
    #[serde(default)]
    compose: String,
    /// The container in it that gets the domain and public port.
    #[serde(default)]
    main: String,
}

impl NewService {
    /// The image, port and environment to run.
    fn settings(&self, egg: Option<&Egg>) -> Result<(String, u16, Env), ApiError> {
        let name_ok = (1..=40).contains(&self.name.len())
            && !self.name.starts_with('-')
            && !self.name.ends_with('-')
            && self
                .name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !name_ok {
            return Err(ApiError::Invalid(
                "Use 1 to 40 lowercase letters, numbers or hyphens for the name. It can't start or end with a hyphen.",
            ));
        }
        if let Some(egg) = egg {
            if egg.eula().is_some() && !self.accept_eula {
                return Err(ApiError::Invalid("Accept the license agreement first."));
            }
            if self.limits.memory_mb.is_none() {
                return Err(NEEDS_MEMORY);
            }
            let (image, env) = egg.choose(&self.settings)?;
            // It listens on its public port.
            return Ok((image, self.access.public_port.unwrap_or(0), env));
        }
        if !is_custom(&self.template) {
            let template = templates::find(&self.template)
                .ok_or(ApiError::Invalid("This template doesn't exist."))?;
            let mut env = templates::new_env(template.id)?;
            if let Some(game) = &template.game {
                if game.eula.is_some() && !self.accept_eula {
                    return Err(ApiError::Invalid("Accept the license agreement first."));
                }
                env.extend(templates::read_settings(game, &self.settings)?);
            }
            return Ok((template.image.into(), template.port, env));
        }
        if self.template == "custom" && !is_image(&self.image) {
            return Err(ApiError::Invalid(
                "Enter an image such as nginx:latest, without spaces.",
            ));
        }
        if self.template == compose::TEMPLATE {
            let found = compose::check(&self.compose, &self.main, self.port)?;
            return Ok((found.image, found.port, read_variables(&self.variables)?));
        }
        if self.port == 0 {
            return Err(ApiError::Invalid("Enter a port from 1 to 65535."));
        }
        Ok((
            self.image.clone(),
            self.port,
            read_variables(&self.variables)?,
        ))
    }
}

/// Many eggs give this number to the game, which then doesn't start without one.
const NEEDS_MEMORY: ApiError = ApiError::Invalid("Enter a memory limit. This game needs one.");

/// Writes variables the way Docker takes them.
fn lines(env: &Env) -> Vec<String> {
    env.iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect()
}

pub fn is_image(text: &str) -> bool {
    (1..=255).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic())
}

fn write_variables(env: &Env) -> String {
    lines(env).join("\n")
}

fn read_variables(text: &str) -> Result<Env, ApiError> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            line.split_once('=')
                .filter(|(name, _)| !name.is_empty() && name.bytes().all(|b| b.is_ascii_graphic()))
                .filter(|(_, value)| !value.contains('\0'))
                .map(|(name, value)| (name.into(), value.into()))
                .ok_or(ApiError::Invalid(
                    "Write each variable on its own line, like NAME=value.",
                ))
        })
        .collect()
}

#[derive(Serialize)]
pub struct Created {
    id: i64,
}

pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Json(mut new): Json<NewService>,
) -> Result<(StatusCode, Json<Created>), ApiError> {
    let (egg_id, egg) = eggs::find(&state, &new.template).await?.unzip();
    let (image, port, env) = new.settings(egg.as_ref())?;
    if egg.is_some() {
        new.template = eggs::TEMPLATE.into();
    }
    let (memory_mb, cpu_millis) = new.limits.check()?;
    let stack = if new.template == compose::TEMPLATE {
        if memory_mb.or(cpu_millis).is_some() {
            return Err(LIMITS_IN_FILE);
        }
        let found = compose::check(&new.compose, &new.main, new.port)?;
        Some((std::mem::take(&mut new.compose), found.main))
    } else {
        None
    };
    let first_wings = nodes::first_wings(&state.db).await?;
    let node = match (new.node_id, &egg) {
        (Some(node), _) => node,
        (None, Some(_)) => first_wings.unwrap_or(state.nodes.local),
        (None, None) => state.nodes.local,
    };
    let is_wings = nodes::has_wings(&state.db, node).await?;
    on_wings::check(egg.as_ref(), is_wings, first_wings.is_some())?;
    let (public_port, domain) = new
        .access
        .check(&state, &new.template, &env, node, None)
        .await?;
    let extra_ports = match egg {
        Some(_) => new.access.check_extra(&state, node, None).await?,
        None => None,
    };
    state.nodes.host(node).await?;
    let source = if new.template == GITHUB {
        Some(new.source.check(Sealed(String::new())).await?)
    } else {
        None
    };
    let image = source.as_ref().map_or(image, |source| source.repo.clone());
    let container = if is_wings {
        wings::new_uuid()?
    } else {
        format!("voltadactyl-{}-{}", new.name, random_hex(4)?)
    };
    let query = format!(
        "INSERT INTO services (name, template, image, port, public_port, domain, env, container, node_id,
                               memory_mb, cpu_millis, disk_mb, egg, extra_ports, egg_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) RETURNING {COLUMNS}"
    );
    let mut transaction = state.db.begin().await?;
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(new.name)
        .bind(new.template)
        .bind(image)
        .bind(i32::from(port))
        .bind(public_port)
        .bind(domain)
        .bind(Sealed(env))
        .bind(container)
        .bind(node)
        .bind(memory_mb)
        .bind(cpu_millis)
        .bind(new.limits.disk_mb)
        .bind(egg.map(sqlx::types::Json))
        .bind(extra_ports.unwrap_or_default())
        .bind(egg_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(taken)?;
    let id = row.id;
    if let Some(source) = source {
        save_source(&mut transaction, id, source).await?;
    }
    if let Some((file, main)) = stack {
        save_stack(&mut transaction, id, file, &main).await?;
    }
    transaction.commit().await?;
    log.on(id).write("Added service", &row.name).await;
    if can_have_address(&row) {
        // It also works without one.
        if let Err(error) = dns::give(&state, id, &row.name).await {
            tracing::error!(?error, id, "couldn't give a service an address");
        }
    }
    start_in_background(&state, row)?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

async fn save_source(db: &mut PgConnection, id: i64, source: Repo) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO sources (service_id, repo, branch, dockerfile, token, auto_deploy,
                              build_command, start_command)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (service_id) DO UPDATE
         SET repo = $2, branch = $3, dockerfile = $4, token = $5, auto_deploy = $6,
             build_command = $7, start_command = $8",
    )
    .bind(id)
    .bind(source.repo)
    .bind(source.branch)
    .bind(source.dockerfile)
    .bind(source.token)
    .bind(source.auto_deploy)
    .bind(source.build_command)
    .bind(source.start_command)
    .execute(db)
    .await?;
    Ok(())
}

async fn find_source(state: &AppState, id: i64) -> Result<Repo, ApiError> {
    sqlx::query_as(
        "SELECT repo, branch, dockerfile, token, auto_deploy, build_command, start_command
         FROM sources WHERE service_id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound(
        "This service isn't built from a repository.",
    ))
}

/// A Compose file can have limits for each of its containers.
const LIMITS_IN_FILE: ApiError =
    ApiError::Invalid("Set memory and CPU limits in the Compose file itself.");

async fn save_stack(
    db: &mut PgConnection,
    id: i64,
    file: String,
    main: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO stacks (service_id, file, main) VALUES ($1, $2, $3)
         ON CONFLICT (service_id) DO UPDATE SET file = $2, main = $3",
    )
    .bind(id)
    .bind(Sealed(file))
    .bind(main)
    .execute(db)
    .await?;
    Ok(())
}

async fn find_stack(state: &AppState, id: i64) -> Result<(Sealed, String), ApiError> {
    sqlx::query_as("SELECT file, main FROM stacks WHERE service_id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("This service has no Compose file."))
}

async fn show_stack(state: &AppState, row: &Row) -> Result<StackView, ApiError> {
    let (file, main) = find_stack(state, row.id).await?;
    let (error, log): (Option<String>, String) =
        sqlx::query_as("SELECT error, log FROM stacks WHERE service_id = $1")
            .bind(row.id)
            .fetch_one(&state.db)
            .await?;
    let running = state.runtime.builds().get(&row.id).cloned();
    let found = match state.nodes.docker(row.node_id).await {
        Ok(docker) => docker::parts(&docker, &row.container)
            .await
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let missing = compose::names(&file)
        .into_iter()
        .filter(|name| !found.iter().any(|part| part.name == *name))
        .map(|name| (name, "missing".to_owned()));
    let parts = found
        .iter()
        .map(|part| (part.name.clone(), part.state.clone()));
    let mut parts: Vec<_> = parts
        .chain(missing)
        .map(|(name, state)| PartView { name, state })
        .collect();
    parts.sort_by(|a, b| (a.name != main, &a.name).cmp(&(b.name != main, &b.name)));
    Ok(StackView {
        error: error.filter(|_| running.is_none()),
        log: running.unwrap_or(log),
        file: Some(file.0),
        main,
        parts,
    })
}

/// Runs a service's Compose file, and saves how that went.
async fn run_stack(
    state: &AppState,
    docker: &Docker,
    row: &Row,
    newest: bool,
) -> Result<(), String> {
    let id = row.id;
    state.runtime.builds().insert(id, String::new());
    let work = async {
        let (file, main) = find_stack(state, id)
            .await
            .map_err(|_| "This service has no Compose file.".to_owned())?;
        let labels =
            docker::service_labels(&row.container, &row.name, row.domain.as_deref(), row.port);
        let stack = Stack {
            project: &row.container,
            file: &file,
            main: &main,
            port: row.port,
            public_port: row.public_port,
            env: &row.env,
            labels: labels.into_iter().collect(),
        };
        let shared = docker::Shared {
            name: &row.name,
            has_domain: row.domain.is_some(),
        };
        let logins = registries::config(state).await;
        let report = |text: &str| state.runtime.report(id, text);
        stack.run(docker, &logins, shared, newest, report).await
    };
    let result = work.await;
    let log = state.runtime.builds().remove(&id).unwrap_or_default();
    let saved = sqlx::query("UPDATE stacks SET error = $2, log = $3 WHERE service_id = $1")
        .bind(id)
        .bind(result.as_ref().err())
        .bind(log)
        .execute(&state.db)
        .await;
    if let Err(error) = saved {
        tracing::error!(%error, id, "couldn't save how a Compose file went");
    }
    result
}

/// Changes the containers of a service to match its Compose file and settings.
fn update_stack(state: &AppState, row: Row, newest: bool) -> Result<(), ApiError> {
    let claim = state.runtime.claim(row.id, "starting")?;
    let state = state.clone();
    tokio::spawn(async move {
        let Ok(docker) = state.nodes.docker(row.node_id).await else {
            return claim.fail("The panel can't reach this node.".into());
        };
        if let Err(reason) = run_stack(&state, &docker, &row, newest).await {
            tracing::warn!(reason, id = row.id, "couldn't run a Compose file");
            // The page of the service shows it, also if its main container still runs.
            if !docker::is_running(&docker, &row.container)
                .await
                .unwrap_or(false)
            {
                claim.fail(reason);
            }
        }
    });
    Ok(())
}

#[derive(Deserialize)]
pub struct NewStack {
    compose: String,
    #[serde(default)]
    main: String,
    /// Where the main container listens. Found in the file if left out.
    #[serde(default)]
    port: u16,
}

/// Changes a service's Compose file, and runs it.
pub async fn set_compose(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<NewStack>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    row.check_active()?;
    find_stack(&state, id).await?;
    let found = compose::check(&new.compose, &new.main, new.port)?;
    state.nodes.docker(row.node_id).await?;
    let claim = state.runtime.claim(id, "starting")?;
    let mut transaction = state.db.begin().await?;
    sqlx::query("UPDATE services SET image = $2, port = $3 WHERE id = $1")
        .bind(id)
        .bind(&found.image)
        .bind(i32::from(found.port))
        .execute(&mut *transaction)
        .await?;
    save_stack(&mut transaction, id, new.compose, &found.main).await?;
    transaction.commit().await?;
    drop(claim);
    update_stack(&state, find(&state, id).await?, false)?;
    log.write("Changed the Compose file of", &row.name).await;
    Ok(StatusCode::ACCEPTED)
}

/// Runs an earlier version of the code again, without building it.
pub async fn roll_back(
    State(state): State<AppState>,
    log: Log,
    Path((id, deploy)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    let mut row = find(&state, id).await?;
    row.check_active()?;
    let docker = state.nodes.docker(row.node_id).await?;
    let claim = state.runtime.claim(id, "starting")?;
    let found: Option<(String, String)> =
        sqlx::query_as("SELECT image, commit FROM deploys WHERE id = $1 AND service_id = $2")
            .bind(deploy)
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (image, commit) = found.ok_or(ApiError::NotFound("This version no longer exists."))?;
    if row.built_image.as_ref() == Some(&image) {
        return Err(ApiError::Conflict("This version already runs."));
    }
    if !docker::has_image(&docker, &image)
        .await
        .map_err(ApiError::internal)?
    {
        forget_deploys(&state, id, &[image]).await;
        return Err(ApiError::Conflict(
            "The image of this version was deleted from the node, so it can't run anymore.",
        ));
    }
    let short: String = commit.chars().take(7).collect();
    log.write("Rolled back", &format!("{} to {short}", row.name))
        .await;
    row.built_image = Some(image);
    tokio::spawn(async move {
        let _claim = claim;
        let result = docker::deploy(&docker, row.spec()).await;
        let saved = match result {
            Ok(()) => {
                sqlx::query(
                    "UPDATE sources SET commit = d.commit, message = d.message, image = d.image,
                                        recipe = d.recipe, deployed_at = now(), error = NULL
                     FROM deploys d WHERE d.id = $2 AND sources.service_id = $1",
                )
                .bind(id)
                .bind(deploy)
                .execute(&state.db)
                .await
            }
            Err(error) => {
                let reason = format!("Going back to {short} failed: {}", docker::explain(&error));
                sqlx::query("UPDATE sources SET error = $2 WHERE service_id = $1")
                    .bind(id)
                    .bind(reason)
                    .execute(&state.db)
                    .await
            }
        };
        if let Err(error) = saved {
            tracing::error!(%error, id, "couldn't save a rollback");
        }
    });
    Ok(StatusCode::ACCEPTED)
}

/// How many versions a service can go back to, besides the one that runs.
const KEPT_DEPLOYS: i64 = 5;

async fn forget_deploys(state: &AppState, id: i64, images: &[String]) {
    let forgotten = sqlx::query("DELETE FROM deploys WHERE service_id = $1 AND image = ANY($2)")
        .bind(id)
        .bind(images)
        .execute(&state.db)
        .await;
    if let Err(error) = forgotten {
        tracing::error!(%error, id, "couldn't forget old versions");
    }
}

/// Deletes the images of versions that don't run now, except for the newest ones.
async fn tidy_deploys(state: &AppState, docker: &Docker, id: i64, kept: i64) {
    let old: Result<Vec<String>, _> = sqlx::query_scalar(
        "SELECT image FROM deploys
         WHERE service_id = $1 AND image IS DISTINCT FROM
               (SELECT image FROM sources WHERE service_id = $1)
         ORDER BY id DESC OFFSET $2",
    )
    .bind(id)
    .bind(kept)
    .fetch_all(&state.db)
    .await;
    match old {
        Ok(old) => {
            for image in &old {
                docker::remove_image(docker, image).await;
            }
            forget_deploys(state, id, &old).await;
        }
        Err(error) => tracing::error!(%error, id, "couldn't load old versions"),
    }
}

/// Builds the newest version of the code and runs it. For a Compose file, it gets the newest
/// images.
pub async fn deploy(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    row.check_active()?;
    if row.template == compose::TEMPLATE {
        state.nodes.docker(row.node_id).await?;
        let name = row.name.clone();
        update_stack(&state, row, true)?;
        log.write("Updated the images of", &name).await;
        return Ok(StatusCode::ACCEPTED);
    }
    find_source(&state, id).await?;
    state.nodes.docker(row.node_id).await?;
    deploy_in_background(&state, id)?;
    log.write("Deployed service", &row.name).await;
    Ok(StatusCode::ACCEPTED)
}

/// Changes which code to use, and deploys it.
pub async fn set_source(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<NewRepo>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    row.check_active()?;
    let saved = find_source(&state, id).await?;
    let source = new.check(saved.token).await?;
    state.nodes.docker(row.node_id).await?;
    let claim = state.runtime.claim(id, "building")?;
    let mut transaction = state.db.begin().await?;
    sqlx::query("UPDATE services SET image = $2 WHERE id = $1")
        .bind(id)
        .bind(&source.repo)
        .execute(&mut *transaction)
        .await?;
    save_source(&mut transaction, id, source).await?;
    transaction.commit().await?;
    tokio::spawn(run_deploy(state, id, claim));
    log.write("Changed the repository of", &row.name).await;
    Ok(StatusCode::ACCEPTED)
}

fn deploy_in_background(state: &AppState, id: i64) -> Result<(), ApiError> {
    let claim = state.runtime.claim(id, "building")?;
    tokio::spawn(run_deploy(state.clone(), id, claim));
    Ok(())
}

/// Deploys a service and saves how that went.
async fn run_deploy(state: AppState, id: i64, claim: Claim) {
    let runtime = state.runtime.clone();
    runtime.builds().insert(id, String::new());
    let turn = runtime.build_turn.lock().await;
    let mut seen = None;
    let result = build_and_run(&state, id, &mut seen).await;
    drop(turn);

    let log = runtime.builds().get(&id).cloned().unwrap_or_default();
    let error = result.as_ref().err();
    let saved = sqlx::query(
        "UPDATE sources SET seen = coalesce($2, seen), error = $3, log = $4 WHERE service_id = $1
         RETURNING image",
    )
    .bind(id)
    .bind(seen)
    .bind(error)
    .bind(log)
    .fetch_optional(&state.db)
    .await;
    runtime.builds().remove(&id);
    let has_image = match saved {
        Ok(row) => row.is_some_and(|row| row.get::<Option<String>, _>("image").is_some()),
        Err(error) => {
            tracing::error!(%error, id, "couldn't save a deploy");
            true
        }
    };
    if let Err(message) = result {
        tracing::warn!(message, id, "a deploy failed");
        // Otherwise the version from before is still there.
        if !has_image {
            claim.fail(message);
        }
    }
}

async fn build_and_run(state: &AppState, id: i64, seen: &mut Option<String>) -> Result<(), String> {
    let internal = |error: ApiError| {
        tracing::error!(?error, id, "couldn't deploy");
        "Something went wrong in the panel. Check its logs.".to_owned()
    };
    let mut row = find(state, id).await.map_err(internal)?;
    let source = find_source(state, id).await.map_err(internal)?;
    let docker = state
        .nodes
        .docker(row.node_id)
        .await
        .map_err(|_| "The panel can't reach this node.")?;
    let report = |text: &str| state.runtime.report(id, text);

    report(&format!(
        "> Downloading {} ({})\n",
        source.repo, source.branch
    ));
    let code = source.fetch().await?;
    let (commit, message) = code.commit().await?;
    *seen = Some(commit.clone());
    report(&format!("{} {message}\n", &commit[..7]));

    let tag = random_hex(4).map_err(internal)?;
    let image = format!("{}:{tag}", row.container);
    let (dockerfile, recipe) = source.prepare(&code, &row.env)?;
    if let Some(recipe) = &recipe {
        report(&format!(
            "> No Dockerfile, so the panel made one for: {recipe}\n"
        ));
    }
    let files = code.pack(&dockerfile).map_err(|error| error.to_string())?;
    let logins = registries::logins(state).await;
    let build = docker::build(&docker, &image, &dockerfile, logins, files, report);
    timeout(Duration::from_secs(60 * 60), build)
        .await
        .map_err(|_| "The build took more than an hour, so it was stopped.")?
        .map_err(|error| docker::explain(&error))?;

    report("> Starting the new version\n");
    row.built_image = Some(image.clone());
    if let Err(error) = docker::deploy(&docker, row.spec()).await {
        docker::remove_image(&docker, &image).await;
        return Err(docker::explain(&error));
    }
    sqlx::query(
        "WITH new AS (
             INSERT INTO deploys (service_id, repo, commit, message, image, recipe)
             VALUES ($1, $5, $2, $3, $4, $6)
         )
         UPDATE sources SET commit = $2, message = $3, image = $4, recipe = $6, deployed_at = now()
         WHERE service_id = $1",
    )
    .bind(id)
    .bind(commit)
    .bind(message)
    .bind(image)
    .bind(source.repo)
    .bind(recipe)
    .execute(&state.db)
    .await
    .map_err(|error| internal(error.into()))?;
    tidy_deploys(state, &docker, id, KEPT_DEPLOYS).await;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Watched {
    service_id: i64,
    name: String,
    node_id: i64,
    seen: Option<String>,
    #[sqlx(flatten)]
    source: Repo,
}

/// Looks for new commits every minute. Unlike a webhook, this also works for panels that
/// GitHub can't reach, and there's nothing to set up.
pub async fn deploy_new_commits(state: AppState) {
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let watched: Result<Vec<Watched>, _> = sqlx::query_as(
            "SELECT service_id, name, node_id, seen, repo, branch, dockerfile, token, auto_deploy,
                    build_command, start_command
             FROM sources JOIN services ON services.id = service_id
             WHERE auto_deploy AND NOT suspended",
        )
        .fetch_all(&state.db)
        .await;
        match watched {
            Ok(watched) => {
                state
                    .runtime
                    .check_errors()
                    .retain(|id, _| watched.iter().any(|one| one.service_id == *id));
                join_all(watched.into_iter().map(|one| check_commit(&state, one))).await;
            }
            Err(error) => tracing::error!(%error, "couldn't load the repositories"),
        }
    }
}

async fn check_commit(state: &AppState, watched: Watched) {
    let id = watched.service_id;
    match watched.source.latest().await {
        Ok(commit) => {
            state.runtime.check_errors().remove(&id);
            let is_new = watched.seen.is_none_or(|seen| seen != commit);
            if is_new && state.nodes.docker(watched.node_id).await.is_ok() {
                // If it's busy, the next round gets it.
                if deploy_in_background(state, id).is_ok() {
                    Log::panel(state)
                        .on(id)
                        .write("Deployed a new commit of", &watched.name)
                        .await;
                }
            }
        }
        Err(reason) => {
            state.runtime.check_errors().insert(id, reason);
        }
    }
}

/// Measures the disk space of every service, and stops the ones that went over their limit.
pub async fn limit_disks(state: AppState) {
    loop {
        if let Err(error) = check_disks(&state).await {
            tracing::error!(?error, "couldn't check disk space");
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

async fn check_disks(state: &AppState) -> Result<(), ApiError> {
    let query = format!("SELECT {COLUMNS} FROM services");
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .fetch_all(&state.db)
        .await?;
    let mut nodes: HashMap<i64, Vec<Row>> = HashMap::new();
    for row in rows {
        nodes.entry(row.node_id).or_default().push(row);
    }
    let check = async |(node, rows): (i64, Vec<Row>)| {
        // It also stops people from using more than they may.
        if let Ok(wings) = state.nodes.wings(node) {
            for server in servers(&wings).await.unwrap_or_default() {
                let used = server.utilization.disk_bytes;
                state.runtime.disks().insert(server.uuid().into(), used);
            }
            return;
        }
        let Some(socket) = state.nodes.socket(node).await else {
            return;
        };
        let used = match disk::measure(&socket).await {
            Ok(used) => used,
            Err(error) => {
                tracing::warn!(%error, node, "couldn't measure disk space");
                return;
            }
        };
        for row in rows {
            let Some(usage) = used.get(&row.container) else {
                state.runtime.disks().remove(&row.container);
                continue;
            };
            state
                .runtime
                .disks()
                .insert(row.container.clone(), usage.bytes);
            let used = usage.bytes / (1024 * 1024);
            let limit = row
                .disk_mb
                .filter(|&limit| usage.is_running && used > limit.unsigned_abs().into());
            if let Some(limit) = limit {
                stop_full(state, &row, used, limit).await;
            }
        }
    };
    join_all(nodes.into_iter().map(check)).await;
    Ok(())
}

async fn stop_full(state: &AppState, row: &Row, used: u64, limit: i32) {
    // If it's busy, the next round gets it.
    let Ok(claim) = state.runtime.claim(row.id, "stopping") else {
        return;
    };
    let Ok(docker) = state.nodes.docker(row.node_id).await else {
        return;
    };
    match docker::stop(&docker, &row.container).await {
        Ok(()) => {
            claim.fail(format!(
                "It used {used} MB of disk space and its limit is {limit} MB, so the panel stopped it. \
                 Raise the limit, or start it and free up space within a minute."
            ));
            Log::panel(state)
                .on(row.id)
                .write("Reached the disk limit, so stopped", &row.name)
                .await;
        }
        Err(error) => tracing::error!(%error, id = row.id, "couldn't stop a full service"),
    }
}

/// Downloading an image can take minutes, so the request doesn't wait for it.
fn start_in_background(state: &AppState, row: Row) -> Result<(), ApiError> {
    if row.template == GITHUB && row.built_image.is_none() {
        return deploy_in_background(state, row.id);
    }
    if row.template == compose::TEMPLATE {
        return update_stack(state, row, false);
    }
    let doing = match row.egg {
        Some(_) if !row.installed => "installing",
        _ => "starting",
    };
    let claim = state.runtime.claim(row.id, doing)?;
    let state = state.clone();
    tokio::spawn(async move {
        let Ok(host) = state.nodes.host(row.node_id).await else {
            return claim.fail("The panel can't reach this node.".into());
        };
        let name = row.name.clone();
        if let Err(reason) = launch(&state, &host, row).await {
            tracing::error!(reason, name, "couldn't start a service");
            claim.fail(reason);
        }
    });
    Ok(())
}

/// Starts a service. Games from eggs are installed first if they aren't yet.
async fn launch(state: &AppState, host: &Host, row: Row) -> Result<(), String> {
    let explain = |error: bollard::errors::Error| docker::explain(&error);
    let docker = match host {
        Host::Docker(docker) => docker,
        Host::Wings(wings) => return on_wings::launch(state, wings, &row).await,
    };
    if row.template == compose::TEMPLATE {
        return run_stack(state, docker, &row, false).await;
    }
    let login = registries::login(state, &row.image).await;
    let Some(egg) = row.egg.clone() else {
        let spec = docker::Spec {
            login,
            ..row.spec()
        };
        return docker::start(docker, spec).await.map_err(explain);
    };
    if !row.installed {
        install(state, docker, &row, &egg).await?;
        sqlx::query("UPDATE services SET installed = TRUE WHERE id = $1")
            .bind(row.id)
            .execute(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(%error, id = row.id, "couldn't save an install");
                "Something went wrong in the panel. Check its logs."
            })?;
    }
    let spec = docker::Spec {
        login,
        ..row.clone().spec()
    };
    docker::prepare(docker, spec).await.map_err(explain)?;
    configure(docker, &row).await?;
    docker::start_again(docker, &row.container)
        .await
        .map_err(explain)
}

/// How long the script of an egg may take. Some games are large.
const INSTALL_TIME: Duration = Duration::from_secs(3 * 60 * 60);

async fn install(state: &AppState, docker: &Docker, row: &Row, egg: &Egg) -> Result<(), String> {
    let id = row.id;
    let show = |text: String| {
        state.runtime.installs().insert(id, text);
    };
    show(String::new());
    if let Some(install) = &egg.install {
        let env = lines(&row.egg_env(egg));
        let work = docker::install(docker, &row.container, install, env);
        let follow = async {
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                if let Ok(text) = docker::install_log(docker, &row.container).await
                    && !text.is_empty()
                {
                    show(text);
                }
            }
        };
        let done = tokio::select! {
            done = timeout(INSTALL_TIME, work) => done,
            () = follow => unreachable!("it never ends by itself"),
        };
        let Ok(done) = done else {
            let _ = docker::stop_install(docker, &row.container).await;
            return Err("Installing it took more than three hours, so it was stopped.".into());
        };
        let (code, mut text) = done?;
        // Many scripts end with an error although everything worked, so Pterodactyl goes on too.
        if let Some(code) = code.filter(|&code| code != 0) {
            text += &format!("\nThe install script ended with code {code}.");
        }
        show(text);
    }
    docker::give_files(docker, &row.container, eggs::USER).await
}

/// Prepares the files of a game from an egg for its next start.
async fn configure(docker: &Docker, row: &Row) -> Result<(), String> {
    let Some(egg) = &row.egg else { return Ok(()) };
    egg.configure(&row.place(docker), &row.egg_env(egg))
        .await
        .map_err(|error| match error {
            ApiError::Docker(reason) => reason,
            error => {
                tracing::error!(?error, id = row.id, "couldn't prepare a service's files");
                "The panel couldn't prepare its files.".into()
            }
        })
}

/// Runs a game from an egg with new settings. If that fails, it goes back to the old ones.
async fn replace_egg(state: &AppState, docker: &Docker, old: Row, new: Row) -> Result<(), String> {
    let explain = |error: bollard::errors::Error| docker::explain(&error);
    let container = &old.container;
    let found = docker::inspect(docker, container).await.map_err(explain)?;
    if found.is_none() {
        return Ok(());
    }
    if old.image != new.image {
        let login = registries::login(state, &new.image).await;
        docker::pull(docker, &new.image, login)
            .await
            .map_err(explain)?;
    }
    let was_running = docker::is_running(docker, container)
        .await
        .map_err(explain)?;
    docker::stop(docker, container).await.map_err(explain)?;
    let run = async |row: Row| {
        // While it's stopped, because games also write these files.
        configure(docker, &row).await?;
        docker::deploy(docker, row.spec()).await.map_err(explain)?;
        if was_running {
            docker::start_again(docker, container)
                .await
                .map_err(explain)?;
        }
        Ok(())
    };
    let result = run(new).await;
    if result.is_err()
        && let Err(reason) = run(old.clone()).await
    {
        tracing::error!(reason, id = old.id, "couldn't go back to the old settings");
    }
    result
}

pub async fn start(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    row.check_active()?;
    state.nodes.host(row.node_id).await?;
    let name = row.name.clone();
    start_in_background(&state, row)?;
    log.write("Started service", &name).await;
    Ok(StatusCode::ACCEPTED)
}

/// Deletes all data of a service and starts it again with the same settings.
pub async fn reinstall(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    row.check_active()?;
    let host = state.nodes.host(row.node_id).await?;
    let claim = state.runtime.claim(id, "reinstalling")?;
    // First, so that it's also installed again if this is cut short.
    sqlx::query("UPDATE services SET installed = FALSE WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    log.write("Reinstalled service", &row.name).await;
    tokio::spawn(async move {
        let work = async {
            let explain = |error| docker::explain(&error);
            match &host {
                Host::Docker(docker) => docker::remove(docker, &row.container)
                    .await
                    .map_err(explain)?,
                Host::Wings(wings) => on_wings::empty(wings, &row.container).await?,
            }
            if let Err(error) = databases::forget(&state, id).await {
                tracing::error!(%error, id, "couldn't forget the databases on a service");
            }
            // Without an image, the first deploy hasn't worked yet, so there's nothing to run.
            if row.template == GITHUB && row.built_image.is_none() {
                return Ok(());
            }
            let row = Row {
                installed: false,
                ..row
            };
            launch(&state, &host, row).await
        };
        if let Err(reason) = work.await {
            tracing::error!(reason, id, "couldn't reinstall a service");
            claim.fail(reason);
        }
    });
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
pub struct Move {
    node_id: i64,
    /// Ports belong to nodes, so it needs a new one.
    public_port: Option<u16>,
}

/// Moves a service with its data to another node.
pub async fn move_to(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<Move>,
) -> Result<StatusCode, ApiError> {
    let mut row = find(&state, id).await?;
    if new.node_id == row.node_id {
        return Err(ApiError::Conflict(
            "This service already runs on this node.",
        ));
    }
    if row.template == compose::TEMPLATE {
        return Err(ApiError::Conflict(
            "Services from a Compose file can't move to another node yet.",
        ));
    }
    if nodes::has_wings(&state.db, row.node_id).await?
        || nodes::has_wings(&state.db, new.node_id).await?
    {
        return Err(ApiError::Conflict(
            "Services can't move to or from a node with Wings yet.",
        ));
    }
    let from = state.nodes.docker(row.node_id).await?;
    let to = state.nodes.docker(new.node_id).await?;
    let access = Access {
        public_port: new.public_port,
        domain: row.domain.clone().unwrap_or_default(),
        extra_ports: None,
    };
    let (public_port, _) = access
        .check(&state, &row.template, &row.env, new.node_id, None)
        .await?;
    // Checked again when it's saved, but by then a lot of data has been copied.
    if let Some(port) = public_port {
        let is_free: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM allocations WHERE node_id = $1 AND port = $2)
                AND NOT EXISTS (SELECT 1 FROM services WHERE node_id = $1 AND public_port = $2)",
        )
        .bind(new.node_id)
        .bind(port)
        .fetch_one(&state.db)
        .await?;
        if !is_free {
            return Err(ApiError::Conflict("Choose a free port of the new node."));
        }
    }
    let claim = state.runtime.claim(id, "moving")?;
    state.runtime.move_errors().remove(&id);
    let node = nodes::name(&state.db, new.node_id).await?;
    log.write("Started moving", &format!("{} to {node}", row.name))
        .await;
    tokio::spawn(async move {
        let _claim = claim;
        let old = row.clone();
        row.public_port = public_port;
        if row.egg.is_some() {
            row.port = public_port.unwrap_or(row.port);
            row.extra_ports.clear();
        }
        let save = async {
            let saved = sqlx::query(
                "UPDATE services SET node_id = $2, public_port = $3, port = $4, extra_ports = $5
                 WHERE id = $1",
            )
            .bind(id)
            .bind(new.node_id)
            .bind(public_port)
            .bind(row.port)
            .bind(&row.extra_ports)
            .execute(&state.db)
            .await;
            saved.map(drop).map_err(|error| {
                tracing::error!(%error, id, "couldn't save a move");
                "The port or node was changed in the meantime.".to_owned()
            })
        };
        let login = registries::login(&state, &row.image).await;
        let moved = if row.egg.is_some() {
            move_egg(&from, &to, old, row.clone(), login, save).await
        } else {
            let spec = docker::Spec {
                login,
                ..row.clone().spec()
            };
            docker::transfer(&from, &to, spec, save).await
        };
        if moved.is_ok() {
            // Only the version that runs moved along.
            tidy_deploys(&state, &from, id, 0).await;
        }
        if let Err(reason) = moved {
            tracing::warn!(reason, id, "couldn't move a service");
            state.runtime.move_errors().insert(id, reason);
        }
    });
    Ok(StatusCode::ACCEPTED)
}

/// Moves a game from an egg, whose files have to get the new port while it's stopped.
async fn move_egg(
    from: &Docker,
    to: &Docker,
    old: Row,
    new: Row,
    login: Option<DockerCredentials>,
    save: impl Future<Output = Result<(), String>>,
) -> Result<(), String> {
    let explain = |error: bollard::errors::Error| docker::explain(&error);
    let container = &old.container;
    let exists = docker::inspect(from, container).await.map_err(explain)?;
    if exists.is_none() {
        return save.await;
    }
    let was_running = docker::is_running(from, container).await.map_err(explain)?;
    docker::stop(from, container).await.map_err(explain)?;
    let work = async {
        configure(from, &new).await?;
        let spec = docker::Spec {
            login,
            ..new.spec()
        };
        docker::transfer(from, to, spec, save).await
    };
    let result = work.await;
    let docker = match &result {
        Ok(()) => to,
        Err(_) => {
            if let Err(reason) = configure(from, &old).await {
                tracing::error!(reason, id = old.id, "couldn't put back a game's files");
            }
            from
        }
    };
    if was_running {
        let started = docker::start_again(docker, container).await;
        return result.and(started.map_err(explain));
    }
    result
}

/// Stops a service until it's unsuspended.
pub async fn suspend(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let host = state.nodes.host(row.node_id).await?;
    let _claim = state.runtime.claim(id, "stopping")?;
    stop_on(&host, &row.container).await?;
    set_suspended(&state, id, true).await?;
    sync(&state, &row).await;
    log.write("Suspended service", &row.name).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Lets a service run again. It stays stopped until someone starts it.
pub async fn unsuspend(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    set_suspended(&state, id, false).await?;
    sync(&state, &row).await;
    log.write("Unsuspended service", &row.name).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Tells Wings that something changed, if it has the service. It also asks for this before each
/// start, so it's fine if that doesn't work.
async fn sync(state: &AppState, row: &Row) {
    if let Ok(wings) = state.nodes.wings(row.node_id)
        && let Err(problem) = wings.sync(&row.container).await
    {
        tracing::warn!(?problem, id = row.id, "couldn't update a server on Wings");
    }
}

async fn set_suspended(state: &AppState, id: i64, suspended: bool) -> Result<(), ApiError> {
    sqlx::query("UPDATE services SET suspended = $2 WHERE id = $1")
        .bind(id)
        .bind(suspended)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Changes the domain and public port, which replaces the container.
pub async fn set_access(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(access): Json<Access>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let (public_port, domain) = access
        .check(&state, &row.template, &row.env, row.node_id, Some(id))
        .await?;
    let extra_ports = match row.egg {
        Some(_) => access.check_extra(&state, row.node_id, Some(id)).await?,
        None => None,
    };
    let extra_ports = extra_ports.unwrap_or_else(|| row.extra_ports.clone());
    if (public_port, &domain, &extra_ports) == (row.public_port, &row.domain, &row.extra_ports) {
        return Ok(StatusCode::NO_CONTENT);
    }
    let name = row.name;
    change(state, id, move |row| {
        row.public_port = public_port;
        row.domain = domain;
        row.extra_ports = extra_ports;
        if row.egg.is_some() {
            row.port = public_port.unwrap_or(row.port);
        }
    })
    .await?;
    log.write("Changed the access of", &name).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Settings {
    #[serde(flatten)]
    limits: Limits,
    /// Replaces all variables, for services that let you choose them.
    variables: Option<String>,
    /// What to choose for a game.
    #[serde(default)]
    settings: Env,
}

/// Changes the limits and environment, which replaces the container.
pub async fn set_settings(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<Settings>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let (memory_mb, cpu_millis) = new.limits.check()?;
    if row.template == compose::TEMPLATE && memory_mb.or(cpu_millis).is_some() {
        return Err(LIMITS_IN_FILE);
    }
    let mut env = match &new.variables {
        Some(text) if is_custom(&row.template) => read_variables(text)?,
        _ => row.env.0.clone(),
    };
    let mut image = row.image.clone();
    if let Some(egg) = &row.egg {
        if memory_mb.is_none() {
            return Err(NEEDS_MEMORY);
        }
        let mut chosen = egg.chosen(&row.image, &row.env);
        chosen.extend(new.settings);
        (image, env) = egg.choose(&chosen)?;
    } else if let Some(game) = game(&row.template) {
        // What's left out stays the way it is.
        let mut chosen = row.env.0.clone();
        chosen.extend(new.settings);
        env.extend(templates::read_settings(game, &chosen)?);
    }
    // The panel checks this one itself, so the container can stay.
    if new.limits.disk_mb != row.disk_mb {
        sqlx::query("UPDATE services SET disk_mb = $2 WHERE id = $1")
            .bind(id)
            .bind(new.limits.disk_mb)
            .execute(&state.db)
            .await?;
        sync(&state, &row).await;
        log.write("Changed the disk limit of", &row.name).await;
    }
    if (memory_mb, cpu_millis, &env, &image)
        == (row.memory_mb, row.cpu_millis, &row.env.0, &row.image)
    {
        return Ok(StatusCode::NO_CONTENT);
    }
    change(state, id, move |row| {
        row.memory_mb = memory_mb;
        row.cpu_millis = cpu_millis;
        row.env.0 = env;
        row.image = image;
        if templates::is_behind_proxy(&row.env) {
            row.public_port = None;
        }
    })
    .await?;
    log.write("Changed the settings of", &row.name).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Saves new settings for a service once its container runs with them.
async fn change(
    state: AppState,
    id: i64,
    edit: impl FnOnce(&mut Row) + Send + 'static,
) -> Result<(), ApiError> {
    let claim = state.runtime.claim(id, "starting")?;
    // A task of its own, so that a closed browser tab can't stop it halfway.
    let work = async move {
        let claim = claim;
        let mut row = find(&state, id).await?;
        let host = state.nodes.host(row.node_id).await?;
        let old = row.clone();
        edit(&mut row);
        let mut transaction = state.db.begin().await?;
        save(&mut transaction, &row).await?;
        let docker = match host {
            Host::Docker(docker) => docker,
            Host::Wings(wings) => {
                // Wings asks the panel for the new settings, so they have to be there first.
                transaction.commit().await?;
                let Err(reason) = on_wings::apply(&wings, &row).await else {
                    return Ok(());
                };
                save(&mut *state.db.acquire().await?, &old).await?;
                // It was running, because otherwise there's little that can go wrong.
                let back = async {
                    wings.stop(&old.container).await?;
                    wings.sync(&old.container).await?;
                    wings.start(&old.container).await
                };
                if let Err(reason) = back.await {
                    tracing::error!(reason, id, "couldn't go back to the old settings");
                }
                return Err(ApiError::Docker(reason));
            }
        };
        if row.template == compose::TEMPLATE {
            transaction.commit().await?;
            let is_running = docker::is_running(&docker, &row.container)
                .await
                .map_err(ApiError::internal)?;
            drop(claim);
            // One that's stopped gets the changes when it starts.
            return if is_running {
                update_stack(&state, row, false)
            } else {
                Ok(())
            };
        }
        // Only saved once the new container runs, because a failure brings back the old one.
        if row.egg.is_some() {
            replace_egg(&state, &docker, old, row)
                .await
                .map_err(ApiError::Docker)?;
            transaction.commit().await?;
            return Ok(());
        }
        docker::replace(&docker, row.spec())
            .await
            .map_err(|error| {
                tracing::error!(%error, id, "couldn't replace a container");
                ApiError::Docker(docker::explain(&error))
            })?;
        transaction.commit().await?;
        Ok(())
    };
    tokio::spawn(work).await.map_err(ApiError::internal)?
}

/// Saves what someone can change about a service.
async fn save(db: &mut PgConnection, row: &Row) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE services SET public_port = $2, domain = $3, env = $4, memory_mb = $5,
                             cpu_millis = $6, image = $7, port = $8, extra_ports = $9
         WHERE id = $1",
    )
    .bind(row.id)
    .bind(row.public_port)
    .bind(&row.domain)
    .bind(&row.env)
    .bind(row.memory_mb)
    .bind(row.cpu_millis)
    .bind(&row.image)
    .bind(row.port)
    .bind(&row.extra_ports)
    .execute(db)
    .await
    .map_err(taken)?;
    Ok(())
}

pub async fn stop(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let host = state.nodes.host(row.node_id).await?;
    let _claim = state.runtime.claim(id, "stopping")?;
    stop_on(&host, &row.container).await?;
    log.write("Stopped service", &row.name).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn restart(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    row.check_active()?;
    let host = state.nodes.host(row.node_id).await?;
    if row.egg.is_some() {
        let _claim = state.runtime.claim(id, "starting")?;
        let name = row.name.clone();
        stop_on(&host, &row.container).await?;
        launch(&state, &host, row).await.map_err(ApiError::Docker)?;
        log.write("Restarted service", &name).await;
        return Ok(StatusCode::NO_CONTENT);
    }
    let docker = host.docker()?;
    if row.template == compose::TEMPLATE {
        {
            let _claim = state.runtime.claim(id, "stopping")?;
            docker::stop(docker, &row.container)
                .await
                .map_err(ApiError::internal)?;
        }
        log.write("Restarted service", &row.name).await;
        update_stack(&state, row, false)?;
        return Ok(StatusCode::NO_CONTENT);
    }
    let _claim = state.runtime.claim(id, "starting")?;
    docker
        .restart_container(&row.container, None::<RestartContainerOptions>)
        .await
        .map_err(ApiError::internal)?;
    log.write("Restarted service", &row.name).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes the service with all of its data.
pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let host = state.nodes.host(row.node_id).await?;
    let _claim = state.runtime.claim(id, "removing")?;
    databases::remove_all(&state, id).await?;
    backups::remove_all(&state, id).await?;
    match &host {
        Host::Docker(docker) => {
            docker::remove(docker, &row.container)
                .await
                .map_err(ApiError::internal)?;
            if let Some(image) = &row.built_image {
                tidy_deploys(&state, docker, id, 0).await;
                docker::remove_image(docker, image).await;
            }
        }
        Host::Wings(wings) => wings.delete(&row.container).await?,
    }
    sqlx::query("DELETE FROM services WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    log.write("Removed service", &row.name).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Command {
    command: String,
}

impl Command {
    pub fn new(command: String) -> Self {
        Self { command }
    }
}

#[derive(Serialize)]
pub struct Answer {
    /// What the game answered. Some games only answer in their output.
    text: String,
}

/// Gives a command to a game server, like someone at its console.
pub async fn command(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<Command>,
) -> Result<Json<Answer>, ApiError> {
    let row = find(&state, id).await?;
    let text = send_command(&state, &row, &new.command).await?;
    let target = format!("{} on {}", new.command.trim(), row.name);
    log.write("Ran command", &target).await;
    Ok(Json(Answer { text }))
}

/// Gives a command to a game server and returns its answer.
pub async fn run_command(state: &AppState, id: i64, command: &str) -> Result<String, ApiError> {
    let row = find(state, id).await?;
    send_command(state, &row, command).await
}

const NOT_RUNNING: ApiError = ApiError::Conflict("It isn't running. Start it first.");

async fn send_command(state: &AppState, row: &Row, command: &str) -> Result<String, ApiError> {
    let command = check_command(row, command)?;
    let docker = match state.nodes.host(row.node_id).await? {
        Host::Docker(docker) => docker,
        Host::Wings(wings) => {
            if !wings.is_running(&row.container).await? {
                return Err(NOT_RUNNING);
            }
            wings.command(&row.container, command.text).await?;
            return Ok(String::new());
        }
    };
    let Some(script) = command.script else {
        let is_running = docker::is_running(&docker, &row.container)
            .await
            .map_err(ApiError::internal)?;
        if !is_running {
            return Err(NOT_RUNNING);
        }
        docker::type_in(&docker, &row.container, command.text)
            .await
            .map_err(ApiError::internal)?;
        // The game only answers in its output.
        return Ok(String::new());
    };
    let env = vec![format!("COMMAND={}", command.text)];
    docker::run(&docker, &row.container, script, env)
        .await
        .map_err(|reason| ApiError::Docker(format!("{} said: {reason}", row.name)))
}

/// A command for a game, and the script that passes it on.
struct Checked<'a> {
    text: &'a str,
    /// Nothing for games that read commands from their terminal.
    script: Option<&'static str>,
}

fn check_command<'a>(row: &Row, command: &'a str) -> Result<Checked<'a>, ApiError> {
    let game = game(&row.template);
    if game.is_none() && row.egg.is_none() {
        return Err(ApiError::Conflict("Only game servers take commands."));
    }
    let text = command.trim();
    if text.is_empty() || text.len() > 1000 || text.contains(char::is_control) {
        return Err(ApiError::Invalid(
            "Enter one command of up to 1000 characters.",
        ));
    }
    Ok(Checked {
        text,
        script: game.map(|game| game.console),
    })
}

#[derive(Serialize)]
pub struct Logs {
    text: String,
}

pub async fn logs(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Logs>, ApiError> {
    let row = find(&state, id).await?;
    let text = match state.nodes.host(row.node_id).await? {
        Host::Docker(docker) => docker::logs(&docker, &row.container)
            .await
            .map_err(ApiError::internal)?,
        Host::Wings(wings) => match wings.logs(&row.container).await {
            Err(problem) if problem.is_missing() => String::new(),
            logs => docker::plain(&logs?),
        },
    };
    Ok(Json(Logs { text }))
}

#[cfg(test)]
mod tests {
    use super::read_domain;

    #[test]
    fn domains_are_cleaned_up() {
        for text in [
            "app.example.com",
            " App.Example.com ",
            "https://app.example.com/login",
        ] {
            assert_eq!(
                read_domain(text).unwrap().as_deref(),
                Some("app.example.com")
            );
        }
        assert_eq!(read_domain(" ").unwrap(), None);
    }

    #[test]
    fn bad_domains_are_rejected() {
        for text in [
            "localhost",
            "10.0.0.1",
            "app.example.com:80",
            "-app.example.com",
            "app..com",
            "https://",
            "a`)||Host(`b.com",
            "*.example.com",
        ] {
            assert!(read_domain(text).is_err(), "{text}");
        }
    }
}

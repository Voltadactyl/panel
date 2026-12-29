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
use bollard::{
    Docker,
    query_parameters::{RestartContainerOptions, StopContainerOptions},
};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use sqlx::types::Json as Jsonb;
use tokio::time::timeout;

use crate::{
    AppState,
    auth::random_hex,
    docker,
    error::ApiError,
    templates::{self, Detail, Env},
};

/// Something the panel is doing to a service, or the reason that starting it failed.
enum Work {
    Busy(&'static str),
    Failed(String),
}

/// What the panel knows about services beyond the database.
#[derive(Default)]
pub struct Runtime {
    work: Mutex<HashMap<i64, Work>>,
}

impl Runtime {
    fn work(&self) -> MutexGuard<'_, HashMap<i64, Work>> {
        self.work.lock().unwrap_or_else(|error| error.into_inner())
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

/// Releases the service when dropped.
struct Claim {
    runtime: Arc<Runtime>,
    id: i64,
}

impl Claim {
    fn fail(self, message: String) {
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
                       memory_mb, cpu_millis, node_id,
                       (SELECT name FROM nodes WHERE nodes.id = node_id) AS node_name,
                       (SELECT host FROM nodes WHERE nodes.id = node_id) AS node_host,
                       extract(epoch FROM created_at)::bigint AS created_at";

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    name: String,
    template: String,
    image: String,
    port: i32,
    public_port: Option<i32>,
    domain: Option<String>,
    env: Jsonb<Env>,
    container: String,
    memory_mb: Option<i32>,
    cpu_millis: Option<i32>,
    node_id: i64,
    node_name: String,
    node_host: Option<String>,
    created_at: i64,
}

impl Row {
    fn spec(mut self) -> docker::Spec {
        self.env.0.extend(templates::derived_env(
            &self.template,
            self.domain.as_deref(),
            self.public_port,
            self.memory_mb,
        ));
        let template = templates::find(&self.template);
        let game = template.and_then(|template| template.game.as_ref());
        docker::Spec {
            open: game.map_or_else(
                || vec![format!("{}/tcp", self.port)],
                |game| game.ports.iter().map(|&port| port.into()).collect(),
            ),
            is_game: game.is_some(),
            entrypoint: templates::entrypoint(&self.template),
            command: templates::command(&self.template, &self.env),
            data: template.and_then(|template| template.data),
            env: self
                .env
                .0
                .iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect(),
            container: self.container,
            name: self.name,
            image: self.image,
            port: self.port,
            public_port: self.public_port,
            domain: self.domain,
            limits: docker::Limits {
                memory_mb: self.memory_mb,
                cpu_millis: self.cpu_millis,
            },
        }
    }

    fn describe(self, runtime: &Runtime, states: Option<&HashMap<String, String>>) -> Service {
        let (status, error) = match runtime.work().get(&self.id) {
            Some(Work::Busy(doing)) => (*doing, None),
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
    /// The name of the node it runs on, unless that's the panel's own server.
    node: Option<String>,
    /// Unix timestamp in seconds.
    created_at: i64,
    /// starting, stopping, removing, running, crashing, stopped, failed or unknown.
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
pub struct ServiceDetails {
    #[serde(flatten)]
    service: Service,
    node_id: i64,
    /// The address of the node, unless it's the panel's own server.
    node_host: Option<String>,
    connection: Vec<Detail>,
    memory_mb: Option<i32>,
    cpus: Option<f64>,
    /// The environment as NAME=value lines, if it's not up to the template.
    variables: Option<String>,
    /// What was chosen for a game, by the names of its settings.
    settings: Env,
    /// Databases and games don't speak HTTP, so they can't have a domain.
    can_have_domain: bool,
}

async fn find(state: &AppState, id: i64) -> Result<Row, ApiError> {
    let query = format!("SELECT {COLUMNS} FROM services WHERE id = $1");
    sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("This service no longer exists."))
}

/// The service's Docker and the name of its container there.
pub async fn locate(state: &AppState, id: i64) -> Result<(Docker, String), ApiError> {
    let row = find(state, id).await?;
    Ok((state.nodes.docker(row.node_id).await?, row.container))
}

/// The state of every container on a node, or nothing if it's offline.
async fn states(state: &AppState, node: i64) -> Option<HashMap<String, String>> {
    let docker = state.nodes.docker(node).await.ok()?;
    match timeout(Duration::from_secs(4), docker::states(&docker)).await {
        Ok(Ok(states)) => Some(states),
        Ok(Err(error)) => {
            tracing::error!(%error, node, "couldn't list containers");
            None
        }
        Err(_) => None,
    }
}

/// What every account can see. Error messages can hold details, so they're for admins.
pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Service>>, ApiError> {
    let query = format!("SELECT {COLUMNS} FROM services ORDER BY name");
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(query))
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
                Service {
                    error: None,
                    ..row.describe(&state.runtime, states)
                }
            })
            .collect(),
    ))
}

pub async fn show(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ServiceDetails>, ApiError> {
    let row = find(&state, id).await?;
    let can_have_domain = can_have_domain(&row.template);
    let connection = templates::connection(&row.template, &row.name, row.port, &row.env);
    let states = states(&state, row.node_id).await;
    let settings = game(&row.template).map_or_else(Env::new, |game| {
        let names = game.settings.iter().map(|setting| setting.name);
        names
            .filter_map(|name| Some((name.into(), row.env.get(name)?.clone())))
            .collect()
    });
    let variables = (row.template == "custom").then(|| write_variables(&row.env));
    let memory_mb = row.memory_mb;
    let cpus = row.cpu_millis.map(|millis| f64::from(millis) / 1000.0);
    let (node_id, node_host) = (row.node_id, row.node_host.clone());
    Ok(Json(ServiceDetails {
        service: row.describe(&state.runtime, states.as_ref()),
        node_id,
        node_host,
        connection,
        memory_mb,
        cpus,
        variables,
        settings,
        can_have_domain,
    }))
}

fn game(template: &str) -> Option<&'static templates::Game> {
    templates::find(template)?.game.as_ref()
}

fn can_have_domain(template: &str) -> bool {
    templates::find(template).is_none_or(|template| template.kind == "app")
}

/// How to reach a service from outside.
#[derive(Deserialize)]
pub struct Access {
    public_port: Option<u16>,
    #[serde(default)]
    domain: String,
}

impl Access {
    /// The public port and domain to save.
    async fn check(
        &self,
        state: &AppState,
        template: &str,
        node: i64,
    ) -> Result<(Option<i32>, Option<String>), ApiError> {
        if self.public_port == Some(0) {
            return Err(ApiError::Invalid("Enter a public port from 1 to 65535."));
        }
        if self.public_port.is_none() && game(template).is_some() {
            return Err(ApiError::Invalid(
                "Choose a public port, so that players can join.",
            ));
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
fn read_domain(text: &str) -> Result<Option<String>, ApiError> {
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
}

impl Limits {
    /// The memory in MB and thousandths of CPU cores to save.
    fn check(&self) -> Result<(Option<i32>, Option<i32>), ApiError> {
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
}

impl NewService {
    /// The image, port and environment to run.
    fn settings(&self) -> Result<(String, u16, Env), ApiError> {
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
        if self.template != "custom" {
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
        if !(1..=255).contains(&self.image.len())
            || !self.image.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(ApiError::Invalid(
                "Enter an image such as nginx:latest, without spaces.",
            ));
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

fn write_variables(env: &Env) -> String {
    let lines: Vec<_> = env
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    lines.join("\n")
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
    Json(new): Json<NewService>,
) -> Result<(StatusCode, Json<Created>), ApiError> {
    let (image, port, env) = new.settings()?;
    let (memory_mb, cpu_millis) = new.limits.check()?;
    let node = new.node_id.unwrap_or(state.nodes.local);
    let (public_port, domain) = new.access.check(&state, &new.template, node).await?;
    state.nodes.docker(node).await?;
    let container = format!("voltadactyl-{}-{}", new.name, random_hex(4)?);
    let query = format!(
        "INSERT INTO services (name, template, image, port, public_port, domain, env, container, node_id,
                               memory_mb, cpu_millis)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING {COLUMNS}"
    );
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(new.name)
        .bind(new.template)
        .bind(image)
        .bind(i32::from(port))
        .bind(public_port)
        .bind(domain)
        .bind(Jsonb(env))
        .bind(container)
        .bind(node)
        .bind(memory_mb)
        .bind(cpu_millis)
        .fetch_one(&state.db)
        .await
        .map_err(taken)?;
    let id = row.id;
    start_in_background(&state, row)?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

/// Downloading an image can take minutes, so the request doesn't wait for it.
fn start_in_background(state: &AppState, row: Row) -> Result<(), ApiError> {
    let claim = state.runtime.claim(row.id, "starting")?;
    let nodes = state.nodes.clone();
    tokio::spawn(async move {
        let Ok(docker) = nodes.docker(row.node_id).await else {
            return claim.fail("The panel can't reach this node.".into());
        };
        let name = row.name.clone();
        if let Err(error) = docker::start(&docker, row.spec()).await {
            tracing::error!(%error, name, "couldn't start a service");
            claim.fail(docker::explain(&error));
        }
    });
    Ok(())
}

pub async fn start(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    state.nodes.docker(row.node_id).await?;
    start_in_background(&state, row)?;
    Ok(StatusCode::ACCEPTED)
}

/// Changes the domain and public port, which replaces the container.
pub async fn set_access(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(access): Json<Access>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let (public_port, domain) = access.check(&state, &row.template, row.node_id).await?;
    if (public_port, &domain) == (row.public_port, &row.domain) {
        return Ok(StatusCode::NO_CONTENT);
    }
    change(state, id, move |row| {
        row.public_port = public_port;
        row.domain = domain;
    })
    .await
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
    Path(id): Path<i64>,
    Json(new): Json<Settings>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let (memory_mb, cpu_millis) = new.limits.check()?;
    let mut env = match &new.variables {
        Some(text) if row.template == "custom" => read_variables(text)?,
        _ => row.env.0.clone(),
    };
    if let Some(game) = game(&row.template) {
        env.extend(templates::read_settings(game, &new.settings)?);
    }
    if (memory_mb, cpu_millis, &env) == (row.memory_mb, row.cpu_millis, &row.env.0) {
        return Ok(StatusCode::NO_CONTENT);
    }
    change(state, id, move |row| {
        row.memory_mb = memory_mb;
        row.cpu_millis = cpu_millis;
        row.env.0 = env;
    })
    .await
}

/// Saves new settings for a service once its container runs with them.
async fn change(
    state: AppState,
    id: i64,
    edit: impl FnOnce(&mut Row) + Send + 'static,
) -> Result<StatusCode, ApiError> {
    let claim = state.runtime.claim(id, "starting")?;
    // A task of its own, so that a closed browser tab can't stop it halfway.
    let work = async move {
        let _claim = claim;
        let mut row = find(&state, id).await?;
        let docker = state.nodes.docker(row.node_id).await?;
        edit(&mut row);
        let mut transaction = state.db.begin().await?;
        sqlx::query(
            "UPDATE services SET public_port = $2, domain = $3, env = $4, memory_mb = $5,
                                 cpu_millis = $6
             WHERE id = $1",
        )
        .bind(id)
        .bind(row.public_port)
        .bind(&row.domain)
        .bind(&row.env)
        .bind(row.memory_mb)
        .bind(row.cpu_millis)
        .execute(&mut *transaction)
        .await
        .map_err(taken)?;
        // Only saved once the new container runs, because a failure brings back the old one.
        docker::replace(&docker, row.spec())
            .await
            .map_err(|error| {
                tracing::error!(%error, id, "couldn't replace a container");
                ApiError::Docker(docker::explain(&error))
            })?;
        transaction.commit().await?;
        Ok(StatusCode::NO_CONTENT)
    };
    tokio::spawn(work).await.map_err(ApiError::internal)?
}

pub async fn stop(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let docker = state.nodes.docker(row.node_id).await?;
    let _claim = state.runtime.claim(id, "stopping")?;
    docker
        .stop_container(&row.container, None::<StopContainerOptions>)
        .await
        .map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn restart(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let docker = state.nodes.docker(row.node_id).await?;
    let _claim = state.runtime.claim(id, "starting")?;
    docker
        .restart_container(&row.container, None::<RestartContainerOptions>)
        .await
        .map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes the service with all of its data.
pub async fn remove(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let docker = state.nodes.docker(row.node_id).await?;
    let _claim = state.runtime.claim(id, "removing")?;
    docker::remove(&docker, &row.container)
        .await
        .map_err(ApiError::internal)?;
    sqlx::query("DELETE FROM services WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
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
    let docker = state.nodes.docker(row.node_id).await?;
    let text = docker::logs(&docker, &row.container)
        .await
        .map_err(ApiError::internal)?;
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

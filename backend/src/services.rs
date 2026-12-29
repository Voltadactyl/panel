use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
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
use serde::{Deserialize, Serialize};
use sqlx::types::Json as Jsonb;
use tokio::sync::OnceCell;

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
    docker: OnceCell<Docker>,
    work: Mutex<HashMap<i64, Work>>,
}

impl Runtime {
    pub async fn docker(&self) -> Result<&Docker, ApiError> {
        self.docker
            .get_or_try_init(docker::connect)
            .await
            .map_err(|error| {
                tracing::error!(%error, "couldn't connect to Docker");
                ApiError::Unavailable(
                    "The panel can't reach Docker. Check that /var/run/docker.sock is mounted.",
                )
            })
    }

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

const COLUMNS: &str = "id, name, template, image, port, public_port, env, container,
                       extract(epoch FROM created_at)::bigint AS created_at";

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    name: String,
    template: String,
    image: String,
    port: i32,
    public_port: Option<i32>,
    env: Jsonb<Env>,
    container: String,
    created_at: i64,
}

impl Row {
    fn spec(self) -> docker::Spec {
        docker::Spec {
            command: templates::command(&self.template, &self.env),
            data: templates::find(&self.template).and_then(|template| template.data),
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
    connection: Vec<Detail>,
}

async fn find(state: &AppState, id: i64) -> Result<Row, ApiError> {
    let query = format!("SELECT {COLUMNS} FROM services WHERE id = $1");
    sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("This service no longer exists."))
}

pub async fn container_of(state: &AppState, id: i64) -> Result<String, ApiError> {
    Ok(find(state, id).await?.container)
}

async fn states(state: &AppState) -> Option<HashMap<String, String>> {
    let docker = state.runtime.docker().await.ok()?;
    docker::states(docker)
        .await
        .inspect_err(|error| tracing::error!(%error, "couldn't list containers"))
        .ok()
}

/// What every account can see. Error messages can hold details, so they're for admins.
pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Service>>, ApiError> {
    let query = format!("SELECT {COLUMNS} FROM services ORDER BY name");
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .fetch_all(&state.db)
        .await?;
    let states = states(&state).await;
    Ok(Json(
        rows.into_iter()
            .map(|row| Service {
                error: None,
                ..row.describe(&state.runtime, states.as_ref())
            })
            .collect(),
    ))
}

pub async fn show(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ServiceDetails>, ApiError> {
    let row = find(&state, id).await?;
    let connection = templates::connection(&row.template, &row.name, row.port, &row.env);
    let states = states(&state).await;
    Ok(Json(ServiceDetails {
        service: row.describe(&state.runtime, states.as_ref()),
        connection,
    }))
}

#[derive(Deserialize)]
pub struct NewService {
    name: String,
    /// A template's id, or "custom" to use the image, port and variables below.
    template: String,
    public_port: Option<u16>,
    #[serde(default)]
    image: String,
    #[serde(default)]
    port: u16,
    /// One NAME=value per line.
    #[serde(default)]
    variables: String,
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
        if self.public_port == Some(0) {
            return Err(ApiError::Invalid("Enter a public port from 1 to 65535."));
        }
        if self.template != "custom" {
            let template = templates::find(&self.template)
                .ok_or(ApiError::Invalid("This template doesn't exist."))?;
            let env = templates::new_env(template.id)?;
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
    state.runtime.docker().await?;
    let container = format!("voltadactyl-{}-{}", new.name, random_hex(4)?);
    let query = format!(
        "INSERT INTO services (name, template, image, port, public_port, env, container)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {COLUMNS}"
    );
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(new.name)
        .bind(new.template)
        .bind(image)
        .bind(i32::from(port))
        .bind(new.public_port.map(i32::from))
        .bind(Jsonb(env))
        .bind(container)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            let port_taken = error
                .as_database_error()
                .is_some_and(|db| db.constraint() == Some("services_public_port_key"));
            ApiError::unique(
                error,
                if port_taken {
                    "Another service already uses this public port."
                } else {
                    "A service with this name already exists."
                },
            )
        })?;
    let id = row.id;
    start_in_background(&state, row)?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

/// Downloading an image can take minutes, so the request doesn't wait for it.
fn start_in_background(state: &AppState, row: Row) -> Result<(), ApiError> {
    let claim = state.runtime.claim(row.id, "starting")?;
    let runtime = state.runtime.clone();
    tokio::spawn(async move {
        let Ok(docker) = runtime.docker().await else {
            return claim.fail("The panel can't reach Docker.".into());
        };
        let name = row.name.clone();
        if let Err(error) = docker::start(docker, row.spec()).await {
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
    state.runtime.docker().await?;
    start_in_background(&state, row)?;
    Ok(StatusCode::ACCEPTED)
}

pub async fn stop(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = find(&state, id).await?;
    let docker = state.runtime.docker().await?;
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
    let docker = state.runtime.docker().await?;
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
    let docker = state.runtime.docker().await?;
    let _claim = state.runtime.claim(id, "removing")?;
    docker::remove(docker, &row.container)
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
    let docker = state.runtime.docker().await?;
    let text = docker::logs(docker, &row.container)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(Logs { text }))
}

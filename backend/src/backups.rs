//! Copies of a service's data, on its node or in a bucket.

use std::time::Duration;

use axum::{
    Json,
    body::Body,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use bollard::Docker;
use serde::Serialize;

use crate::{
    AppState,
    activity::Log,
    auth::random_hex,
    buckets::Bucket,
    docker,
    error::ApiError,
    nodes::Host,
    services::{self, Claimed},
    wings,
};

/// How many backups people can make of one service, on top of the scheduled ones.
const MOST: i64 = 10;
/// How many scheduled backups to keep of one service.
const KEEP: i64 = 7;

const COLUMNS: &str = "backups.id, service_id, node_id, bucket_id, file, automatic, size, error,
    (SELECT bucket FROM buckets WHERE buckets.id = bucket_id) AS bucket,
    (SELECT name FROM nodes WHERE nodes.id = node_id) AS node,
    extract(epoch FROM created_at)::bigint AS created_at, finished_at IS NOT NULL AS finished";

#[derive(Serialize, sqlx::FromRow)]
pub struct Backup {
    id: i64,
    #[serde(skip)]
    service_id: i64,
    #[serde(skip)]
    node_id: i64,
    #[serde(skip)]
    bucket_id: Option<i64>,
    #[serde(skip)]
    file: String,
    /// Made by a schedule.
    automatic: bool,
    /// In bytes.
    size: Option<i64>,
    error: Option<String>,
    /// The bucket it's in. Nothing means it's on the node.
    bucket: Option<String>,
    node: String,
    /// Unix timestamp in seconds.
    created_at: i64,
    finished: bool,
}

pub async fn list(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Backup>>, ApiError> {
    Ok(Json(all(&state, id).await?))
}

async fn all(state: &AppState, service: i64) -> Result<Vec<Backup>, sqlx::Error> {
    let query = format!("SELECT {COLUMNS} FROM backups WHERE service_id = $1 ORDER BY id DESC");
    sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(service)
        .fetch_all(&state.db)
        .await
}

async fn find(state: &AppState, service: i64, id: i64) -> Result<Backup, ApiError> {
    let query = format!("SELECT {COLUMNS} FROM backups WHERE service_id = $1 AND id = $2");
    sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(service)
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("This backup no longer exists."))
}

impl Backup {
    fn check_complete(&self) -> Result<i64, ApiError> {
        match self.size {
            Some(size) if self.finished && self.error.is_none() => Ok(size),
            _ => Err(ApiError::Conflict("This backup isn't complete.")),
        }
    }

    /// Deletes the file, wherever it is.
    async fn delete(&self, state: &AppState) -> Result<(), ApiError> {
        if let Some(bucket) = self.bucket_id {
            let bucket = Bucket::find(&state.db, bucket).await?;
            // Any node can do this, and the panel's own is always there.
            let docker = state.nodes.docker(state.nodes.local).await?;
            // Unlike "deletefile", this is also fine if it's gone already.
            let command = ["delete", &bucket.path(&self.file)];
            docker::run_rclone(&docker, None, &command, bucket.env())
                .await
                .map_err(ApiError::Docker)?;
        } else {
            match state.nodes.host(self.node_id).await? {
                Host::Docker(docker) => docker::remove_backup(&docker, &self.file)
                    .await
                    .map_err(ApiError::Docker)?,
                Host::Wings(wings) => {
                    let server = services::locate(state, self.service_id).await?.1;
                    wings.delete_backup(&server, &self.file).await?;
                }
            }
        }
        sqlx::query("DELETE FROM backups WHERE id = $1")
            .bind(self.id)
            .execute(&state.db)
            .await?;
        Ok(())
    }
}

/// Makes a backup in the background.
pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let made: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM backups WHERE service_id = $1 AND NOT automatic AND error IS NULL",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    if made >= MOST {
        return Err(ApiError::Conflict(
            "A service can have up to 10 backups that you make yourself. Delete one first.",
        ));
    }
    let new = Making::start(&state, id, false).await?;
    let name = new.service.name.clone();
    tokio::spawn(async move { new.finish(&state).await });
    log.write("Backed up", &name).await;
    Ok(StatusCode::ACCEPTED)
}

/// Makes a scheduled backup, and deletes the oldest ones. Returns when it's done.
pub async fn run_scheduled(state: &AppState, id: i64, log: Log) -> Result<(), ApiError> {
    let new = Making::start(state, id, true).await?;
    let name = new.service.name.clone();
    // A task of its own, like the ones that people make.
    let task = state.clone();
    let made = tokio::spawn(async move { new.finish(&task).await });
    made.await
        .map_err(ApiError::internal)?
        .map_err(ApiError::Docker)?;
    log.write("Backed up", &name).await;
    let made = all(state, id).await?;
    let good = |backup: &&Backup| backup.automatic && backup.finished && backup.error.is_none();
    for old in made.iter().filter(good).skip(KEEP as usize) {
        old.delete(state).await?;
    }
    Ok(())
}

/// A backup that's being made.
struct Making {
    id: i64,
    file: String,
    service: Claimed,
    bucket: Option<Bucket>,
}

impl Making {
    async fn start(state: &AppState, id: i64, automatic: bool) -> Result<Self, ApiError> {
        let service = services::claim(state, id, "backing_up").await?;
        // Failed ones have no file and only say what went wrong the last time.
        sqlx::query("DELETE FROM backups WHERE service_id = $1 AND error IS NOT NULL")
            .bind(id)
            .execute(&state.db)
            .await?;
        let file = match service.host {
            Host::Docker(_) => format!("{}-{}.tar.gz", service.container, random_hex(6)?),
            Host::Wings(_) => wings::new_uuid()?,
        };
        let (id, bucket_id): (i64, Option<i64>) = sqlx::query_as(
            "INSERT INTO backups (service_id, node_id, bucket_id, file, automatic)
             SELECT $1, nodes.id, nodes.bucket_id, $3, $4 FROM nodes WHERE nodes.id = $2
             RETURNING id, bucket_id",
        )
        .bind(id)
        .bind(service.node_id)
        .bind(&file)
        .bind(automatic)
        .fetch_one(&state.db)
        .await?;
        let bucket = match bucket_id {
            Some(bucket) => Some(Bucket::find(&state.db, bucket).await?),
            None => None,
        };
        Ok(Self {
            id,
            file,
            service,
            bucket,
        })
    }

    /// Makes the file and saves how that went.
    async fn finish(self, state: &AppState) -> Result<(), String> {
        let result = self.make().await;
        if let Err(reason) = &result {
            tracing::warn!(reason, service = self.service.name, "a backup failed");
            clean_up(&self.service, &self.file).await;
        }
        let saved = sqlx::query(
            "UPDATE backups SET finished_at = now(), size = $2, error = $3 WHERE id = $1",
        )
        .bind(self.id)
        .bind(result.as_ref().ok())
        .bind(result.as_ref().err())
        .execute(&state.db)
        .await;
        if let Err(error) = saved {
            tracing::error!(%error, "couldn't save how a backup went");
        }
        result.map(drop)
    }

    async fn make(&self) -> Result<i64, String> {
        let Claimed {
            host, container, ..
        } = &self.service;
        let docker = match host {
            Host::Docker(docker) => docker,
            Host::Wings(wings) => {
                let size = wings.back_up(container, &self.file).await?;
                return Ok(size.unwrap_or(0));
            }
        };
        let hold = Hold::on(docker, &self.service).await?;
        let made = docker::back_up(docker, container, &self.file).await;
        hold.release(docker, &self.service).await;
        let size = made?;
        if let Some(bucket) = &self.bucket {
            let file = format!("/backups/{}", self.file);
            let command = ["moveto", &file, &bucket.path(&self.file)];
            docker::run_rclone(docker, Some(container), &command, bucket.env())
                .await
                .map_err(|reason| format!("The bucket didn't take it: {reason}"))?;
        }
        Ok(size)
    }
}

/// Deletes what's left of a backup that didn't work.
async fn clean_up(service: &Claimed, file: &str) {
    let removed: Result<(), String> = match &service.host {
        Host::Docker(docker) => docker::remove_backup(docker, file).await,
        Host::Wings(wings) => wings
            .delete_backup(&service.container, file)
            .await
            .map_err(Into::into),
    };
    if let Err(reason) = removed {
        tracing::warn!(reason, "couldn't clean up after a failed backup");
    }
}

/// Keeps a service's files the same while they're copied.
enum Hold {
    /// It's frozen.
    Paused,
    /// Players can go on, because Minecraft can wait with saving.
    NotSaving,
    Stopped,
}

impl Hold {
    async fn on(docker: &Docker, service: &Claimed) -> Result<Self, String> {
        let container = &service.container;
        if service.template == "minecraft" {
            let script = "rcon-cli save-off && rcon-cli save-all flush";
            let saved = docker::run(docker, container, script, Vec::new()).await;
            if saved.is_ok() {
                return Ok(Self::NotSaving);
            }
            // It isn't running, or not ready for commands.
        }
        match docker::pause(docker, container).await {
            Ok(true) => Ok(Self::Paused),
            Ok(false) => Ok(Self::Stopped),
            Err(error) => Err(docker::explain(&error)),
        }
    }

    async fn release(self, docker: &Docker, service: &Claimed) {
        match self {
            Self::Stopped => {}
            Self::Paused | Self::NotSaving => {
                release(docker, &service.container, &service.template).await;
            }
        }
    }
}

/// Lets a service go on, whatever kept it.
async fn release(docker: &Docker, container: &str, template: &str) {
    for _ in 0..5 {
        match docker::unpause(docker, container).await {
            Ok(()) => break,
            Err(error) => tracing::error!(%error, container, "couldn't continue a service"),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    if template == "minecraft" {
        // Fails if it isn't running, and then it saves again once it starts.
        let _ = docker::run(docker, container, "rcon-cli save-on", Vec::new()).await;
    }
}

/// Replaces the data of a service with a backup, in the background.
pub async fn restore(
    State(state): State<AppState>,
    log: Log,
    Path((id, backup)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    let backup = find(&state, id, backup).await?;
    backup.check_complete()?;
    let service = services::claim(&state, id, "restoring").await?;
    if backup.bucket_id.is_none() && backup.node_id != service.node_id {
        return Err(ApiError::Refused(format!(
            "This backup is on the node {}. Move the service there to restore it.",
            backup.node
        )));
    }
    let bucket = match backup.bucket_id {
        Some(bucket) => Some(Bucket::find(&state.db, bucket).await?),
        None => None,
    };
    log.write("Restored a backup of", &service.name).await;
    tokio::spawn(async move {
        if let Err(reason) = put_back(&service, &backup.file, bucket).await {
            tracing::warn!(reason, service = service.name, "couldn't restore a backup");
            service
                .claim
                .fail(format!("The backup wasn't restored: {reason}"));
        }
    });
    Ok(StatusCode::ACCEPTED)
}

async fn put_back(service: &Claimed, file: &str, bucket: Option<Bucket>) -> Result<(), String> {
    let Claimed {
        host, container, ..
    } = service;
    let docker = match host {
        Host::Docker(docker) => docker,
        Host::Wings(wings) => return wings.restore(container, file).await,
    };
    let is_from_bucket = bucket.is_some();
    if let Some(bucket) = bucket {
        let target = format!("/backups/{file}");
        let command = ["copyto", &bucket.path(file), &target];
        docker::run_rclone(docker, Some(container), &command, bucket.env()).await?;
    }
    let work = async {
        let was_running = docker::is_running(docker, container)
            .await
            .map_err(|error| docker::explain(&error))?;
        docker::stop(docker, container)
            .await
            .map_err(|error| docker::explain(&error))?;
        let restored = docker::restore(docker, container, file).await;
        // Also if it failed, because then the old data is still there.
        if was_running {
            docker::start_again(docker, container)
                .await
                .map_err(|error| docker::explain(&error))?;
        }
        restored
    };
    let result = work.await;
    if is_from_bucket && let Err(reason) = docker::remove_backup(docker, file).await {
        tracing::warn!(reason, "couldn't clean up after restoring a backup");
    }
    result
}

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path((id, backup)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    let backup = find(&state, id, backup).await?;
    if !backup.finished {
        return Err(ApiError::Conflict("This backup is still being made."));
    }
    // It could be in use.
    let service = services::claim(&state, id, "backing_up").await?;
    backup.delete(&state).await?;
    log.write("Deleted a backup of", &service.name).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn download(
    State(state): State<AppState>,
    log: Log,
    Path((id, backup)): Path<(i64, i64)>,
) -> Result<Response, ApiError> {
    let backup = find(&state, id, backup).await?;
    let size = backup.check_complete()?;
    let (host, container) = services::locate(&state, id).await?;
    if let Host::Wings(wings) = host {
        let response = wings.read_backup(&container, &backup.file).await?;
        let name = services::name_of(&state, id).await?;
        log.write("Downloaded a backup of", &name).await;
        let size = response.content_length();
        let mut answer = Body::from_stream(response.bytes_stream()).into_response();
        let headers = answer.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/gzip"),
        );
        if let Some(size) = size {
            headers.insert(header::CONTENT_LENGTH, size.into());
        }
        let file = format!("attachment; filename=\"{name}-{}.tar.gz\"", backup.id);
        let file = file.parse().map_err(ApiError::internal)?;
        headers.insert(header::CONTENT_DISPOSITION, file);
        return Ok(answer);
    }
    let docker = match backup.bucket_id {
        Some(_) => state.nodes.docker(state.nodes.local).await?,
        None => state.nodes.docker(backup.node_id).await?,
    };
    let bucket = match backup.bucket_id {
        Some(bucket) => Some(Bucket::find(&state.db, bucket).await?),
        None => None,
    };
    let path = bucket.as_ref().map(|bucket| bucket.path(&backup.file));
    let from = path.as_deref().zip(bucket.as_ref().map(Bucket::env));
    let content = docker::read_backup(&docker, &backup.file, size, from)
        .await
        .map_err(ApiError::Docker)?;
    let name = services::name_of(&state, id).await?;
    log.write("Downloaded a backup of", &name).await;
    let headers = [
        (header::CONTENT_TYPE, "application/gzip".to_owned()),
        (header::CONTENT_LENGTH, size.to_string()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}\"", backup.file),
        ),
    ];
    Ok((headers, Body::from_stream(content)).into_response())
}

/// Deletes all backups of a service that's being removed. What can't be reached stays there.
pub async fn remove_all(state: &AppState, service: i64) -> Result<(), ApiError> {
    for backup in all(state, service).await? {
        if let Err(error) = backup.delete(state).await {
            tracing::warn!(?error, file = backup.file, "couldn't delete a backup");
        }
    }
    Ok(())
}

/// Cleans up backups that the panel was making when it stopped, so that no service stays frozen.
pub async fn recover(state: AppState) {
    let cut: Result<Vec<(i64, i64, String)>, _> = sqlx::query_as(
        "SELECT service_id, backups.id, file FROM backups WHERE finished_at IS NULL",
    )
    .fetch_all(&state.db)
    .await;
    let mut cut = match cut {
        Ok(cut) => cut,
        Err(error) => return tracing::error!(%error, "couldn't load the backups"),
    };
    while !cut.is_empty() {
        let mut left = Vec::new();
        for (service, id, file) in cut {
            // Fails while its node is still offline.
            let Ok(claimed) = services::claim(&state, service, "backing_up").await else {
                left.push((service, id, file));
                continue;
            };
            if let Host::Docker(docker) = &claimed.host {
                if let Err(error) = docker::stop_backup(docker, &claimed.container).await {
                    tracing::warn!(%error, "couldn't stop an old backup");
                }
                release(docker, &claimed.container, &claimed.template).await;
            }
            clean_up(&claimed, &file).await;
            let saved = sqlx::query(
                "UPDATE backups SET finished_at = now(), error = 'The panel stopped halfway.'
                 WHERE id = $1",
            )
            .bind(id)
            .execute(&state.db)
            .await;
            if let Err(error) = saved {
                tracing::error!(%error, "couldn't save an old backup");
            }
        }
        cut = left;
        if !cut.is_empty() {
            tokio::time::sleep(Duration::from_secs(10)).await;
            // Its service may be gone by now.
            let services: Result<Vec<i64>, _> = sqlx::query_scalar("SELECT id FROM services")
                .fetch_all(&state.db)
                .await;
            if let Ok(services) = services {
                cut.retain(|(service, ..)| services.contains(service));
            }
        }
    }
}

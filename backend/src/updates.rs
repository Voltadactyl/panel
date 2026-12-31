//! Updates the panel itself to a newer release from GitHub.
//!
//! A container can't replace itself, so a helper does that: a second container of the version that
//! runs now. It stops the panel, copies its database, and starts the new version with the same
//! settings. If that doesn't work, it puts the old version and its database back.

use std::{
    collections::HashMap,
    fs,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use axum::{Json, extract::State, http::StatusCode};
use bollard::{
    Docker,
    models::{
        ContainerConfig, ContainerCreateBody, ContainerInspectResponse, EndpointSettings,
        HealthConfig, HealthStatusEnum, HostConfig, ImageConfig, NetworkConnectRequest,
        NetworkingConfig,
    },
    query_parameters::{
        CreateContainerOptionsBuilder, InspectContainerOptions, InspectImageOptions,
        ListContainersOptionsBuilder, LogsOptionsBuilder, RemoveContainerOptionsBuilder,
        RemoveImageOptions, RenameContainerOptionsBuilder, StartContainerOptions,
        StopContainerOptionsBuilder, TagImageOptionsBuilder,
    },
};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, Connection, PgConnection, postgres::PgConnectOptions};
use tokio::time::sleep;

use crate::{AppState, activity::Log, docker, error::ApiError};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How often the panel looks for a new version.
const OFTEN: Duration = Duration::from_secs(6 * 60 * 60);
/// Marks the helper, so that the panel can remove it afterwards.
const LABEL: &str = "voltadactyl.updater";
const SOCKET: &str = "/var/run/docker.sock";
/// How long a new version gets to start.
const PATIENCE: Duration = Duration::from_secs(4 * 60);

#[derive(Clone, Serialize)]
struct Release {
    version: String,
    url: String,
    /// What changed, in Markdown.
    notes: String,
}

#[derive(Default)]
struct Known {
    /// The newest release, also if the panel already runs it.
    latest: Option<Release>,
    is_updating: bool,
    /// Why looking for a new version or downloading it failed.
    error: Option<String>,
}

#[derive(Default)]
pub struct Updates(Mutex<Known>);

impl Updates {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

/// Reads "1.2.3" or "v1.2.3". Test versions such as "1.2.3-beta" don't count.
fn parse(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.');
    let mut next = || parts.next()?.parse().ok();
    let version = [next()?, next()?, next()?];
    parts.next().is_none().then_some(version)
}

fn is_newer(version: &str) -> bool {
    parse(version) > parse(VERSION)
}

#[derive(Serialize)]
pub struct Status {
    version: &'static str,
    /// A newer version, if there is one.
    new: Option<Release>,
    is_updating: bool,
    error: Option<String>,
    /// Why this panel can't update itself.
    problem: Option<String>,
}

pub async fn show(State(state): State<AppState>) -> Result<Json<Status>, ApiError> {
    let undone: Option<String> = sqlx::query_scalar("SELECT update_error FROM settings")
        .fetch_one(&state.db)
        .await?;
    let problem = check_self(&state).await.err();
    let known = state.updates.known();
    Ok(Json(Status {
        version: VERSION,
        new: known.latest.clone().filter(|new| is_newer(&new.version)),
        is_updating: known.is_updating,
        error: known.error.clone().or(undone),
        problem,
    }))
}

/// Looks for a new version right now.
pub async fn check(State(state): State<AppState>) -> Result<StatusCode, ApiError> {
    sqlx::query("UPDATE settings SET update_error = NULL")
        .execute(&state.db)
        .await?;
    match look(&state).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(error) => {
            tracing::warn!(error, "couldn't look for a new version");
            Err(ApiError::BadGateway(
                "Couldn't ask GitHub for the newest version. Try again later.",
            ))
        }
    }
}

async fn look(state: &AppState) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Found {
        tag_name: String,
        html_url: String,
        body: Option<String>,
    }
    let response = state.http.get(&state.sites.releases).send().await;
    let response = response.map_err(|error| error.to_string())?;
    // There's no release yet.
    if response.status() == StatusCode::NOT_FOUND {
        state.updates.known().latest = None;
        return Ok(());
    }
    let response = response.error_for_status();
    let found: Found = response
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;
    let version = found.tag_name.trim_start_matches('v').to_owned();
    if parse(&version).is_none() {
        return Err(format!("{version} isn't a version"));
    }
    state.updates.known().latest = Some(Release {
        version,
        url: found.html_url,
        notes: found.body.unwrap_or_default().chars().take(5000).collect(),
    });
    Ok(())
}

/// Removes what the last update left, and keeps looking for new versions.
pub async fn watch(state: AppState) {
    // By then the helper is done, and this version works.
    sleep(Duration::from_secs(20)).await;
    if let Err(error) = clean_up(&state).await {
        tracing::warn!(%error, "couldn't clean up after an update");
    }
    loop {
        if let Err(error) = look(&state).await {
            tracing::warn!(error, "couldn't look for a new version");
        }
        sleep(OFTEN).await;
    }
}

async fn clean_up(state: &AppState) -> Result<(), ApiError> {
    if find_self().is_none() {
        return Ok(());
    }
    let docker = state.nodes.local().await?;
    let filters = HashMap::from([("label", vec![LABEL]), ("status", vec!["exited"])]);
    let options = ListContainersOptionsBuilder::new()
        .all(true)
        .filters(&filters)
        .build();
    let helpers = docker.list_containers(Some(options)).await;
    for helper in helpers.map_err(ApiError::internal)? {
        remove(&docker, &helper.id.unwrap_or_default())
            .await
            .map_err(ApiError::internal)?;
    }
    let old: Option<String> = sqlx::query_scalar("SELECT old_image FROM settings")
        .fetch_one(&state.db)
        .await?;
    if let Some(old) = old {
        // Fails if something else still uses it, which is fine.
        let removed = docker.remove_image(&old, None::<RemoveImageOptions>, None);
        if let Err(error) = removed.await {
            tracing::info!(%error, "kept the image of the version before");
        }
        sqlx::query("UPDATE settings SET old_image = NULL")
            .execute(&state.db)
            .await?;
    }
    Ok(())
}

/// The id of the container that this runs in, if any.
fn find_self() -> Option<String> {
    // Docker puts a few files in every container, from a folder that's named after it.
    let mounts = fs::read_to_string("/proc/self/mountinfo").ok()?;
    let own = mounts
        .lines()
        .find(|line| line.contains(" /etc/hostname "))?;
    let (_, rest) = own.split_once("/containers/")?;
    let id: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
    (id.len() == 64).then_some(id)
}

/// Checks that the panel can replace itself, and returns its container.
async fn check_self(state: &AppState) -> Result<ContainerInspectResponse, String> {
    const BY_HAND: &str = "This panel doesn't run in its own container, so update it the way you \
                           installed it.";
    let id = find_self().ok_or(BY_HAND)?;
    let docker = state
        .nodes
        .local()
        .await
        .map_err(|error| error.to_string())?;
    let panel = inspect(&docker, &id).await.map_err(|_| BY_HAND)?;
    let labels = panel
        .config
        .as_ref()
        .and_then(|config| config.labels.as_ref());
    if labels.is_some_and(|labels| labels.contains_key("com.docker.swarm.service.id")) {
        return Err("This panel runs in Docker Swarm, which has to update it.".into());
    }
    let may_copy: bool = sqlx::query_scalar(
        "SELECT rolsuper OR (rolcreatedb AND pg_has_role(datdba, 'USAGE'))
         FROM pg_roles, pg_database WHERE rolname = current_user AND datname = current_database()",
    )
    .fetch_one(&state.db)
    .await
    .map_err(|error| ApiError::from(error).to_string())?;
    if !may_copy {
        return Err(
            "The panel's Postgres user can't create databases, which it needs to keep a \
                    copy of the panel's data."
                .into(),
        );
    }
    Ok(panel)
}

/// Downloads the newest version and lets a helper replace the panel with it.
pub async fn begin(State(state): State<AppState>, log: Log) -> Result<StatusCode, ApiError> {
    let new = state.updates.known().latest.clone();
    let new = new
        .filter(|new| is_newer(&new.version))
        .ok_or(ApiError::Conflict(
            "The panel already has the newest version.",
        ))?;
    let panel = check_self(&state).await.map_err(ApiError::Refused)?;
    if state.runtime.is_busy() {
        return Err(ApiError::Conflict(
            "The panel is still busy with a service. Try again when that's done.",
        ));
    }
    {
        let mut known = state.updates.known();
        if known.is_updating {
            return Err(ApiError::Conflict("The panel is already updating."));
        }
        known.is_updating = true;
        known.error = None;
    }
    sqlx::query("UPDATE settings SET update_error = NULL")
        .execute(&state.db)
        .await?;
    log.write(
        "Started updating the panel",
        &format!("{VERSION} to {}", new.version),
    )
    .await;
    tokio::spawn(async move {
        let image = format!("{}:{}", state.sites.image, new.version);
        // Only returns if it didn't work, because otherwise the panel is stopped.
        let error = hand_over(&state, &panel, &image).await;
        tracing::error!(error, "couldn't update the panel");
        let mut known = state.updates.known();
        known.is_updating = false;
        known.error = Some(error);
    });
    Ok(StatusCode::ACCEPTED)
}

async fn hand_over(state: &AppState, panel: &ContainerInspectResponse, image: &str) -> String {
    let work = async {
        let docker = state
            .nodes
            .local()
            .await
            .map_err(|error| error.to_string())?;
        let explain = |error| docker::explain(&error);
        docker::pull(&docker, image, None).await.map_err(explain)?;
        let helper = start_helper(&docker, panel, image).await.map_err(explain)?;
        loop {
            sleep(Duration::from_secs(1)).await;
            let found = inspect(&docker, &helper).await.map_err(explain)?;
            if !is_running(&found) {
                let said = last_line(&docker, &helper).await;
                let _ = remove(&docker, &helper).await;
                return Err::<(), _>(said);
            }
        }
    };
    let error = work.await.err().unwrap_or_default();
    format!("The update didn't start: {error}")
}

/// Runs this same version as a helper, with access to the same Docker and database.
async fn start_helper(
    docker: &Docker,
    panel: &ContainerInspectResponse,
    image: &str,
) -> Result<String, bollard::errors::Error> {
    let id = panel.id.clone().unwrap_or_default();
    let mounts = panel.mounts.iter().flatten();
    let socket = mounts
        .filter(|mount| mount.destination.as_deref() == Some(SOCKET))
        .find_map(|mount| mount.source.clone())
        .unwrap_or_else(|| SOCKET.into());
    let mut networks = networks(panel);
    let body = ContainerCreateBody {
        image: panel.image.clone(),
        entrypoint: Some(vec!["voltadactyl".into()]),
        cmd: Some(vec!["replace".into(), id, image.into()]),
        env: panel.config.as_ref().and_then(|config| config.env.clone()),
        labels: Some(HashMap::from([(LABEL.into(), String::new())])),
        healthcheck: Some(HealthConfig {
            test: Some(vec!["NONE".into()]),
            ..Default::default()
        }),
        host_config: Some(HostConfig {
            binds: Some(vec![format!("{socket}:{SOCKET}")]),
            network_mode: networks.first().map(|(name, _)| name.clone()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let options = CreateContainerOptionsBuilder::new().build();
    let helper = docker.create_container(Some(options), body).await?.id;
    for (network, _) in networks.drain(..).skip(1) {
        let connect = NetworkConnectRequest {
            container: helper.clone(),
            endpoint_config: None,
        };
        docker.connect_network(&network, connect).await?;
    }
    let options = None::<StartContainerOptions>;
    docker.start_container(&helper, options).await?;
    Ok(helper)
}

/// Replaces the panel's container by one with another image. Runs in the helper.
pub async fn replace(
    docker: &Docker,
    database: &PgConnectOptions,
    panel: &str,
    image: &str,
) -> Result<(), String> {
    let explain = |error| docker::explain(&error);
    let old = inspect(docker, panel).await.map_err(explain)?;
    let old_image = old.image.clone().unwrap_or_default();
    let name = old.name.clone().unwrap_or_default();
    let name = name.trim_start_matches('/').to_owned();
    let body = successor(docker, &old, image).await.map_err(explain)?;
    let tag = body.image.clone().unwrap_or_default();
    let options = StopContainerOptionsBuilder::new().t(30).build();
    docker
        .stop_container(panel, Some(options))
        .await
        .map_err(explain)?;

    let copy = Copy::new(database);
    let mut result = copy.make().await.map_err(|error| error.to_string());
    let has_copy = result.is_ok();
    let spare = format!("{name}-before-update");
    if has_copy {
        result = async {
            // From an update that was cut off.
            let _ = remove(docker, &spare).await;
            rename(docker, panel, &spare).await.map_err(explain)?;
            retag(docker, image, &tag).await.map_err(explain)?;
            start(docker, &name, body, &old).await.map_err(explain)?;
            wait_until_healthy(docker, &name).await
        }
        .await;
    }
    let Err(reason) = result else {
        let _ = remove(docker, panel).await;
        copy.note("old_image", &old_image).await;
        tracing::info!("updated the panel to {image}");
        return Ok(());
    };

    tracing::error!(
        reason,
        "the new version doesn't work, so the old one comes back"
    );
    if has_copy {
        // By its name, which only the new one can have.
        if inspect(docker, &name)
            .await
            .is_ok_and(|found| found.id != old.id)
        {
            remove(docker, &name).await.map_err(explain)?;
        }
        copy.restore().await.map_err(|error| error.to_string())?;
        let _ = retag(docker, &old_image, &tag).await;
        let _ = rename(docker, panel, &name).await;
    }
    let reason = format!("The new version didn't work, so the old one is back. {reason}");
    copy.note("update_error", &reason).await;
    let options = None::<StartContainerOptions>;
    docker
        .start_container(panel, options)
        .await
        .map_err(explain)?;
    Err(reason)
}

/// A copy of the panel's database, for if the new version doesn't work.
struct Copy {
    options: PgConnectOptions,
    name: String,
    /// The names of the panel's database and its copy, ready for SQL.
    original: String,
    copy: String,
}

impl Copy {
    fn new(options: &PgConnectOptions) -> Self {
        let name = options.get_database().unwrap_or(options.get_username());
        let quote = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
        Self {
            original: quote(name),
            // Postgres cuts off the end of long names, so the difference has to be at the start.
            copy: quote(&format!("before_update_{name}")),
            name: name.to_owned(),
            options: options.clone(),
        }
    }

    /// Runs SQL that can't be about the database it's connected to.
    async fn run(&self, statements: [String; 2]) -> Result<(), sqlx::Error> {
        let options = self.options.clone().database("template1");
        let mut db = PgConnection::connect_with(&options).await?;
        for statement in statements {
            let sql = sqlx::raw_sql(AssertSqlSafe(statement));
            sql.execute(&mut db).await?;
        }
        db.close().await
    }

    async fn make(&self) -> Result<(), sqlx::Error> {
        let Self { original, copy, .. } = self;
        self.run([
            format!("DROP DATABASE IF EXISTS {copy}"),
            format!("CREATE DATABASE {copy} TEMPLATE {original}"),
        ])
        .await
    }

    async fn restore(&self) -> Result<(), sqlx::Error> {
        let Self { original, copy, .. } = self;
        self.run([
            format!("DROP DATABASE IF EXISTS {original} WITH (FORCE)"),
            format!("ALTER DATABASE {copy} RENAME TO {original}"),
        ])
        .await
    }

    /// Tells the panel something about the update.
    async fn note(&self, column: &'static str, text: &str) {
        let options = self.options.clone().database(&self.name);
        let work = async {
            let mut db = PgConnection::connect_with(&options).await?;
            let sql = format!("UPDATE settings SET {column} = $1");
            sqlx::query(AssertSqlSafe(sql))
                .bind(text)
                .execute(&mut db)
                .await?;
            db.close().await
        };
        if let Err(error) = work.await {
            tracing::warn!(%error, "couldn't tell the panel how the update went");
        }
    }
}

/// The same container with another image. What only came from the old image isn't kept.
async fn successor(
    docker: &Docker,
    old: &ContainerInspectResponse,
    image: &str,
) -> Result<ContainerCreateBody, bollard::errors::Error> {
    let old_image = old.image.clone().unwrap_or_default();
    let options = None::<InspectImageOptions>;
    let found = docker.inspect_image(&old_image, options).await?;
    let config = old.config.clone().unwrap_or_default();
    // Keeps the name that Docker Compose looks for, so that it doesn't bring the old version back.
    let tag = config.image.clone().unwrap_or_default();
    let has_tag = !tag.is_empty() && !tag.contains('@') && !tag.starts_with("sha256:");
    let tag = if has_tag && tag != old_image {
        tag
    } else {
        image.to_owned()
    };
    let mut body = without(config, &found.config.unwrap_or_default());
    // Docker names a container after its id, unless someone chose something else.
    let id = old.id.clone().unwrap_or_default();
    body.hostname = body.hostname.filter(|name| !id.starts_with(name.as_str()));
    body.image = Some(tag);
    body.host_config = old.host_config.clone();
    if let Some((network, settings)) = networks(old).into_iter().next() {
        body.networking_config = Some(NetworkingConfig {
            endpoints_config: Some(HashMap::from([(network, settings)])),
        });
    }
    Ok(body)
}

fn without(own: ContainerConfig, image: &ImageConfig) -> ContainerCreateBody {
    fn unless<T: PartialEq>(own: Option<T>, image: &Option<T>) -> Option<T> {
        if own == *image { None } else { own }
    }
    let known = image.env.clone().unwrap_or_default();
    let env = own.env.map(|env| {
        env.into_iter()
            .filter(|variable| !known.contains(variable))
            .collect()
    });
    let known = image.labels.clone().unwrap_or_default();
    let labels = own.labels.map(|labels| {
        labels
            .into_iter()
            .filter(|(name, value)| known.get(name) != Some(value))
            .collect()
    });
    ContainerCreateBody {
        hostname: own.hostname,
        domainname: own.domainname,
        env,
        labels,
        user: unless(own.user, &image.user),
        cmd: unless(own.cmd, &image.cmd),
        entrypoint: unless(own.entrypoint, &image.entrypoint),
        healthcheck: unless(own.healthcheck, &image.healthcheck),
        working_dir: unless(own.working_dir, &image.working_dir),
        stop_signal: unless(own.stop_signal, &image.stop_signal),
        exposed_ports: own.exposed_ports,
        stop_timeout: own.stop_timeout,
        ..Default::default()
    }
}

/// The networks of a container, with only what someone chose about them.
fn networks(container: &ContainerInspectResponse) -> Vec<(String, EndpointSettings)> {
    let id = container.id.clone().unwrap_or_default();
    let settings = container.network_settings.clone().unwrap_or_default();
    let mut networks: Vec<_> = settings
        .networks
        .unwrap_or_default()
        .into_iter()
        .map(|(name, found)| {
            let aliases = found.aliases.unwrap_or_default().into_iter();
            let aliases = aliases.filter(|alias| !id.starts_with(alias.as_str()));
            let chosen = EndpointSettings {
                aliases: Some(aliases.collect()),
                ipam_config: found.ipam_config,
                links: found.links,
                driver_opts: found.driver_opts,
                gw_priority: found.gw_priority,
                ..Default::default()
            };
            (name, chosen)
        })
        .collect();
    // The one that the container is made with has to come first.
    let host = container.host_config.as_ref();
    let mode = host.and_then(|host| host.network_mode.clone());
    networks.sort_by_key(|(name, _)| (Some(name) != mode.as_ref(), name.clone()));
    networks
}

async fn start(
    docker: &Docker,
    name: &str,
    body: ContainerCreateBody,
    old: &ContainerInspectResponse,
) -> Result<(), bollard::errors::Error> {
    let options = CreateContainerOptionsBuilder::new().name(name).build();
    docker.create_container(Some(options), body).await?;
    for (network, settings) in networks(old).into_iter().skip(1) {
        let connect = NetworkConnectRequest {
            container: name.into(),
            endpoint_config: Some(settings),
        };
        docker.connect_network(&network, connect).await?;
    }
    let options = None::<StartContainerOptions>;
    docker.start_container(name, options).await?;
    Ok(())
}

async fn wait_until_healthy(docker: &Docker, name: &str) -> Result<(), String> {
    let began = Instant::now();
    loop {
        sleep(Duration::from_secs(1)).await;
        let found = inspect(docker, name)
            .await
            .map_err(|error| docker::explain(&error))?;
        let crashed = found.restart_count.unwrap_or_default() > 0 || !is_running(&found);
        let health = found.state.and_then(|state| state.health);
        let health = health.and_then(|health| health.status);
        if !crashed && health == Some(HealthStatusEnum::HEALTHY) {
            return Ok(());
        }
        if crashed {
            return Err(format!("It stopped: {}", last_line(docker, name).await));
        }
        if began.elapsed() > PATIENCE {
            return Err("It took too long to start.".into());
        }
    }
}

fn is_running(container: &ContainerInspectResponse) -> bool {
    let state = container.state.as_ref();
    state.and_then(|state| state.running) == Some(true)
}

async fn last_line(docker: &Docker, container: &str) -> String {
    let options = LogsOptionsBuilder::new()
        .stdout(true)
        .stderr(true)
        .tail("20")
        .build();
    let lines: Result<Vec<_>, _> = docker.logs(container, Some(options)).try_collect().await;
    let text: String = lines
        .unwrap_or_default()
        .iter()
        .map(ToString::to_string)
        .collect();
    let last = text.lines().rfind(|line| !line.trim().is_empty());
    let last = last.unwrap_or("it didn't say why.");
    last.chars().take(500).collect()
}

async fn inspect(
    docker: &Docker,
    container: &str,
) -> Result<ContainerInspectResponse, bollard::errors::Error> {
    let options = None::<InspectContainerOptions>;
    docker.inspect_container(container, options).await
}

async fn remove(docker: &Docker, container: &str) -> Result<(), bollard::errors::Error> {
    let options = RemoveContainerOptionsBuilder::new().force(true).build();
    docker.remove_container(container, Some(options)).await
}

async fn rename(
    docker: &Docker,
    container: &str,
    name: &str,
) -> Result<(), bollard::errors::Error> {
    let options = RenameContainerOptionsBuilder::new().name(name).build();
    docker.rename_container(container, options).await
}

/// Lets a name such as "ghcr.io/owner/name:tag" stand for this image.
async fn retag(docker: &Docker, image: &str, name: &str) -> Result<(), bollard::errors::Error> {
    if image == name {
        return Ok(());
    }
    let (repo, tag) = match name.rsplit_once(':') {
        Some((repo, tag)) if !tag.contains('/') => (repo, tag),
        _ => (name, "latest"),
    };
    let options = TagImageOptionsBuilder::new().repo(repo).tag(tag).build();
    docker.tag_image(image, Some(options)).await
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn versions_are_compared_by_their_numbers() {
        assert!(parse("v0.10.0") > parse("0.9.9"));
        assert!(parse("1.0.0") > parse("0.99.0"));
        assert_eq!(parse("v1.2.3"), Some([1, 2, 3]));
        for wrong in ["", "1.2", "1.2.3.4", "1.2.3-beta", "latest"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
        // So that a wrong tag never looks newer.
        assert!(parse("latest") < parse("0.0.0"));
    }
}

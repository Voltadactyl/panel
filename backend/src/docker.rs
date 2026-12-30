use std::{
    collections::{HashMap, HashSet},
    io,
    pin::{Pin, pin},
    time::Duration,
};

use axum::body::Bytes;
use bollard::container::LogOutput;
use bollard::exec::{StartExecOptions, StartExecResults};
use bollard::{
    Docker,
    auth::DockerCredentials,
    body_try_stream,
    errors::Error,
    models::{
        BuildInfoAux, ContainerCreateBody, ContainerInspectResponse, ContainerStateStatusEnum,
        EndpointSettings, ExecConfig, HostConfig, HostConfigLogConfig, Mount, MountType,
        MountVolumeOptions, NetworkConnectRequest, NetworkCreateRequest, NetworkingConfig,
        PortBinding, RestartPolicy, RestartPolicyNameEnum,
    },
    query_parameters::{
        AttachContainerOptionsBuilder, BuildImageOptionsBuilder, BuilderVersion,
        ContainerArchiveInfoOptionsBuilder, CreateContainerOptionsBuilder,
        CreateImageOptionsBuilder, DownloadFromContainerOptionsBuilder, ExportImageOptions,
        ImportImageOptions, InspectContainerOptions, InspectImageOptions, InspectNetworkOptions,
        KillContainerOptionsBuilder, ListContainersOptionsBuilder, ListNetworksOptionsBuilder,
        ListVolumesOptionsBuilder, LogsOptionsBuilder, RemoveContainerOptionsBuilder,
        RemoveImageOptions, RemoveVolumeOptionsBuilder, RenameContainerOptionsBuilder,
        StartContainerOptions, StatsOptions, StopContainerOptions, UploadToContainerOptionsBuilder,
    },
};
use futures_util::{Stream, StreamExt, TryStreamExt, future::join_all, stream};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt, Join, join},
    sync::{
        Mutex,
        mpsc::{Sender, channel},
    },
    time::{sleep, timeout},
};

use tokio_util::io::StreamReader;

use crate::eggs::Install;

/// Services share this network, so they can reach each other by name.
const NETWORK: &str = "voltadactyl";
/// The network of Dokploy's proxy.
const PROXY_NETWORK: &str = "dokploy-network";
/// Marks the containers that belong to the panel.
const LABEL: &str = "voltadactyl.service";

/// Marks a container that replaced a stopped one and hasn't run yet.
const STOPPED_LABEL: &str = "voltadactyl.stopped";

/// Says how to stop a container, if a signal from Docker isn't enough.
const STOP_LABEL: &str = "voltadactyl.stop";

/// How a game wants to be stopped.
#[derive(Clone)]
pub enum Stop {
    /// A command for its console.
    Command(String),
    Signal(String),
}

/// Everything needed to create a service's container.
pub struct Spec {
    pub container: String,
    pub name: String,
    pub image: String,
    /// Whether the panel built the image, so that it can't be downloaded.
    pub is_built: bool,
    /// How to download the image, if it's private.
    pub login: Option<DockerCredentials>,
    pub port: i32,
    /// The ports in the container that get the public port, such as 80/tcp.
    pub open: Vec<String>,
    pub public_port: Option<i32>,
    /// The ports that are the same in the container and outside, for TCP and UDP.
    pub same_ports: Vec<i32>,
    pub domain: Option<String>,
    pub env: Vec<String>,
    pub entrypoint: Option<Vec<String>>,
    pub command: Option<Vec<String>>,
    /// Game servers read commands from a terminal and take a while to save.
    pub is_game: bool,
    /// Who to run as, instead of what the image says. It also owns the data.
    pub user: Option<&'static str>,
    pub stop: Option<Stop>,
    pub data: Option<&'static str>,
    pub limits: Limits,
    pub is_suspended: bool,
}

/// How much of the server a service may use.
#[derive(Clone, Copy)]
pub struct Limits {
    pub memory_mb: Option<i32>,
    /// Thousandths of a CPU core.
    pub cpu_millis: Option<i32>,
}

pub async fn connect() -> Result<Docker, Error> {
    Docker::connect_with_local_defaults()?
        .negotiate_version()
        .await
}

fn is_status(error: &Error, status: u16) -> bool {
    matches!(error, Error::DockerResponseServerError { status_code, .. } if *status_code == status)
}

/// Ignores this status code, for when what we want is already the case.
fn allow(result: Result<(), Error>, status: u16) -> Result<(), Error> {
    match result {
        Err(error) if is_status(&error, status) => Ok(()),
        other => other,
    }
}

/// The state of every container the panel created, by container name.
pub async fn states(docker: &Docker) -> Result<HashMap<String, String>, Error> {
    let filters = HashMap::from([("label", vec![LABEL])]);
    let options = ListContainersOptionsBuilder::new()
        .all(true)
        .filters(&filters)
        .build();
    Ok(docker
        .list_containers(Some(options))
        .await?
        .into_iter()
        .filter_map(|container| {
            let name = container.names?.first()?.trim_start_matches('/').to_owned();
            Some((name, container.state?.to_string()))
        })
        .collect())
}

/// Whether Dokploy's proxy, which serves the domains, is on this server.
pub async fn has_proxy(docker: &Docker) -> Result<bool, Error> {
    let options = None::<InspectNetworkOptions>;
    match docker.inspect_network(PROXY_NETWORK, options).await {
        Ok(_) => Ok(true),
        Err(error) if is_status(&error, 404) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Starts the service, creating its container first if there isn't one.
pub async fn start(docker: &Docker, spec: Spec) -> Result<(), Error> {
    let container = spec.container.clone();
    prepare(docker, spec).await?;
    start_again(docker, &container).await
}

/// Creates the service's container if there isn't one, without starting it.
pub async fn prepare(docker: &Docker, spec: Spec) -> Result<(), Error> {
    let container = spec.container.clone();
    if inspect(docker, &container).await?.is_none() {
        let image = with_tag(&spec.image);
        if !spec.is_built {
            pull(docker, &image, spec.login.clone()).await?;
        }
        let volumes = spec
            .data
            .map(|target| (container.clone(), target.to_owned()));
        let volumes = volumes.into_iter().map(|volume| (volume, false));
        create(docker, spec, image, volumes.collect(), false).await?;
    }
    Ok(())
}

/// One container of a service that has several.
pub struct Part {
    /// What it's called in the Compose file.
    pub name: String,
    pub container: String,
    pub state: String,
}

/// The label with the name of what a container, volume or network of Docker Compose belongs to.
fn group(project: &str) -> HashMap<String, Vec<String>> {
    let label = format!("com.docker.compose.project={project}");
    HashMap::from([("label".into(), vec![label])])
}

/// The containers that a Compose file made, in order.
pub async fn parts(docker: &Docker, project: &str) -> Result<Vec<Part>, Error> {
    let options = ListContainersOptionsBuilder::new()
        .all(true)
        .filters(&group(project))
        .build();
    let found = docker.list_containers(Some(options)).await?;
    let mut parts: Vec<_> = found
        .into_iter()
        .filter_map(|container| {
            Some(Part {
                name: container.labels?.remove("com.docker.compose.service")?,
                container: container.names?.first()?.trim_start_matches('/').into(),
                state: container.state?.to_string(),
            })
        })
        .collect();
    parts.sort_by(|a, b| (&a.name, &a.container).cmp(&(&b.name, &b.container)));
    Ok(parts)
}

/// The containers of a service besides its main one.
async fn others(docker: &Docker, container: &str) -> Result<Vec<String>, Error> {
    let parts = parts(docker, container).await?.into_iter();
    let others = parts.map(|part| part.container);
    Ok(others.filter(|name| name != container).collect())
}

/// The networks that the panel adds a service to.
#[derive(Clone, Copy)]
pub struct Shared<'a> {
    /// What other services call it.
    pub name: &'a str,
    pub has_domain: bool,
}

/// Lets other services reach the main container of a Compose file, and Dokploy's proxy if it has
/// a domain.
pub async fn share(docker: &Docker, container: &str, shared: Shared<'_>) -> Result<(), Error> {
    let options = None::<InspectContainerOptions>;
    let found = docker.inspect_container(container, options).await?;
    let mode = found.host_config.and_then(|config| config.network_mode);
    if mode.is_some_and(|mode| mode == "host" || mode == "none" || mode.starts_with("container:")) {
        return Ok(());
    }
    create_network(docker).await?;
    let alias = EndpointSettings {
        aliases: Some(vec![shared.name.into()]),
        ..Default::default()
    };
    let networks = [(NETWORK, Some(alias))]
        .into_iter()
        .chain(shared.has_domain.then_some((PROXY_NETWORK, None)));
    let joined = found
        .network_settings
        .and_then(|settings| settings.networks);
    let joined = joined.unwrap_or_default();
    for (network, endpoint_config) in networks {
        if joined.contains_key(network) {
            continue;
        }
        let connect = NetworkConnectRequest {
            container: container.into(),
            endpoint_config,
        };
        docker.connect_network(network, connect).await?;
    }
    Ok(())
}

/// Stops a service, if it exists and runs.
pub async fn stop(docker: &Docker, container: &str) -> Result<(), Error> {
    stop_one(docker, container).await?;
    for other in others(docker, container).await? {
        stop_one(docker, &other).await?;
    }
    Ok(())
}

async fn stop_one(docker: &Docker, container: &str) -> Result<(), Error> {
    let options = None::<InspectContainerOptions>;
    let found = match docker.inspect_container(container, options).await {
        Ok(found) => found,
        Err(error) if is_status(&error, 404) => return Ok(()),
        Err(error) => return Err(error),
    };
    let is_running = found.state.and_then(|state| state.running) == Some(true);
    let labels = found.config.and_then(|config| config.labels);
    let how = labels.and_then(|mut labels| labels.remove(STOP_LABEL));
    let signal = match how {
        Some(how) if how.starts_with('^') => Some(how[1..].to_owned()),
        Some(command) if is_running => match ask_to_stop(docker, container, &command).await {
            Ok(()) => Some(QUIET_SIGNAL.into()),
            Err(error) => {
                tracing::warn!(%error, container, "couldn't ask a game to stop");
                None
            }
        },
        _ => None,
    };
    let options = StopContainerOptions { signal, t: None };
    let stopped = docker.stop_container(container, Some(options)).await;
    allow(allow(stopped.map(drop), 304), 404)
}

/// Does nothing by itself, so that a game gets the time to follow its command.
const QUIET_SIGNAL: &str = "SIGCONT";

async fn ask_to_stop(docker: &Docker, container: &str, command: &str) -> Result<(), Error> {
    // After any signal, Docker doesn't start it again once it exits.
    let options = KillContainerOptionsBuilder::new()
        .signal(QUIET_SIGNAL)
        .build();
    docker.kill_container(container, Some(options)).await?;
    type_in(docker, container, command).await
}

/// Types a line into the terminal of a container's own program.
pub async fn type_in(docker: &Docker, container: &str, text: &str) -> Result<(), Error> {
    let options = AttachContainerOptionsBuilder::new()
        .stdin(true)
        .stream(true)
        .build();
    let mut attached = docker.attach_container(container, Some(options)).await?;
    attached
        .input
        .write_all(format!("{text}\n").as_bytes())
        .await?;
    attached.input.flush().await?;
    // Closing it right away can lose what was just sent.
    sleep(Duration::from_millis(200)).await;
    Ok(())
}

/// Whether a container runs right now.
pub async fn is_running(docker: &Docker, container: &str) -> Result<bool, Error> {
    let found = inspect(docker, container).await?;
    Ok(found.and_then(|found| found.state?.running) == Some(true))
}

/// Starts a service that was just stopped.
pub async fn start_again(docker: &Docker, container: &str) -> Result<(), Error> {
    for other in others(docker, container).await? {
        docker
            .start_container(&other, None::<StartContainerOptions>)
            .await?;
    }
    docker
        .start_container(container, None::<StartContainerOptions>)
        .await
        .map(drop)
}

/// Finds a container, bringing it back first if replacing it was cut short.
pub async fn inspect(
    docker: &Docker,
    container: &str,
) -> Result<Option<ContainerInspectResponse>, Error> {
    let get = || docker.inspect_container(container, None::<InspectContainerOptions>);
    match get().await {
        Ok(found) => return Ok(Some(found)),
        Err(error) if is_status(&error, 404) => {}
        Err(error) => return Err(error),
    }
    match rename(docker, &previous(container), container).await {
        Ok(()) => get().await.map(Some),
        Err(error) if is_status(&error, 404) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The name a container has while its replacement is being started.
fn previous(container: &str) -> String {
    format!("{container}-previous")
}

async fn rename(docker: &Docker, from: &str, to: &str) -> Result<(), Error> {
    let options = RenameContainerOptionsBuilder::new().name(to).build();
    docker.rename_container(from, options).await
}

/// The volumes a container uses, with where they are inside it.
fn volumes(container: &ContainerInspectResponse) -> Vec<(String, String)> {
    container
        .mounts
        .iter()
        .flatten()
        .filter(|mount| mount.typ.as_deref() == Some("volume"))
        .filter_map(|mount| Some((mount.name.clone()?, mount.destination.clone()?)))
        .collect()
}

/// The volumes of every container of a service. Those of the others start with their name.
async fn all_volumes(docker: &Docker, container: &str) -> Result<Vec<(String, String)>, Error> {
    let main = inspect(docker, container).await?;
    let mut all = main.as_ref().map(volumes).unwrap_or_default();
    for part in parts(docker, container).await? {
        if part.container == container {
            continue;
        }
        let options = None::<InspectContainerOptions>;
        let found = docker.inspect_container(&part.container, options).await?;
        for (name, folder) in volumes(&found) {
            if !all.iter().any(|(known, _)| *known == name) {
                all.push((name, format!("/{}{folder}", part.name)));
            }
        }
    }
    Ok(all)
}

/// Runs a service on an image that was just built, keeping its volumes.
pub async fn deploy(docker: &Docker, spec: Spec) -> Result<(), Error> {
    if inspect(docker, &spec.container).await?.is_some() {
        let image = spec.image.clone();
        swap(docker, spec, Some(image)).await
    } else {
        start(docker, spec).await
    }
}

/// Swaps the service's container for one with new settings, on the same image and volumes.
/// If that fails, the old container is put back.
pub async fn replace(docker: &Docker, spec: Spec) -> Result<(), Error> {
    swap(docker, spec, None).await
}

async fn swap(docker: &Docker, spec: Spec, image: Option<String>) -> Result<(), Error> {
    let container = spec.container.clone();
    let Some(old) = inspect(docker, &container).await? else {
        return Ok(());
    };
    let status = old.state.as_ref().and_then(|state| state.status);
    let was_stopped = match status {
        Some(ContainerStateStatusEnum::EXITED) => true,
        Some(ContainerStateStatusEnum::CREATED) => {
            let labels = old
                .config
                .as_ref()
                .and_then(|config| config.labels.as_ref());
            labels.is_some_and(|labels| labels.contains_key(STOPPED_LABEL))
        }
        _ => spec.is_suspended,
    };
    let is_new = image.is_some();
    let image = image
        .or(old.image.clone())
        .unwrap_or_else(|| with_tag(&spec.image));

    let previous = previous(&container);
    remove_container(docker, &previous).await?;
    if !was_stopped {
        stop(docker, &container).await?;
    }
    rename(docker, &container, &previous).await?;

    let start = async {
        let volumes = volumes(&old).into_iter().map(|volume| (volume, false));
        create(docker, spec, image, volumes.collect(), was_stopped).await?;
        if !was_stopped {
            docker
                .start_container(&container, None::<StartContainerOptions>)
                .await?;
            if is_new {
                watch(docker, &container).await?;
            }
        }
        Ok(())
    };
    if let Err(error) = start.await {
        remove_container(docker, &container).await?;
        rename(docker, &previous, &container).await?;
        if !was_stopped {
            // It may not have been able to run before either, so the first error matters more.
            let _ = docker
                .start_container(&container, None::<StartContainerOptions>)
                .await;
        }
        return Err(error);
    }
    remove_container(docker, &previous).await
}

/// How long copying something large to another server may take.
const COPY_TIME: Duration = Duration::from_secs(12 * 60 * 60);

/// Copies a service with its data to another server and runs it there. Then `save` makes the
/// move final, and only after that the old one is deleted.
///
/// If anything fails before that, the old one runs again.
pub async fn transfer(
    from: &Docker,
    to: &Docker,
    spec: Spec,
    save: impl Future<Output = Result<(), String>>,
) -> Result<(), String> {
    let explain = |error: Error| explain(&error);
    let container = spec.container.clone();
    let Some(old) = inspect(from, &container).await.map_err(explain)? else {
        return save.await;
    };
    let status = old.state.as_ref().and_then(|state| state.status);
    let was_running = matches!(
        status,
        Some(ContainerStateStatusEnum::RUNNING | ContainerStateStatusEnum::RESTARTING)
    );
    let to = &to.clone().with_timeout(COPY_TIME);
    let built_image = spec.is_built.then(|| spec.image.clone());

    let copy = async {
        // Only there if an earlier move was cut short, because this name is unique.
        remove(to, &container).await?;
        let image = with_tag(&spec.image);
        if spec.is_built {
            copy_image(from, to, &image).await?;
        } else {
            pull(to, &image, spec.login.clone()).await?;
        }
        stop(from, &container).await?;
        // Otherwise someone could still change files that are already copied.
        remove_container(from, &helper(&container)).await?;
        let volumes = volumes(&old);
        let mounts = volumes.iter().map(|volume| (volume.clone(), true));
        create(to, spec, image, mounts.collect(), !was_running).await?;
        for (_, folder) in volumes {
            copy_folder(from, to, &container, &folder).await?;
        }
        if was_running {
            to.start_container(&container, None::<StartContainerOptions>)
                .await?;
            watch(to, &container).await?;
        }
        Ok(())
    };
    let result = match copy.await {
        Ok(()) => save.await,
        Err(error) => Err(explain(error)),
    };
    if let Err(reason) = result {
        if let Err(error) = remove(to, &container).await {
            tracing::warn!(%error, container, "couldn't clean up after a failed move");
        }
        if let Some(image) = built_image {
            remove_image(to, &image).await;
        }
        if was_running {
            from.start_container(&container, None::<StartContainerOptions>)
                .await
                .map_err(explain)?;
        }
        return Err(reason);
    }
    // It already runs on the other server, so this can't undo the move.
    if let Err(error) = remove(from, &container).await {
        tracing::error!(%error, container, "couldn't delete a service that was moved");
    }
    if let Some(image) = built_image {
        remove_image(from, &image).await;
    }
    Ok(())
}

/// The image of the helpers. Its number changes along with the Dockerfile.
const HELPER_IMAGE: &str = "voltadactyl-files:2";
const HELPER_DOCKERFILE: &str = include_str!("files.Dockerfile");

/// Stops by itself after ten minutes without anyone using it.
const HELPER_SCRIPT: &str = "idle=0; while [ $idle -lt 10 ]; do sleep 60; \
     if grep -qsE '^(sftp-server|zip|unzip|tar)$' /proc/[0-9]*/comm; then idle=0; else idle=$((idle + 1)); fi; done";

/// Runs as the owner of the folder, who needs a name for the SFTP server to start.
const SFTP_SCRIPT: &str = "set -- \"$1\" $(stat -c '%u %g' \"$1\"); \
     getent passwd \"$2\" > /dev/null || echo \"files:x:$2:$3::/:/bin/sh\" >> /etc/passwd; \
     exec setpriv --reuid \"$2\" --regid \"$3\" --clear-groups /usr/lib/openssh/sftp-server -d \"$1\"";

/// Runs a script from the environment, with its arguments, as the owner of the folder.
const FILES_SCRIPT: &str = "folder=$1; shift; exec setpriv --reuid \"$(stat -c %u \"$folder\")\" \
     --regid \"$(stat -c %g \"$folder\")\" --clear-groups bash -c \"$SCRIPT\" bash \"$@\"";

/// The name of the container that gives access to a service's files.
fn helper(container: &str) -> String {
    format!("{container}-files")
}

/// A connection to an SFTP server.
pub type Sftp = Join<Pin<Box<dyn AsyncRead + Send>>, Pin<Box<dyn AsyncWrite + Send>>>;

/// Starts an SFTP server with a service's volumes. Returns the connection, and the folders where
/// the volumes are.
pub async fn open_files(docker: &Docker, container: &str) -> Result<(Sftp, Vec<String>), String> {
    let volumes = file_volumes(docker, container).await?;
    let folders: Vec<String> = volumes.iter().map(|(_, folder)| folder.clone()).collect();

    let open = async {
        start_helper(docker, container, &volumes).await?;
        match start_sftp(docker, container, &folders[0]).await {
            // It may have just stopped by itself.
            Err(error) if is_status(&error, 404) || is_status(&error, 409) => {
                remove_container(docker, &helper(container)).await?;
                start_helper(docker, container, &volumes).await?;
                start_sftp(docker, container, &folders[0]).await
            }
            other => other,
        }
    };
    let connection = open.await.map_err(|error| explain(&error))?;
    Ok((connection, folders))
}

/// Runs a script with a service's files, as their owner. Returns its exit code and output.
pub async fn run_with_files(
    docker: &Docker,
    container: &str,
    script: &str,
    mut env: Vec<String>,
    arguments: Vec<String>,
) -> Result<(Option<i64>, Vec<u8>), String> {
    let volumes = file_volumes(docker, container).await?;
    env.push(format!("SCRIPT={script}"));
    let command = ["sh", "-c", FILES_SCRIPT, "sh", &volumes[0].1];
    let config = ExecConfig {
        cmd: Some(
            command
                .map(String::from)
                .into_iter()
                .chain(arguments)
                .collect(),
        ),
        env: Some(env),
        attach_stdout: Some(true),
        attach_stderr: Some(true),
        ..Default::default()
    };
    let work = async {
        start_helper(docker, container, &volumes).await?;
        let id = docker.create_exec(&helper(container), config).await?.id;
        let mut text = Vec::new();
        if let StartExecResults::Attached { mut output, .. } =
            docker.start_exec(&id, None::<StartExecOptions>).await?
        {
            while let Some(part) = output.next().await {
                text.extend_from_slice(&part?.into_bytes());
            }
        }
        Ok((docker.inspect_exec(&id).await?.exit_code, text))
    };
    work.await.map_err(|error: Error| explain(&error))
}

/// The volumes with a service's files, with the most important one first.
async fn file_volumes(docker: &Docker, container: &str) -> Result<Vec<(String, String)>, String> {
    let explain = |error: Error| explain(&error);
    if inspect(docker, container).await.map_err(explain)?.is_none() {
        return Err("Start this service once to get files.".into());
    }
    let mut volumes = all_volumes(docker, container).await.map_err(explain)?;
    if volumes.is_empty() {
        return Err("This service doesn't keep any files.".into());
    }
    // The service's own volume is the one with the same name.
    volumes.sort_by_key(|(name, folder)| (name != container, folder.clone()));
    Ok(volumes)
}

/// What helpers need to work with files of any owner.
const HELPER_CAPABILITIES: [&str; 6] = [
    "CHOWN",
    "DAC_OVERRIDE",
    "FOWNER",
    "FSETID",
    "SETGID",
    "SETUID",
];

/// Builds the helper image if a node doesn't have it yet.
async fn prepare_helper(docker: &Docker) -> Result<(), Error> {
    // Docker refuses to build the same image twice at once.
    static BUILDING: Mutex<()> = Mutex::const_new(());
    let _building = BUILDING.lock().await;
    let options = None::<InspectImageOptions>;
    if docker.inspect_image(HELPER_IMAGE, options).await.is_ok() {
        return Ok(());
    }
    let code = stream::iter([Ok(tar("Dockerfile", HELPER_DOCKERFILE.as_bytes()))]);
    build(
        docker,
        HELPER_IMAGE,
        "Dockerfile",
        HashMap::new(),
        code,
        |_| {},
    )
    .await
}

async fn start_helper(
    docker: &Docker,
    container: &str,
    volumes: &[(String, String)],
) -> Result<(), Error> {
    // Only one at a time, so that two visitors don't get in each other's way.
    static TURN: Mutex<()> = Mutex::const_new(());
    let _turn = TURN.lock().await;

    let name = helper(container);
    let options = None::<InspectContainerOptions>;
    if let Ok(found) = docker.inspect_container(&name, options).await {
        let runs = found.state.as_ref().and_then(|state| state.running) == Some(true);
        let used: HashSet<_> = self::volumes(&found).into_iter().collect();
        // The panel may have been updated in the meantime.
        let image = found
            .config
            .as_ref()
            .and_then(|config| config.image.as_deref());
        if runs && image == Some(HELPER_IMAGE) && used == volumes.iter().cloned().collect() {
            return Ok(());
        }
        remove_container(docker, &name).await?;
    }

    let options = None::<InspectImageOptions>;
    if docker.inspect_image(HELPER_IMAGE, options).await.is_err() {
        prepare_helper(docker).await?;
    }
    let mounts = volumes.iter().map(|(name, target)| Mount {
        typ: Some(MountType::VOLUME),
        source: Some(name.clone()),
        target: Some(target.clone()),
        volume_options: Some(MountVolumeOptions {
            no_copy: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    });
    let body = ContainerCreateBody {
        image: Some(HELPER_IMAGE.into()),
        cmd: Some(vec!["sh".into(), "-c".into(), HELPER_SCRIPT.into()]),
        host_config: Some(HostConfig {
            auto_remove: Some(true),
            init: Some(true),
            mounts: Some(mounts.collect()),
            network_mode: Some("none".into()),
            cap_drop: Some(vec!["ALL".into()]),
            cap_add: Some(HELPER_CAPABILITIES.map(String::from).into()),
            security_opt: Some(vec!["no-new-privileges".into()]),
            memory: Some(256 * 1024 * 1024),
            pids_limit: Some(100),
            ..Default::default()
        }),
        ..Default::default()
    };
    let options = CreateContainerOptionsBuilder::new().name(&name).build();
    docker.create_container(Some(options), body).await?;
    docker
        .start_container(&name, None::<StartContainerOptions>)
        .await?;
    Ok(())
}

async fn start_sftp(docker: &Docker, container: &str, folder: &str) -> Result<Sftp, Error> {
    let config = ExecConfig {
        cmd: Some(
            ["sh", "-c", SFTP_SCRIPT, "sh", folder]
                .map(String::from)
                .into(),
        ),
        attach_stdin: Some(true),
        attach_stdout: Some(true),
        attach_stderr: Some(true),
        ..Default::default()
    };
    let id = docker.create_exec(&helper(container), config).await?.id;
    let options = None::<StartExecOptions>;
    let StartExecResults::Attached { output, input } = docker.start_exec(&id, options).await?
    else {
        return Err(io::Error::other("the SFTP server started without a connection").into());
    };
    let output = output.filter_map(async |part| match part {
        Ok(LogOutput::StdOut { message }) => Some(Ok(message)),
        Ok(other) => {
            tracing::warn!("the SFTP server said: {other}");
            None
        }
        Err(error) => Some(Err(io::Error::other(error))),
    });
    Ok(join(Box::pin(StreamReader::new(output.boxed())), input))
}

/// The volume on each node that holds backups.
const BACKUPS: &str = "voltadactyl-backups";
/// Copies files to and from storage that works like Amazon S3.
const RCLONE_IMAGE: &str = "rclone/rclone:1";

/// Something that runs once in a container of its own.
struct Job<'a> {
    name: &'a str,
    image: &'a str,
    entrypoint: Vec<String>,
    command: Vec<String>,
    env: Vec<String>,
    mounts: Vec<Mount>,
    has_network: bool,
    /// Whether it does more than copying files.
    is_heavy: bool,
}

/// The tool that runs Compose files.
const COMPOSE_IMAGE: &str = "docker:29-cli";

fn compose_job(container: &str) -> String {
    format!("{container}-compose")
}

/// Runs a script with Docker Compose for a service, and returns what it printed. Fails with the
/// part of that which says why.
pub async fn compose(
    docker: &Docker,
    project: &str,
    script: &str,
    files: &[(&str, &str)],
) -> Result<String, String> {
    let socket = Mount {
        typ: Some(MountType::BIND),
        source: Some("/var/run/docker.sock".into()),
        target: Some("/var/run/docker.sock".into()),
        ..Default::default()
    };
    let job = Job {
        name: &compose_job(project),
        image: COMPOSE_IMAGE,
        entrypoint: vec!["sh".into(), "-c".into()],
        command: vec![script.into()],
        env: vec![format!("PROJECT={project}")],
        mounts: vec![socket],
        has_network: false,
        is_heavy: true,
    };
    let (code, text) = finish_job(docker, job, files).await?;
    if code == Some(0) {
        return Ok(text);
    }
    let lines: Vec<_> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let last = lines[lines.len().saturating_sub(3)..].join("\n");
    Err(if last.is_empty() {
        "Docker Compose stopped without saying why.".into()
    } else {
        last.chars().take(1000).collect()
    })
}

fn volume(name: &str, target: String, read_only: bool) -> Mount {
    Mount {
        typ: Some(MountType::VOLUME),
        source: Some(name.into()),
        target: Some(target),
        read_only: Some(read_only),
        volume_options: Some(MountVolumeOptions {
            no_copy: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    }
}

async fn create_job(docker: &Docker, job: Job<'_>) -> Result<(), Error> {
    remove_container(docker, job.name).await?;
    if docker
        .inspect_image(job.image, None::<InspectImageOptions>)
        .await
        .is_err()
    {
        if job.image == HELPER_IMAGE {
            prepare_helper(docker).await?;
        } else {
            pull(docker, job.image, None).await?;
        }
    }
    let body = ContainerCreateBody {
        image: Some(job.image.into()),
        entrypoint: Some(job.entrypoint),
        cmd: Some(job.command),
        env: Some(job.env),
        attach_stdout: Some(true),
        host_config: Some(HostConfig {
            mounts: Some(job.mounts),
            network_mode: (!job.has_network).then(|| "none".into()),
            cap_drop: Some(vec!["ALL".into()]),
            cap_add: Some(HELPER_CAPABILITIES.map(String::from).into()),
            security_opt: Some(vec!["no-new-privileges".into()]),
            memory: Some(if job.is_heavy { 2048 } else { 512 } * 1024 * 1024),
            // Other services go first when it's busy.
            cpu_shares: Some(256),
            pids_limit: Some(if job.is_heavy { 1000 } else { 200 }),
            ..Default::default()
        }),
        ..Default::default()
    };
    let options = CreateContainerOptionsBuilder::new().name(job.name).build();
    docker.create_container(Some(options), body).await?;
    Ok(())
}

/// Runs a job until it's done and returns what it printed. Fails with the last line of that.
async fn run_job(docker: &Docker, job: Job<'_>) -> Result<String, String> {
    let (code, text) = finish_job(docker, job, &[]).await?;
    if code == Some(0) {
        return Ok(text);
    }
    let last = text.lines().rfind(|line| !line.trim().is_empty());
    let last = last.unwrap_or("It stopped without saying why.");
    Err(last.chars().take(1000).collect())
}

/// Runs a job until it's done, after putting files at their paths in it. Returns its exit code and
/// what it printed.
async fn finish_job(
    docker: &Docker,
    job: Job<'_>,
    files: &[(&str, &str)],
) -> Result<(Option<i64>, String), String> {
    let name = job.name.to_owned();
    let work = async {
        create_job(docker, job).await?;
        for (path, text) in files {
            let options = UploadToContainerOptionsBuilder::new().path("/").build();
            let file = stream::iter([Ok(Bytes::from(tar(path, text.as_bytes())))]);
            docker
                .upload_to_container(&name, Some(options), body_try_stream(file))
                .await?;
        }
        docker
            .start_container(&name, None::<StartContainerOptions>)
            .await?;
        // Asking again and again also survives a connection that can't stay open for hours.
        let mut failures = 0;
        let code = loop {
            sleep(Duration::from_millis(400)).await;
            let options = None::<InspectContainerOptions>;
            match docker.inspect_container(&name, options).await {
                Ok(found) => {
                    failures = 0;
                    let state = found.state.unwrap_or_default();
                    if state.running != Some(true) {
                        break state.exit_code;
                    }
                }
                Err(error) if failures >= 150 || is_status(&error, 404) => return Err(error),
                Err(_) => failures += 1,
            }
        };
        Ok((code, logs(docker, &name).await?))
    };
    let result = work.await.map_err(|error| explain(&error));
    if let Err(error) = remove_container(docker, &name).await {
        tracing::warn!(%error, name, "couldn't clean up a job");
    }
    result
}

fn install_job(container: &str) -> String {
    format!("{container}-install")
}

/// Runs the script of an egg that downloads a game to a service's volume. Returns its exit code
/// and what it printed.
pub async fn install(
    docker: &Docker,
    container: &str,
    install: &Install,
    env: Vec<String>,
) -> Result<(Option<i64>, String), String> {
    const SCRIPT: &str = "mnt/install/install.sh";
    let job = Job {
        name: &install_job(container),
        image: &with_tag(&install.image),
        entrypoint: install
            .entrypoint
            .split_whitespace()
            .map(Into::into)
            .collect(),
        command: vec![format!("/{SCRIPT}")],
        env,
        mounts: vec![volume(container, "/mnt/server".into(), false)],
        has_network: true,
        is_heavy: true,
    };
    finish_job(docker, job, &[(SCRIPT, &install.script)]).await
}

/// What an install has printed until now.
pub async fn install_log(docker: &Docker, container: &str) -> Result<String, Error> {
    logs(docker, &install_job(container)).await
}

pub async fn stop_install(docker: &Docker, container: &str) -> Result<(), Error> {
    remove_container(docker, &install_job(container)).await
}

/// Gives all files in a service's volume to a user, and makes the volume if it isn't there.
pub async fn give_files(docker: &Docker, container: &str, user: &str) -> Result<(), String> {
    let job = Job {
        name: &install_job(container),
        image: HELPER_IMAGE,
        entrypoint: vec!["chown".into(), "-R".into(), "-h".into()],
        command: vec![user.into(), "/data".into()],
        env: Vec::new(),
        mounts: vec![volume(container, "/data".into(), false)],
        has_network: false,
        is_heavy: false,
    };
    run_job(docker, job).await.map(drop)
}

fn backup_job(container: &str) -> String {
    format!("{container}-backup")
}

/// Runs a script with all of a service's volumes and the node's backups.
async fn with_data(
    docker: &Docker,
    container: &str,
    file: &str,
    script: &str,
    read_only: bool,
) -> Result<String, String> {
    let explain = |error: Error| explain(&error);
    if inspect(docker, container).await.map_err(explain)?.is_none() {
        return Err("Start this service once, so that it has data.".into());
    }
    let volumes = all_volumes(docker, container).await.map_err(explain)?;
    if volumes.is_empty() {
        return Err("This service doesn't keep any data.".into());
    }
    // Named after where they are in the service, which stays the same on every node.
    let mounts = volumes.iter().map(|(name, folder)| {
        let folder = folder.trim_matches('/').replace('/', "_");
        volume(name, format!("/data/{folder}"), read_only)
    });
    let job = Job {
        name: &backup_job(container),
        image: HELPER_IMAGE,
        entrypoint: vec!["bash".into(), "-c".into()],
        command: vec![script.into()],
        env: vec![format!("FILE={file}")],
        mounts: mounts
            .chain([volume(BACKUPS, "/backups".into(), false)])
            .collect(),
        has_network: false,
        is_heavy: false,
    };
    run_job(docker, job).await
}

/// Saves a service's volumes to a file on its node, and returns the size of that.
pub async fn back_up(docker: &Docker, container: &str, file: &str) -> Result<i64, String> {
    let script = include_str!("scripts/backup.sh");
    let text = with_data(docker, container, file, script, true).await?;
    let size = text.lines().rev().find_map(|line| line.trim().parse().ok());
    size.ok_or_else(|| "The backup has no size.".into())
}

/// Replaces what's in a service's volumes with a file on its node. The service has to be stopped.
pub async fn restore(docker: &Docker, container: &str, file: &str) -> Result<(), String> {
    // Otherwise someone could still change files.
    remove_container(docker, &helper(container))
        .await
        .map_err(|error| explain(&error))?;
    let script = include_str!("scripts/restore.sh");
    with_data(docker, container, file, script, false)
        .await
        .map(drop)
}

/// Stops a job that another run of the panel started.
pub async fn stop_backup(docker: &Docker, container: &str) -> Result<(), Error> {
    remove_container(docker, &backup_job(container)).await
}

/// Deletes a backup from a node, also if it isn't complete.
pub async fn remove_backup(docker: &Docker, file: &str) -> Result<(), String> {
    let job = Job {
        name: &format!("{file}-remove"),
        image: HELPER_IMAGE,
        entrypoint: vec!["rm".into(), "-f".into()],
        command: vec![format!("/backups/{file}"), format!("/backups/{file}.part")],
        env: Vec::new(),
        mounts: vec![volume(BACKUPS, "/backups".into(), false)],
        has_network: false,
        is_heavy: false,
    };
    run_job(docker, job).await.map(drop)
}

/// Freezes a service, so that its files don't change. Returns whether it was running.
pub async fn pause(docker: &Docker, container: &str) -> Result<bool, Error> {
    let mut was_running = pause_one(docker, container).await?;
    for other in others(docker, container).await? {
        was_running |= pause_one(docker, &other).await?;
    }
    Ok(was_running)
}

async fn pause_one(docker: &Docker, container: &str) -> Result<bool, Error> {
    match docker.pause_container(container).await {
        Ok(()) => Ok(true),
        Err(error) if is_status(&error, 409) || is_status(&error, 404) => Ok(false),
        // Docker also answers this if it isn't running.
        Err(Error::DockerResponseServerError { message, .. })
            if message.contains("is not running") =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

pub async fn unpause(docker: &Docker, container: &str) -> Result<(), Error> {
    unpause_one(docker, container).await?;
    for other in others(docker, container).await? {
        unpause_one(docker, &other).await?;
    }
    Ok(())
}

async fn unpause_one(docker: &Docker, container: &str) -> Result<(), Error> {
    match docker.unpause_container(container).await {
        Err(Error::DockerResponseServerError { message, .. })
            if message.contains("is not paused") || message.contains("No such container") =>
        {
            Ok(())
        }
        other => other,
    }
}

fn rclone<'a>(name: &'a str, command: &[&str], env: Vec<String>, with_backups: bool) -> Job<'a> {
    let options = [
        "--log-level=ERROR",
        "--retries=2",
        "--low-level-retries=3",
        "--contimeout=15s",
        "--s3-no-check-bucket",
    ];
    let backups = with_backups.then(|| volume(BACKUPS, "/backups".into(), false));
    Job {
        name,
        image: RCLONE_IMAGE,
        entrypoint: vec!["rclone".into()],
        // The command's own options come last, because those win.
        command: command[..1]
            .iter()
            .chain(&options)
            .chain(&command[1..])
            .map(|&part| part.into())
            .collect(),
        env,
        mounts: backups.into_iter().collect(),
        has_network: true,
        is_heavy: false,
    }
}

/// Runs rclone on a node, which reaches the node's backups in /backups if it's for a service. The
/// environment has the remote that the arguments use.
pub async fn run_rclone(
    docker: &Docker,
    container: Option<&str>,
    command: &[&str],
    env: Vec<String>,
) -> Result<(), String> {
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|error| error.to_string())?;
    // One for a service has a fixed name, so that the panel can find it after a restart.
    let name = container.map_or_else(
        || format!("voltadactyl-rclone-{:x}", u64::from_ne_bytes(random)),
        backup_job,
    );
    let job = rclone(&name, command, env, container.is_some());
    let Err(reason) = run_job(docker, job).await else {
        return Ok(());
    };
    // The end says what's wrong, after the time and what it was doing.
    let marks = [
        " ERROR : ",
        " CRITICAL: ",
        "api error ",
        "request send failed, ",
    ];
    let reason = marks.iter().fold(&*reason, |reason, mark| {
        reason.split_once(mark).map_or(reason, |(_, end)| end)
    });
    Err(reason.chars().take(300).collect())
}

/// Reads a backup from the node, or from a bucket with these arguments for rclone.
pub async fn read_backup(
    docker: &Docker,
    file: &str,
    size: i64,
    bucket: Option<(&str, Vec<String>)>,
) -> Result<impl Stream<Item = io::Result<Bytes>> + Send + 'static, String> {
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|error| error.to_string())?;
    let name = format!("voltadactyl-read-{:x}", u64::from_ne_bytes(random));
    let job = match bucket {
        Some((path, env)) => rclone(&name, &["cat", path], env, false),
        None => Job {
            name: &name,
            image: HELPER_IMAGE,
            entrypoint: vec!["cat".into()],
            command: vec![format!("/backups/{file}")],
            env: Vec::new(),
            mounts: vec![volume(BACKUPS, "/backups".into(), true)],
            has_network: false,
            is_heavy: false,
        },
    };
    let start = async {
        create_job(docker, job).await?;
        let options = AttachContainerOptionsBuilder::new()
            .stdout(true)
            .stream(true)
            .build();
        let attached = docker.attach_container(&name, Some(options)).await?;
        docker
            .start_container(&name, None::<StartContainerOptions>)
            .await?;
        Ok(attached.output)
    };
    let mut output = match start.await {
        Ok(output) => output,
        Err(error) => {
            let _ = remove_container(docker, &name).await;
            return Err(explain(&error));
        }
    };
    let docker = docker.clone();
    Ok(pipe(move |pipe| async move {
        let mut left = size;
        loop {
            let part = tokio::select! {
                part = output.next() => part,
                // Someone stopped the download.
                () = pipe.closed() => {
                    left = 0;
                    None
                }
            };
            let Some(part) = part else { break };
            let part = match part {
                Ok(LogOutput::StdOut { message }) => Ok(message),
                Ok(_) => continue,
                Err(error) => Err(io::Error::other(error)),
            };
            left -= part.as_ref().map_or(0, |part| part.len() as i64);
            // Nobody is listening anymore if this fails.
            if pipe.send(part).await.is_err() {
                left = 0;
                break;
            }
        }
        if left > 0 {
            let _ = pipe
                .send(Err(io::Error::other("the backup was cut short")))
                .await;
        }
        if let Err(error) = remove_container(&docker, &name).await {
            tracing::warn!(%error, "couldn't clean up after reading a backup");
        }
    }))
}

/// A tar archive with one small file.
fn tar(name: &str, content: &[u8]) -> Vec<u8> {
    let mut header = [0u8; 512];
    let size = format!("{:011o}", content.len());
    let fields: [(usize, &[u8]); 7] = [
        (0, name.as_bytes()),
        (100, b"0000644"),
        (124, size.as_bytes()),
        (136, b"00000000000"),
        // The sum is made as if it's all spaces.
        (148, b"        "),
        (156, b"0"),
        (257, b"ustar\x0000"),
    ];
    for (start, value) in fields {
        header[start..start + value.len()].copy_from_slice(value);
    }
    let sum: u32 = header.iter().map(|&byte| u32::from(byte)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut archive = [&header, content].concat();
    // Files fill whole blocks, and two empty ones mark the end.
    archive.resize(archive.len().next_multiple_of(512) + 1024, 0);
    archive
}

/// What a container used since it started, and its memory right now.
#[derive(Clone, Copy)]
pub struct Counters {
    /// The time that processor cores worked for it.
    pub cpu_nanos: u64,
    pub memory: u64,
    pub received: u64,
    pub sent: u64,
}

/// Reads a container's counters, or nothing if it doesn't run.
pub async fn counters(docker: &Docker, container: &str) -> Option<Counters> {
    let options = StatsOptions {
        stream: false,
        one_shot: true,
    };
    let mut answers = pin!(docker.stats(container, Some(options)));
    let stats = answers.next().await?.ok()?;
    let memory = stats.memory_stats?;
    // Files that are only kept in case they're needed again don't count, like in Docker's own
    // numbers. The name depends on the version of Linux.
    let details = memory.stats.unwrap_or_default();
    let cached = details
        .get("inactive_file")
        .or(details.get("total_inactive_file"));
    let networks = stats.networks.unwrap_or_default();
    Some(Counters {
        cpu_nanos: stats.cpu_stats?.cpu_usage?.total_usage?,
        memory: memory.usage?.saturating_sub(*cached.unwrap_or(&0)),
        received: networks.values().filter_map(|one| one.rx_bytes).sum(),
        sent: networks.values().filter_map(|one| one.tx_bytes).sum(),
    })
}

/// Like [`counters`], but adds up every container if the service has several.
pub async fn counters_of(docker: &Docker, container: &str, has_parts: bool) -> Option<Counters> {
    let mut sum = counters(docker, container).await?;
    if has_parts {
        let others = others(docker, container).await.ok()?;
        let others = others.iter().map(|other| counters(docker, other));
        for one in join_all(others).await.into_iter().flatten() {
            sum.cpu_nanos += one.cpu_nanos;
            sum.memory += one.memory;
            sum.received += one.received;
            sum.sent += one.sent;
        }
    }
    Some(sum)
}

/// Runs a shell script in a running container and returns what it printed. Fails with the last
/// line of that.
pub async fn run(
    docker: &Docker,
    container: &str,
    script: &str,
    env: Vec<String>,
) -> Result<String, String> {
    let work = async {
        let config = ExecConfig {
            cmd: Some(vec!["sh".into(), "-c".into(), script.into()]),
            env: Some(env),
            attach_stdout: Some(true),
            attach_stderr: Some(true),
            ..Default::default()
        };
        let id = docker.create_exec(container, config).await?.id;
        let mut text = String::new();
        if let StartExecResults::Attached { mut output, .. } =
            docker.start_exec(&id, None::<StartExecOptions>).await?
        {
            while let Some(part) = output.next().await {
                text += &part?.to_string();
            }
        }
        let code = docker.inspect_exec(&id).await?.exit_code;
        Ok((code == Some(0), text))
    };
    match timeout(Duration::from_secs(30), work).await {
        Ok(Ok((true, text))) => Ok(plain(&text)),
        Ok(Ok((false, text))) => {
            let last = text.lines().rfind(|line| !line.trim().is_empty());
            Err(last.unwrap_or("nothing").chars().take(1000).collect())
        }
        Ok(Err(Error::DockerResponseServerError {
            status_code: 404 | 409,
            ..
        })) => Err("it isn't running. Start it first.".into()),
        Ok(Err(error)) => Err(explain(&error)),
        Err(_) => Err("it took too long to answer.".into()),
    }
}

async fn copy_image(from: &Docker, to: &Docker, image: &str) -> Result<(), Error> {
    let (from, name) = (from.clone(), image.to_owned());
    let file = pipe(move |pipe| async move {
        let options = None::<ExportImageOptions>;
        forward(from.export_image(&name, options), pipe).await;
    });
    let options = ImportImageOptions::default();
    let mut progress = to
        .import_image(options, body_try_stream(file), None)
        .boxed();
    while let Some(info) = progress.next().await {
        if let Some(message) = info?.error_detail.and_then(|error| error.message) {
            return Err(Error::DockerStreamError { error: message });
        }
    }
    Ok(())
}

/// Copies a folder between the containers with this name on two servers.
async fn copy_folder(
    from: &Docker,
    to: &Docker,
    container: &str,
    folder: &str,
) -> Result<(), Error> {
    let options = ContainerArchiveInfoOptionsBuilder::new()
        .path(folder)
        .build();
    let info = from.get_container_archive_info(container, Some(options));
    // Copying a link wouldn't copy what's in the folder it leads to.
    let target = info.await?.link_target;
    let folder = if target.is_empty() { folder } else { &target };
    let folder = folder.trim_end_matches('/');

    let options = DownloadFromContainerOptionsBuilder::new()
        .path(folder)
        .build();
    let (from, name) = (from.clone(), container.to_owned());
    let files = pipe(move |pipe| async move {
        forward(from.download_from_container(&name, Some(options)), pipe).await;
    });
    // The files are in a folder with the same name, which also carries that folder's owner.
    let parent = match folder.rsplit_once('/') {
        Some((parent, _)) if !parent.is_empty() => parent,
        _ => "/",
    };
    let options = UploadToContainerOptionsBuilder::new().path(parent).build();
    to.upload_to_container(container, Some(options), body_try_stream(files))
        .await
}

type Pipe = Sender<Result<Bytes, io::Error>>;

/// Runs a download on its own, so that an upload can take its output.
fn pipe<F: Future<Output = ()> + Send + 'static>(
    download: impl FnOnce(Pipe) -> F,
) -> impl Stream<Item = Result<Bytes, io::Error>> + Send + 'static {
    let (sender, receiver) = channel(16);
    tokio::spawn(download(sender));
    stream::unfold(receiver, async |mut receiver| {
        Some((receiver.recv().await?, receiver))
    })
}

async fn forward(chunks: impl Stream<Item = Result<Bytes, Error>>, pipe: Pipe) {
    let mut chunks = pin!(chunks);
    while let Some(chunk) = chunks.next().await {
        // The upload has failed if nobody is listening anymore.
        if pipe.send(chunk.map_err(io::Error::other)).await.is_err() {
            break;
        }
    }
}

/// Fails if a container stops within a few seconds, with the last lines it wrote.
pub async fn watch(docker: &Docker, container: &str) -> Result<(), Error> {
    for _ in 0..10 {
        sleep(Duration::from_millis(500)).await;
        let options = None::<InspectContainerOptions>;
        let found = docker.inspect_container(container, options).await?;
        let status = found.state.and_then(|state| state.status);
        let runs = status == Some(ContainerStateStatusEnum::RUNNING);
        if !runs || found.restart_count.is_some_and(|count| count > 0) {
            let logs = logs(docker, container).await?;
            let lines: Vec<_> = logs.trim().lines().collect();
            let last = lines[lines.len().saturating_sub(5)..].join("\n");
            return Err(Error::DockerStreamError {
                error: format!("It stopped right after it started. {last}"),
            });
        }
    }
    Ok(())
}

/// Creates a container with these volumes: a name, where it goes, and whether it stays empty
/// instead of starting with the image's own files.
async fn create(
    docker: &Docker,
    spec: Spec,
    image: String,
    volumes: Vec<((String, String), bool)>,
    stays_stopped: bool,
) -> Result<(), Error> {
    create_network(docker).await?;
    let mut labels = service_labels(
        &spec.container,
        &spec.name,
        spec.domain.as_deref(),
        spec.port,
    );
    if stays_stopped {
        labels.insert(STOPPED_LABEL.into(), "true".into());
    }
    match &spec.stop {
        Some(Stop::Command(command)) => labels.insert(STOP_LABEL.into(), command.clone()),
        Some(Stop::Signal(signal)) => labels.insert(STOP_LABEL.into(), format!("^{signal}")),
        None => None,
    };
    let public = spec.public_port.into_iter();
    let ports = public.flat_map(|public| spec.open.iter().map(move |port| (port.clone(), public)));
    let same = spec
        .same_ports
        .iter()
        .flat_map(|&port| ["tcp", "udp"].map(|protocol| (format!("{port}/{protocol}"), port)));
    let ports: HashMap<_, _> = ports
        .chain(same)
        .map(|(port, public)| {
            let binding = PortBinding {
                host_ip: None,
                host_port: Some(public.to_string()),
            };
            (port, Some(vec![binding]))
        })
        .collect();
    let exposed = spec.open.iter().chain(ports.keys()).cloned();
    let exposed: HashSet<String> = exposed.collect();
    let memory = spec.limits.memory_mb.map(|mb| i64::from(mb) * 1024 * 1024);
    let body = ContainerCreateBody {
        image: Some(image),
        env: Some(spec.env),
        cmd: spec.command,
        entrypoint: spec.entrypoint,
        exposed_ports: Some(exposed.into_iter().collect()),
        user: spec.user.map(Into::into),
        tty: Some(spec.is_game),
        open_stdin: Some(spec.is_game),
        stop_timeout: spec.is_game.then_some(60),
        labels: Some(labels),
        host_config: Some(HostConfig {
            network_mode: Some(NETWORK.into()),
            restart_policy: Some(RestartPolicy {
                name: Some(RestartPolicyNameEnum::UNLESS_STOPPED),
                maximum_retry_count: None,
            }),
            port_bindings: Some(ports),
            mounts: Some(
                volumes
                    .into_iter()
                    .map(|((name, target), is_empty)| Mount {
                        typ: Some(MountType::VOLUME),
                        source: Some(name),
                        target: Some(target),
                        volume_options: (is_empty || spec.user.is_some()).then(|| {
                            MountVolumeOptions {
                                no_copy: Some(true),
                                ..Default::default()
                            }
                        }),
                        ..Default::default()
                    })
                    .collect(),
            ),
            memory,
            // The same number, so that it can't use swap on top.
            memory_swap: memory,
            nano_cpus: spec
                .limits
                .cpu_millis
                .map(|millis| i64::from(millis) * 1_000_000),
            // Keeps a chatty service from filling the disk.
            log_config: Some(HostConfigLogConfig {
                typ: Some("json-file".into()),
                config: Some(HashMap::from([
                    ("max-size".into(), "10m".into()),
                    ("max-file".into(), "3".into()),
                ])),
            }),
            ..Default::default()
        }),
        networking_config: Some(NetworkingConfig {
            endpoints_config: Some(HashMap::from([(
                NETWORK.into(),
                EndpointSettings {
                    aliases: Some(vec![spec.name]),
                    ..Default::default()
                },
            )])),
        }),
        ..Default::default()
    };
    let options = CreateContainerOptionsBuilder::new()
        .name(&spec.container)
        .build();
    docker.create_container(Some(options), body).await?;

    if spec.domain.is_some() {
        let connect = NetworkConnectRequest {
            container: spec.container.clone(),
            endpoint_config: None,
        };
        if let Err(error) = docker.connect_network(PROXY_NETWORK, connect).await {
            // Without this, the next start would run it without its domain.
            remove_container(docker, &spec.container).await?;
            return Err(error);
        }
    }
    Ok(())
}

async fn create_network(docker: &Docker) -> Result<(), Error> {
    let network = NetworkCreateRequest {
        name: NETWORK.into(),
        driver: Some("bridge".into()),
        ..Default::default()
    };
    allow(docker.create_network(network).await.map(drop), 409)
}

/// Marks a container as the panel's, and tells the proxy about its domain.
pub fn service_labels(
    container: &str,
    name: &str,
    domain: Option<&str>,
    port: i32,
) -> HashMap<String, String> {
    let mut labels = HashMap::from([(LABEL.to_owned(), name.to_owned())]);
    if let Some(domain) = domain {
        labels.extend(proxy_labels(container, domain, port));
    }
    labels
}

/// Tells Dokploy's proxy to send a domain to this container, with a Let's Encrypt certificate.
fn proxy_labels(id: &str, domain: &str, port: i32) -> HashMap<String, String> {
    let rule = format!("Host(`{domain}`)");
    [
        ("traefik.enable".into(), "true".into()),
        ("traefik.docker.network".into(), PROXY_NETWORK.into()),
        (
            format!("traefik.http.services.{id}.loadbalancer.server.port"),
            port.to_string(),
        ),
        (format!("traefik.http.routers.{id}.rule"), rule.clone()),
        (
            format!("traefik.http.routers.{id}.entrypoints"),
            "websecure".into(),
        ),
        (
            format!("traefik.http.routers.{id}.tls.certresolver"),
            "letsencrypt".into(),
        ),
        // Plain HTTP only leads to HTTPS.
        (format!("traefik.http.routers.{id}-http.rule"), rule),
        (
            format!("traefik.http.routers.{id}-http.entrypoints"),
            "web".into(),
        ),
        (
            format!("traefik.http.routers.{id}-http.middlewares"),
            format!("{id}-https"),
        ),
        (
            format!("traefik.http.middlewares.{id}-https.redirectscheme.scheme"),
            "https".into(),
        ),
        (
            format!("traefik.http.middlewares.{id}-https.redirectscheme.permanent"),
            "true".into(),
        ),
    ]
    .into()
}

/// Without a tag, Docker would download every tag there is.
fn with_tag(image: &str) -> String {
    let last = image.rsplit('/').next().unwrap_or(image);
    if last.contains([':', '@']) {
        image.into()
    } else {
        format!("{image}:latest")
    }
}

/// Downloads the newest version of an image, or settles for the one already here.
pub async fn pull(
    docker: &Docker,
    image: &str,
    login: Option<DockerCredentials>,
) -> Result<(), Error> {
    let options = CreateImageOptionsBuilder::new().from_image(image).build();
    let pulled = docker
        .create_image(Some(options), None, login)
        .try_for_each(|_| async { Ok(()) })
        .await;
    match pulled {
        Err(error)
            if docker
                .inspect_image(image, None::<InspectImageOptions>)
                .await
                .is_err() =>
        {
            Err(error)
        }
        _ => Ok(()),
    }
}

/// Builds an image from a tar file with code, and reports its progress line by line.
pub async fn build(
    docker: &Docker,
    image: &str,
    dockerfile: &str,
    logins: HashMap<String, DockerCredentials>,
    code: impl Stream<Item = io::Result<Vec<u8>>> + Send + 'static,
    mut report: impl FnMut(&str),
) -> Result<(), Error> {
    let options = BuildImageOptionsBuilder::new()
        .t(image)
        .dockerfile(dockerfile)
        .version(BuilderVersion::BuilderBuildKit)
        // BuildKit gives colons here a meaning of their own.
        .session(&image.replace(':', "-"))
        .build();
    let code = body_try_stream(code.map_ok(Into::into));
    let mut progress = docker
        .build_image(options, Some(logins), Some(code))
        .boxed();
    let mut started = HashSet::new();
    while let Some(info) = progress.next().await {
        let info = info?;
        if let Some(BuildInfoAux::BuildKit(status)) = info.aux {
            for step in status.vertexes {
                if step.started.is_some() && started.insert(step.digest) {
                    report(&format!("> {}\n", step.name));
                }
            }
            for log in status.logs {
                report(&plain(&String::from_utf8_lossy(&log.msg)));
            }
        }
        if let Some(message) = info.error_detail.and_then(|error| error.message) {
            return Err(Error::DockerStreamError { error: message });
        }
    }
    Ok(())
}

pub async fn has_image(docker: &Docker, image: &str) -> Result<bool, Error> {
    match docker
        .inspect_image(image, None::<InspectImageOptions>)
        .await
    {
        Ok(_) => Ok(true),
        Err(error) if is_status(&error, 404) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Deletes an image that the panel built. It only takes up space, so failing is fine.
pub async fn remove_image(docker: &Docker, image: &str) {
    let removed = docker
        .remove_image(image, None::<RemoveImageOptions>, None)
        .await;
    if let Err(error) = removed {
        tracing::warn!(%error, image, "couldn't remove an image");
    }
}

/// Deletes a container if it exists, but keeps its volumes.
async fn remove_container(docker: &Docker, container: &str) -> Result<(), Error> {
    let options = RemoveContainerOptionsBuilder::new().force(true).build();
    allow(docker.remove_container(container, Some(options)).await, 404)
}

/// Deletes the service's container and all of its data.
pub async fn remove(docker: &Docker, container: &str) -> Result<(), Error> {
    remove_container(docker, &compose_job(container)).await?;
    for other in others(docker, container).await? {
        remove_container(docker, &other).await?;
    }
    let found = inspect(docker, container).await?;
    // It also uses the volumes.
    remove_container(docker, &helper(container)).await?;
    stop_install(docker, container).await?;
    remove_container(docker, container).await?;
    remove_container(docker, &previous(container)).await?;
    let used = found.as_ref().map(volumes).unwrap_or_default();
    let names = used.into_iter().map(|(name, _)| name);
    // The service's own volume can outlive its container.
    for volume in names.chain([container.to_owned()]) {
        let options = RemoveVolumeOptionsBuilder::new().build();
        allow(docker.remove_volume(&volume, Some(options)).await, 404)?;
    }
    remove_group(docker, container).await
}

/// Deletes the volumes and networks that Docker Compose made for a service.
async fn remove_group(docker: &Docker, project: &str) -> Result<(), Error> {
    let options = ListVolumesOptionsBuilder::new()
        .filters(&group(project))
        .build();
    let found = docker.list_volumes(Some(options)).await?;
    for volume in found.volumes.unwrap_or_default() {
        let options = RemoveVolumeOptionsBuilder::new().build();
        let removed = docker.remove_volume(&volume.name, Some(options)).await;
        allow(removed, 404)?;
    }
    let options = ListNetworksOptionsBuilder::new()
        .filters(&group(project))
        .build();
    for network in docker.list_networks(Some(options)).await? {
        if let Some(id) = network.id {
            allow(docker.remove_network(&id).await, 404)?;
        }
    }
    Ok(())
}

/// The last lines a container wrote, or nothing if there's no container.
pub async fn logs(docker: &Docker, container: &str) -> Result<String, Error> {
    let options = LogsOptionsBuilder::new()
        .stdout(true)
        .stderr(true)
        .tail("200")
        .build();
    let mut logs = docker.logs(container, Some(options)).boxed();
    let mut bytes = Vec::new();
    while let Some(chunk) = logs.next().await {
        match chunk {
            Ok(chunk) => bytes.extend_from_slice(&chunk.into_bytes()),
            Err(error) if is_status(&error, 404) => break,
            Err(error) => return Err(error),
        }
    }
    Ok(plain(&String::from_utf8_lossy(&bytes)))
}

/// When a container last started, as Unix time in seconds, and whether it still runs.
pub async fn last_start(docker: &Docker, container: &str) -> Result<Option<(i64, bool)>, Error> {
    let options = None::<InspectContainerOptions>;
    let state = match docker.inspect_container(container, options).await {
        Ok(found) => found.state,
        Err(error) if is_status(&error, 404) => return Ok(None),
        Err(error) => return Err(error),
    };
    Ok(state.and_then(|state| {
        let started = OffsetDateTime::parse(state.started_at.as_deref()?, &Rfc3339).ok()?;
        Some((started.unix_timestamp(), state.running.unwrap_or(false)))
    }))
}

/// What a container writes, as it writes it, until it stops. Starts with the last lines, or with
/// everything since a time.
pub fn follow(
    docker: &Docker,
    container: &str,
    since: Option<i64>,
) -> impl Stream<Item = Result<Bytes, Error>> + Send + use<> {
    let options = LogsOptionsBuilder::new()
        .stdout(true)
        .stderr(true)
        .follow(true)
        .tail(if since.is_some() { "all" } else { "500" })
        .since(since.and_then(|since| since.try_into().ok()).unwrap_or(0))
        .build();
    docker
        .logs(container, Some(options))
        .map_ok(|chunk| chunk.into_bytes())
}

/// Leaves out what programs send to color their output on a terminal.
pub fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        match char {
            '\x1b' => {
                match chars.next() {
                    // Colors and such go on until a letter.
                    Some('[') => drop(chars.find(|char| ('@'..='~').contains(char))),
                    // The title of the window goes on until a bell.
                    Some(']') => drop(chars.find(|char| *char == '\x07')),
                    _ => {}
                }
            }
            '\r' => {}
            _ => plain.push(char),
        }
    }
    plain
}

/// Says what went wrong in a way an admin can act on.
pub fn explain(error: &Error) -> String {
    let message = match error {
        Error::DockerResponseServerError { message, .. } => message.clone(),
        Error::DockerStreamError { error } => error.clone(),
        other => other.to_string(),
    };
    if message.contains("port is already allocated") || message.contains("address already in use") {
        "The public port is already in use on this node. Pick another one.".into()
    } else {
        message
    }
}

#[cfg(test)]
mod tests {
    use super::{plain, with_tag};

    #[test]
    fn colors_are_left_out() {
        assert_eq!(plain("\x1b[39;49m\x1b[31mBye!\r\n\x1b[mok"), "Bye!\nok");
        assert_eq!(plain("a [b] c\x1b"), "a [b] c");
        assert_eq!(plain("\x1b]0;Terraria\x07ready"), "ready");
    }

    #[test]
    fn images_without_a_tag_get_latest() {
        assert_eq!(with_tag("nginx"), "nginx:latest");
        assert_eq!(with_tag("nginx:1"), "nginx:1");
        assert_eq!(with_tag("host:5000/app"), "host:5000/app:latest");
        assert_eq!(with_tag("app@sha256:ab"), "app@sha256:ab");
    }
}

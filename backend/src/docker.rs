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
    Docker, body_try_stream,
    errors::Error,
    models::{
        BuildInfoAux, ContainerCreateBody, ContainerInspectResponse, ContainerStateStatusEnum,
        EndpointSettings, ExecConfig, HostConfig, HostConfigLogConfig, Mount, MountType,
        MountVolumeOptions, NetworkConnectRequest, NetworkCreateRequest, NetworkingConfig,
        PortBinding, RestartPolicy, RestartPolicyNameEnum,
    },
    query_parameters::{
        BuildImageOptionsBuilder, BuilderVersion, ContainerArchiveInfoOptionsBuilder,
        CreateContainerOptionsBuilder, CreateImageOptionsBuilder,
        DownloadFromContainerOptionsBuilder, ExportImageOptions, ImportImageOptions,
        InspectContainerOptions, InspectImageOptions, InspectNetworkOptions,
        ListContainersOptionsBuilder, LogsOptionsBuilder, RemoveContainerOptionsBuilder,
        RemoveImageOptions, RemoveVolumeOptionsBuilder, RenameContainerOptionsBuilder,
        StartContainerOptions, StopContainerOptions, UploadToContainerOptionsBuilder,
    },
};
use futures_util::{Stream, StreamExt, TryStreamExt, stream};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{
    io::{AsyncRead, AsyncWrite, Join, join},
    sync::{
        Mutex,
        mpsc::{Sender, channel},
    },
    time::{sleep, timeout},
};

use tokio_util::io::StreamReader;

/// Services share this network, so they can reach each other by name.
const NETWORK: &str = "voltadactyl";
/// The network of Dokploy's proxy.
const PROXY_NETWORK: &str = "dokploy-network";
/// Marks the containers that belong to the panel.
const LABEL: &str = "voltadactyl.service";

/// Marks a container that replaced a stopped one and hasn't run yet.
const STOPPED_LABEL: &str = "voltadactyl.stopped";

/// Everything needed to create a service's container.
pub struct Spec {
    pub container: String,
    pub name: String,
    pub image: String,
    /// Whether the panel built the image, so that it can't be downloaded.
    pub is_built: bool,
    pub port: i32,
    /// The ports in the container that get the public port, such as 80/tcp.
    pub open: Vec<String>,
    pub public_port: Option<i32>,
    pub domain: Option<String>,
    pub env: Vec<String>,
    pub entrypoint: Option<Vec<String>>,
    pub command: Option<Vec<String>>,
    /// Game servers read commands from a terminal and take a while to save.
    pub is_game: bool,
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
    if inspect(docker, &container).await?.is_none() {
        let image = with_tag(&spec.image);
        if !spec.is_built {
            pull(docker, &image).await?;
        }
        let volumes = spec
            .data
            .map(|target| (container.clone(), target.to_owned()));
        let volumes = volumes.into_iter().map(|volume| (volume, false));
        create(docker, spec, image, volumes.collect(), false).await?;
    }
    docker
        .start_container(&container, None::<StartContainerOptions>)
        .await?;
    Ok(())
}

/// Stops a container, if it exists and runs.
pub async fn stop(docker: &Docker, container: &str) -> Result<(), Error> {
    let options = None::<StopContainerOptions>;
    let stopped = docker.stop_container(container, options).await;
    allow(allow(stopped.map(drop), 304), 404)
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
            pull(to, &image).await?;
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
const HELPER_IMAGE: &str = "voltadactyl-files:1";
const HELPER_DOCKERFILE: &str = include_str!("files.Dockerfile");

/// Stops by itself after ten minutes without anyone using it.
const HELPER_SCRIPT: &str = "idle=0; while [ $idle -lt 10 ]; do sleep 60; \
     if grep -qs sftp-server /proc/[0-9]*/comm; then idle=0; else idle=$((idle + 1)); fi; done";

/// Runs as the owner of the folder, who needs a name for the SFTP server to start.
const SFTP_SCRIPT: &str = "set -- \"$1\" $(stat -c '%u %g' \"$1\"); \
     getent passwd \"$2\" > /dev/null || echo \"files:x:$2:$3::/:/bin/sh\" >> /etc/passwd; \
     exec setpriv --reuid \"$2\" --regid \"$3\" --clear-groups /usr/lib/openssh/sftp-server -d \"$1\"";

/// The name of the container that gives access to a service's files.
fn helper(container: &str) -> String {
    format!("{container}-files")
}

/// A connection to an SFTP server.
pub type Sftp = Join<Pin<Box<dyn AsyncRead + Send>>, Pin<Box<dyn AsyncWrite + Send>>>;

/// Starts an SFTP server with a service's volumes. Returns the connection, and the folders where
/// the volumes are.
pub async fn open_files(docker: &Docker, container: &str) -> Result<(Sftp, Vec<String>), String> {
    let found = inspect(docker, container)
        .await
        .map_err(|error| explain(&error))?;
    let mut volumes = found
        .as_ref()
        .map(volumes)
        .ok_or("Start this service once to get files.")?;
    if volumes.is_empty() {
        return Err("This service doesn't keep any files.".into());
    }
    // The service's own volume is the one with the same name.
    volumes.sort_by_key(|(name, folder)| (name != container, folder.clone()));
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
        if runs && used == volumes.iter().cloned().collect() {
            return Ok(());
        }
        remove_container(docker, &name).await?;
    }

    let options = None::<InspectImageOptions>;
    if docker.inspect_image(HELPER_IMAGE, options).await.is_err() {
        let code = stream::iter([Ok(tar("Dockerfile", HELPER_DOCKERFILE.as_bytes()))]);
        build(docker, HELPER_IMAGE, "Dockerfile", code, |_| {}).await?;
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
    let capabilities = [
        "CHOWN",
        "DAC_OVERRIDE",
        "FOWNER",
        "FSETID",
        "SETGID",
        "SETUID",
    ];
    let body = ContainerCreateBody {
        image: Some(HELPER_IMAGE.into()),
        cmd: Some(vec!["sh".into(), "-c".into(), HELPER_SCRIPT.into()]),
        host_config: Some(HostConfig {
            auto_remove: Some(true),
            init: Some(true),
            mounts: Some(mounts.collect()),
            network_mode: Some("none".into()),
            cap_drop: Some(vec!["ALL".into()]),
            cap_add: Some(capabilities.map(String::from).into()),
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
            Err(last.unwrap_or("nothing").chars().take(300).collect())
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
async fn watch(docker: &Docker, container: &str) -> Result<(), Error> {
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
    let network = NetworkCreateRequest {
        name: NETWORK.into(),
        driver: Some("bridge".into()),
        ..Default::default()
    };
    allow(docker.create_network(network).await.map(drop), 409)?;

    let mut labels = HashMap::from([(LABEL.to_owned(), spec.name.clone())]);
    if stays_stopped {
        labels.insert(STOPPED_LABEL.into(), "true".into());
    }
    if let Some(domain) = &spec.domain {
        labels.extend(proxy_labels(&spec.container, domain, spec.port));
    }
    let memory = spec.limits.memory_mb.map(|mb| i64::from(mb) * 1024 * 1024);
    let body = ContainerCreateBody {
        image: Some(image),
        env: Some(spec.env),
        cmd: spec.command,
        entrypoint: spec.entrypoint,
        exposed_ports: Some(spec.open.clone()),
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
            port_bindings: spec.public_port.map(|public| {
                let binding = PortBinding {
                    host_ip: None,
                    host_port: Some(public.to_string()),
                };
                spec.open
                    .into_iter()
                    .map(|port| (port, Some(vec![binding.clone()])))
                    .collect()
            }),
            mounts: Some(
                volumes
                    .into_iter()
                    .map(|((name, target), is_empty)| Mount {
                        typ: Some(MountType::VOLUME),
                        source: Some(name),
                        target: Some(target),
                        volume_options: is_empty.then(|| MountVolumeOptions {
                            no_copy: Some(true),
                            ..Default::default()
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
async fn pull(docker: &Docker, image: &str) -> Result<(), Error> {
    let options = CreateImageOptionsBuilder::new().from_image(image).build();
    let pulled = docker
        .create_image(Some(options), None, None)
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
    let mut progress = docker.build_image(options, None, Some(code)).boxed();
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
    let found = inspect(docker, container).await?;
    // It also uses the volumes.
    remove_container(docker, &helper(container)).await?;
    remove_container(docker, container).await?;
    remove_container(docker, &previous(container)).await?;
    let used = found.as_ref().map(volumes).unwrap_or_default();
    let names = used.into_iter().map(|(name, _)| name);
    // The service's own volume can outlive its container.
    for volume in names.chain([container.to_owned()]) {
        let options = RemoveVolumeOptionsBuilder::new().build();
        allow(docker.remove_volume(&volume, Some(options)).await, 404)?;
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

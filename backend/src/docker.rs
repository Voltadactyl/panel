use std::collections::HashMap;

use bollard::{
    Docker,
    errors::Error,
    models::{
        ContainerCreateBody, ContainerInspectResponse, ContainerStateStatusEnum, EndpointSettings,
        HostConfig, HostConfigLogConfig, Mount, MountType, NetworkConnectRequest,
        NetworkCreateRequest, NetworkingConfig, PortBinding, RestartPolicy, RestartPolicyNameEnum,
    },
    query_parameters::{
        CreateContainerOptionsBuilder, CreateImageOptionsBuilder, InspectContainerOptions,
        InspectImageOptions, InspectNetworkOptions, ListContainersOptionsBuilder,
        LogsOptionsBuilder, RemoveContainerOptionsBuilder, RemoveVolumeOptionsBuilder,
        RenameContainerOptionsBuilder, StartContainerOptions, StopContainerOptions,
    },
};
use futures_util::{StreamExt, TryStreamExt};

/// Services share this network, so they can reach each other by name.
const NETWORK: &str = "voltadactyl";
/// The network of Dokploy's proxy.
const PROXY_NETWORK: &str = "dokploy-network";
/// Marks the containers that belong to the panel.
const LABEL: &str = "voltadactyl.service";

/// Everything needed to create a service's container.
pub struct Spec {
    pub container: String,
    pub name: String,
    pub image: String,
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
        pull(docker, &image).await?;
        let volumes = spec
            .data
            .map(|target| (container.clone(), target.to_owned()));
        create(docker, spec, image, volumes.into_iter().collect()).await?;
    }
    docker
        .start_container(&container, None::<StartContainerOptions>)
        .await?;
    Ok(())
}

/// Finds a container, bringing it back first if replacing it was cut short.
async fn inspect(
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

/// Swaps the service's container for one with new settings, on the same image and volumes.
/// If that fails, the old container is put back.
pub async fn replace(docker: &Docker, spec: Spec) -> Result<(), Error> {
    let container = spec.container.clone();
    let Some(old) = inspect(docker, &container).await? else {
        return Ok(());
    };
    let status = old.state.as_ref().and_then(|state| state.status);
    let was_stopped = status == Some(ContainerStateStatusEnum::EXITED);
    let image = old.image.clone().unwrap_or_else(|| with_tag(&spec.image));

    let previous = previous(&container);
    remove_container(docker, &previous).await?;
    if !was_stopped {
        allow(
            docker
                .stop_container(&container, None::<StopContainerOptions>)
                .await
                .map(drop),
            304,
        )?;
    }
    rename(docker, &container, &previous).await?;

    let start = async {
        create(docker, spec, image, volumes(&old)).await?;
        if !was_stopped {
            docker
                .start_container(&container, None::<StartContainerOptions>)
                .await?;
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

async fn create(
    docker: &Docker,
    spec: Spec,
    image: String,
    volumes: Vec<(String, String)>,
) -> Result<(), Error> {
    let network = NetworkCreateRequest {
        name: NETWORK.into(),
        driver: Some("bridge".into()),
        ..Default::default()
    };
    allow(docker.create_network(network).await.map(drop), 409)?;

    let mut labels = HashMap::from([(LABEL.to_owned(), spec.name.clone())]);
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
                    .map(|(name, target)| Mount {
                        typ: Some(MountType::VOLUME),
                        source: Some(name),
                        target: Some(target),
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

/// Deletes a container if it exists, but keeps its volumes.
async fn remove_container(docker: &Docker, container: &str) -> Result<(), Error> {
    let options = RemoveContainerOptionsBuilder::new().force(true).build();
    allow(docker.remove_container(container, Some(options)).await, 404)
}

/// Deletes the service's container and all of its data.
pub async fn remove(docker: &Docker, container: &str) -> Result<(), Error> {
    let found = inspect(docker, container).await?;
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

/// Leaves out what programs send to color their output on a terminal.
pub fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        match char {
            '\x1b' => {
                // A code in brackets goes on until a letter. Other codes are shorter.
                if let Some('[') = chars.next() {
                    chars.find(|char| ('@'..='~').contains(char));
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
    }

    #[test]
    fn images_without_a_tag_get_latest() {
        assert_eq!(with_tag("nginx"), "nginx:latest");
        assert_eq!(with_tag("nginx:1"), "nginx:1");
        assert_eq!(with_tag("host:5000/app"), "host:5000/app:latest");
        assert_eq!(with_tag("app@sha256:ab"), "app@sha256:ab");
    }
}

use std::collections::HashMap;

use bollard::{
    Docker,
    errors::Error,
    models::{
        ContainerCreateBody, EndpointSettings, HostConfig, HostConfigLogConfig, Mount, MountType,
        NetworkCreateRequest, NetworkingConfig, PortBinding, RestartPolicy, RestartPolicyNameEnum,
    },
    query_parameters::{
        CreateContainerOptionsBuilder, CreateImageOptionsBuilder, InspectContainerOptions,
        InspectImageOptions, ListContainersOptionsBuilder, LogsOptionsBuilder,
        RemoveContainerOptionsBuilder, RemoveVolumeOptionsBuilder, StartContainerOptions,
    },
};
use futures_util::{StreamExt, TryStreamExt};

/// Services share this network, so they can reach each other by name.
const NETWORK: &str = "voltadactyl";
/// Marks the containers and volumes that belong to the panel.
const LABEL: &str = "voltadactyl.service";

/// Everything needed to create a service's container.
pub struct Spec {
    pub container: String,
    pub name: String,
    pub image: String,
    pub port: i32,
    pub public_port: Option<i32>,
    pub env: Vec<String>,
    pub command: Option<Vec<String>>,
    pub data: Option<&'static str>,
}

pub async fn connect() -> Result<Docker, Error> {
    Docker::connect_with_local_defaults()?
        .negotiate_version()
        .await
}

/// Ignores this status code, for when what we want is already the case.
fn allow(result: Result<(), Error>, status: u16) -> Result<(), Error> {
    match result {
        Err(Error::DockerResponseServerError { status_code, .. }) if status_code == status => {
            Ok(())
        }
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

/// Starts the service, creating its container first if there isn't one.
pub async fn start(docker: &Docker, spec: Spec) -> Result<(), Error> {
    let container = spec.container.clone();
    match docker
        .inspect_container(&container, None::<InspectContainerOptions>)
        .await
    {
        Ok(_) => {}
        Err(Error::DockerResponseServerError {
            status_code: 404, ..
        }) => create(docker, spec).await?,
        Err(error) => return Err(error),
    }
    docker
        .start_container(&container, None::<StartContainerOptions>)
        .await?;
    Ok(())
}

async fn create(docker: &Docker, spec: Spec) -> Result<(), Error> {
    let network = NetworkCreateRequest {
        name: NETWORK.into(),
        driver: Some("bridge".into()),
        ..Default::default()
    };
    allow(docker.create_network(network).await.map(drop), 409)?;

    let image = with_tag(&spec.image);
    pull(docker, &image).await?;

    let port = format!("{}/tcp", spec.port);
    let labels = HashMap::from([(LABEL.to_owned(), spec.name.clone())]);
    let body = ContainerCreateBody {
        image: Some(image),
        env: Some(spec.env),
        cmd: spec.command,
        exposed_ports: Some(vec![port.clone()]),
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
                HashMap::from([(port, Some(vec![binding]))])
            }),
            mounts: spec.data.map(|target| {
                vec![Mount {
                    typ: Some(MountType::VOLUME),
                    source: Some(spec.container.clone()),
                    target: Some(target.into()),
                    ..Default::default()
                }]
            }),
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
    Ok(())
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

/// Deletes the service's container and all of its data.
pub async fn remove(docker: &Docker, container: &str) -> Result<(), Error> {
    let options = RemoveContainerOptionsBuilder::new()
        .force(true)
        .v(true)
        .build();
    allow(docker.remove_container(container, Some(options)).await, 404)?;
    let options = RemoveVolumeOptionsBuilder::new().build();
    allow(docker.remove_volume(container, Some(options)).await, 404)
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
            Err(Error::DockerResponseServerError {
                status_code: 404, ..
            }) => break,
            Err(error) => return Err(error),
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Says what went wrong in a way an admin can act on.
pub fn explain(error: &Error) -> String {
    let message = match error {
        Error::DockerResponseServerError { message, .. } => message.clone(),
        other => other.to_string(),
    };
    if message.contains("port is already allocated") || message.contains("address already in use") {
        "Its public port is already in use on this server. Remove it and pick another port.".into()
    } else {
        message
    }
}

#[cfg(test)]
mod tests {
    use super::with_tag;

    #[test]
    fn images_without_a_tag_get_latest() {
        assert_eq!(with_tag("nginx"), "nginx:latest");
        assert_eq!(with_tag("nginx:1"), "nginx:1");
        assert_eq!(with_tag("host:5000/app"), "host:5000/app:latest");
        assert_eq!(with_tag("app@sha256:ab"), "app@sha256:ab");
    }
}

//! Services that are made of several containers. Docker Compose itself runs them, in a container
//! on the node, after the panel has added its own parts to their file.

use std::{collections::HashSet, time::Duration};

use bollard::Docker;
use serde_json::{Map, Value, json};
use tokio::time::timeout;

use crate::{docker, error::ApiError, templates::Env};

/// The template of these services.
pub const TEMPLATE: &str = "compose";
/// Where the files are in the container that runs Docker Compose.
const FOLDER: &str = "/work";

/// What's in a file, before Docker Compose has read it.
pub struct Checked {
    /// The container that gets the domain and public port.
    pub main: String,
    /// Where that one listens.
    pub port: u16,
    pub image: String,
}

/// Checks a file as far as that's possible without Docker.
pub fn check(file: &str, main: &str, port: u16) -> Result<Checked, ApiError> {
    if file.len() > 200_000 {
        return Err(ApiError::Invalid("This Compose file is too large."));
    }
    let parsed: serde_yaml_ng::Value = serde_yaml_ng::from_str(file).map_err(|error| {
        ApiError::Refused(format!("The Compose file isn't valid YAML: {error}"))
    })?;
    let services = parsed.get("services").and_then(|value| value.as_mapping());
    let services: Vec<_> = services
        .into_iter()
        .flatten()
        .filter_map(|(name, service)| Some((name.as_str()?, service)))
        .collect();
    if services.is_empty() {
        return Err(ApiError::Invalid(
            "Paste a Compose file with at least one container under services.",
        ));
    }
    for (name, service) in &services {
        if service.get("image").is_none() && service.get("extends").is_none() {
            return Err(ApiError::Refused(format!(
                "{name} has no image. The panel only has this file, so it can't build one from code."
            )));
        }
    }
    let ports = |service: &serde_yaml_ng::Value| {
        ["ports", "expose"].iter().find_map(|key| {
            let first = service.get(key)?.as_sequence()?.first()?;
            if let Some(target) = first.get("target") {
                return u16::try_from(target.as_u64()?).ok();
            }
            let text = match first.as_str() {
                Some(text) => text.to_owned(),
                None => first.as_u64()?.to_string(),
            };
            // Such as 127.0.0.1:8080:80/tcp.
            let text = text.split('/').next()?;
            text.rsplit(':').next()?.parse().ok()
        })
    };
    let main = main.trim();
    let found = if main.is_empty() {
        // The one that others can reach is most likely the app itself.
        let has_port = services
            .iter()
            .find(|(_, service)| ports(service).is_some());
        has_port.or(services.first())
    } else {
        services.iter().find(|(name, _)| *name == main)
    };
    let (main, service) = found.ok_or_else(|| {
        let names: Vec<_> = services.iter().map(|(name, _)| *name).collect();
        ApiError::Refused(format!(
            "There's no container {main} in this file. It has {}.",
            names.join(", ")
        ))
    })?;
    let port = if port > 0 { Some(port) } else { ports(service) };
    let image = service.get("image").and_then(|image| image.as_str());
    Ok(Checked {
        main: (*main).into(),
        // Without a port, a domain wouldn't lead anywhere. Most apps use this one.
        port: port.unwrap_or(80),
        image: image
            .unwrap_or("Docker Compose")
            .chars()
            .take(255)
            .collect(),
    })
}

/// How to run a file.
pub struct Stack<'a> {
    /// The name of the main container, and of everything else that belongs to it.
    pub project: &'a str,
    pub file: &'a str,
    pub main: &'a str,
    pub port: i32,
    pub public_port: Option<i32>,
    pub env: &'a Env,
    pub labels: Vec<(String, String)>,
}

impl Stack<'_> {
    /// Adds what the panel needs to a file, in the form that Docker Compose itself wrote.
    fn adapt(&self, mut config: Value) -> Result<Value, String> {
        config.as_object_mut().ok_or("It's empty.")?.remove("name");
        let mut volumes = object(config["volumes"].take());
        let mut networks = object(config["networks"].take());
        let mut services = object(config["services"].take());
        for kind in ["configs", "secrets"] {
            for (name, one) in config[kind].as_object().into_iter().flatten() {
                if one["file"].as_str().is_some_and(is_ours) {
                    return Err(format!(
                        "{name} under {kind} needs a file that the panel doesn't have. Put its text \
                         in the Compose file with content instead."
                    ));
                }
            }
        }
        if !services.contains_key(self.main) {
            return Err(format!(
                "{} doesn't start with this file. If it has a profile, remove that.",
                self.main
            ));
        }
        for (name, service) in &mut services {
            let service = service
                .as_object_mut()
                .ok_or("It has an empty container.")?;
            if !service.contains_key("image") {
                return Err(format!(
                    "{name} has no image. The panel only has this file, so it can't build one."
                ));
            }
            service.remove("build");
            for mount in service
                .get_mut("volumes")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                self.adopt_folder(name, mount, &mut volumes)?;
            }
            let own_name = service.remove("container_name");
            // Others in the file can use that name to connect.
            if let (Some(Value::String(alias)), Some(Value::Object(joined))) =
                (own_name, service.get_mut("networks"))
            {
                for (key, network) in joined {
                    let is_external = networks.get(key).is_some_and(|one| one["external"] == true);
                    if is_external {
                        continue;
                    }
                    let mut settings = object(network.take());
                    let mut aliases = match settings.remove("aliases") {
                        Some(Value::Array(aliases)) => aliases,
                        _ => Vec::new(),
                    };
                    aliases.push(alias.clone().into());
                    settings.insert("aliases".into(), aliases.into());
                    *network = settings.into();
                }
            }
            // Keeps a chatty container from filling the disk.
            service.entry("logging").or_insert_with(|| {
                json!({ "driver": "json-file", "options": { "max-size": "10m", "max-file": "3" } })
            });
            if name == self.main {
                self.adapt_main(service)?;
            }
        }
        for (key, network) in &mut networks {
            if network["external"] == true {
                continue;
            }
            // Docker looks for a name in the networks of a container in alphabetical order. This
            // way it finds the other containers of the file before services with the same name.
            let mut settings = object(network.take());
            settings.insert("name".into(), format!("0-{}-{key}", self.project).into());
            *network = settings.into();
        }
        config["services"] = services.into();
        config["volumes"] = volumes.into();
        config["networks"] = networks.into();
        Ok(config)
    }

    fn adapt_main(&self, service: &mut Map<String, Value>) -> Result<(), String> {
        let copies = service.get("scale").or(service
            .get("deploy")
            .and_then(|deploy| deploy.get("replicas")));
        if copies
            .and_then(Value::as_u64)
            .is_some_and(|copies| copies != 1)
        {
            return Err(format!("{} has to run exactly once.", self.main));
        }
        // The rest of the panel finds it by this name.
        service.insert("container_name".into(), self.project.into());
        let mut labels = object(service.remove("labels").unwrap_or_default());
        for (name, value) in &self.labels {
            labels.insert(name.clone(), value.replace('$', "$$").into());
        }
        service.insert("labels".into(), labels.into());
        if let Some(public_port) = self.public_port {
            if service.contains_key("network_mode") {
                return Err(format!(
                    "{} has a network_mode, so it can't have a public port.",
                    self.main
                ));
            }
            let mut ports = match service.remove("ports") {
                Some(Value::Array(ports)) => ports,
                _ => Vec::new(),
            };
            let published = public_port.to_string();
            ports.retain(|port| port["published"] != published.as_str());
            ports.push(json!({
                "mode": "ingress", "target": self.port, "published": published, "protocol": "tcp",
            }));
            service.insert("ports".into(), ports.into());
        }
        Ok(())
    }

    /// Turns a folder next to the file into a volume, because there is no such folder.
    fn adopt_folder(
        &self,
        name: &str,
        mount: &mut Value,
        volumes: &mut Map<String, Value>,
    ) -> Result<(), String> {
        let source = mount["source"].as_str().unwrap_or_default();
        if mount["type"] != "bind" || !is_ours(source) {
            return Ok(());
        }
        let path = source.trim_start_matches(FOLDER).trim_matches('/');
        let file = path.rsplit('/').next().unwrap_or_default();
        if path.is_empty() || file.trim_start_matches('.').contains('.') {
            return Err(format!(
                "{name} needs ./{path}, but the panel only has the Compose file itself. Put the \
                 text of a file under configs with content instead."
            ));
        }
        let key: String = path
            .chars()
            .map(|char| {
                if char.is_ascii_alphanumeric() {
                    char
                } else {
                    '_'
                }
            })
            .collect();
        let key = format!("folder_{key}");
        volumes.insert(
            key.clone(),
            json!({ "name": format!("{}_{key}", self.project) }),
        );
        let mount = mount.as_object_mut().ok_or("It has an empty volume.")?;
        mount.insert("type".into(), "volume".into());
        mount.insert("source".into(), key.into());
        mount.remove("bind");
        Ok(())
    }

    /// Runs the file, or changes what already runs to match it.
    pub async fn run(
        &self,
        docker: &Docker,
        logins: &str,
        shared: docker::Shared<'_>,
        gets_newest: bool,
        report: impl Fn(&str),
    ) -> Result<(), String> {
        let env: String = self
            .env
            .iter()
            .map(|(name, value)| {
                let value = value
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('$', "\\$");
                format!("{name}=\"{value}\"\n")
            })
            .collect();
        let run = async |script: &str, file: (&str, &str)| {
            let files = [
                ("work/.env", env.as_str()),
                ("root/.docker/config.json", logins),
                file,
            ];
            let work = docker::compose(docker, self.project, script, &files);
            timeout(Duration::from_secs(60 * 60), work)
                .await
                .map_err(|_| "It took more than an hour, so it was stopped.".to_owned())?
        };
        // One line, because the panel only gets the last ones.
        let script = "docker compose -p \"$PROJECT\" -f /work/compose.yaml config --format json \
                      >/tmp/config 2>/tmp/errors; code=$?; cat /tmp/errors; echo; \
                      [ $code = 0 ] && tr -d '\\n' </tmp/config; exit $code";
        report("> Reading the Compose file\n");
        let text = run(script, ("work/compose.yaml", self.file)).await?;
        let config = text.lines().rfind(|line| line.starts_with('{'));
        let config = config.and_then(|line| serde_json::from_str(line).ok());
        let config = self.adapt(config.ok_or("Docker Compose gave no answer.")?)?;
        let config = config.to_string();
        let file = ("work/app.json", config.as_str());
        let start = "docker compose --progress plain -p \"$PROJECT\" -f /work/app.json";

        report("> Downloading images\n");
        // Without this, an image that's already there is good enough.
        let policy = if gets_newest { "always" } else { "missing" };
        let done = run(&format!("{start} pull --quiet --policy {policy}"), file).await?;
        report(&done);
        report("> Creating containers\n");
        let done = run(
            &format!("{start} create --remove-orphans --pull missing"),
            file,
        )
        .await?;
        report(&done);
        // Done here, because Docker Compose would also add the names that are used in the file.
        docker::share(docker, self.project, shared)
            .await
            .map_err(|error| docker::explain(&error))?;
        report("> Starting containers\n");
        let done = run(&format!("{start} up --detach --remove-orphans"), file).await?;
        report(&done);
        docker::watch(docker, self.project)
            .await
            .map_err(|error| docker::explain(&error))
    }
}

/// Whether a path is relative to the file, so that there's nothing there.
fn is_ours(path: &str) -> bool {
    path == FOLDER || path.starts_with("/work/")
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(object) => object,
        _ => Map::new(),
    }
}

/// The names of the containers in a file.
pub fn names(file: &str) -> Vec<String> {
    let parsed: Option<serde_yaml_ng::Value> = serde_yaml_ng::from_str(file).ok();
    let services = parsed
        .as_ref()
        .and_then(|file| file.get("services")?.as_mapping());
    let names: HashSet<_> = services
        .into_iter()
        .flatten()
        .filter_map(|(name, _)| Some(name.as_str()?.to_owned()))
        .collect();
    let mut names: Vec<_> = names.into_iter().collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Stack, check};
    use crate::templates::Env;

    #[test]
    fn files_are_checked() {
        let file = "services:\n  db: {image: postgres}\n  web:\n    image: nginx\n    ports: ['127.0.0.1:8080:81/tcp']\n";
        let found = check(file, "", 0).unwrap();
        assert_eq!((found.main.as_str(), found.port), ("web", 81));
        let found = check(file, "db", 5432).unwrap();
        assert_eq!((found.image.as_str(), found.port), ("postgres", 5432));
        for bad in [
            "",
            "a: [",
            "services: {}",
            "services:\n  a: {build: .}\n",
            "- a",
        ] {
            assert!(check(bad, "", 0).is_err(), "{bad}");
        }
        assert!(check(file, "api", 0).is_err());
    }

    fn adapted(config: serde_json::Value) -> Result<serde_json::Value, String> {
        let env = Env::default();
        Stack {
            project: "p",
            file: "",
            main: "web",
            port: 80,
            public_port: Some(8000),
            env: &env,
            labels: vec![("a".into(), "$1".into())],
        }
        .adapt(config)
    }

    #[test]
    fn the_panel_adds_its_own_parts() {
        let config = adapted(json!({
            "name": "x",
            "services": {
                "web": {
                    "image": "nginx", "container_name": "site",
                    "networks": { "default": null },
                    "ports": [{ "target": 81, "published": "8000" }],
                    "volumes": [
                        { "type": "bind", "source": "/work/data/a", "target": "/a", "bind": {} },
                        { "type": "bind", "source": "/srv/b", "target": "/b" },
                    ],
                },
                "db": { "image": "postgres", "container_name": "store", "networks": { "default": null } },
            },
            "networks": { "default": { "name": "p_default" }, "out": { "name": "out", "external": true } },
        }))
        .unwrap();
        let web = &config["services"]["web"];
        assert_eq!(web["container_name"], "p");
        assert_eq!(web["labels"]["a"], "$$1");
        assert_eq!(web["ports"].as_array().unwrap().len(), 1);
        assert_eq!(web["ports"][0]["target"], 80);
        assert_eq!(web["volumes"][0]["type"], "volume");
        assert_eq!(web["volumes"][0]["source"], "folder_data_a");
        assert_eq!(web["volumes"][1]["source"], "/srv/b");
        assert_eq!(
            config["volumes"]["folder_data_a"]["name"],
            "p_folder_data_a"
        );
        let db = &config["services"]["db"];
        assert!(db["container_name"].is_null());
        assert_eq!(db["networks"]["default"]["aliases"][0], "store");
        assert_eq!(config["networks"]["default"]["name"], "0-p-default");
        assert_eq!(config["networks"]["out"]["name"], "out");
    }

    #[test]
    fn missing_files_are_explained() {
        for path in ["/work/nginx.conf", "/work", "/work/a/.env.local"] {
            let error = adapted(json!({ "services": { "web": { "image": "x", "volumes": [
                { "type": "bind", "source": path, "target": "/a" }
            ] } } }));
            assert!(error.unwrap_err().contains("only has the Compose file"));
        }
        assert!(adapted(json!({ "services": { "db": { "image": "x" } } })).is_err());
    }
}

//! Game servers from Pterodactyl and Pelican, which describe them in files called eggs.

mod config;
pub mod defaults;

use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    AppState, activity::Log, auth::CurrentUser, docker, error::ApiError, files::Files,
    services::Place, templates::Env,
};

/// The template of services that come from an egg.
pub const TEMPLATE: &str = "egg";
/// What the ids of eggs start with in the list of templates.
const PREFIX: &str = "egg-";
/// The setting that chooses between an egg's images. Variables can't have small letters like this.
const IMAGE: &str = "docker_image";
/// Where the images of eggs keep everything.
pub const HOME: &str = "/home/container";
/// The user that games run as. Its id also owns the files.
pub const USER: &str = "1000:1000";

const MOST_BYTES: usize = 1024 * 1024;
const EULA: &str = "https://www.minecraft.net/eula";
const GONE: ApiError = ApiError::NotFound("This egg doesn't exist anymore.");
const NOT_AN_EGG: ApiError =
    ApiError::Invalid("This isn't an egg. Use the JSON file that Pterodactyl or Pelican exports.");

#[derive(Clone, Serialize, Deserialize)]
pub struct Egg {
    pub name: String,
    author: String,
    description: String,
    /// The images to choose from, after their labels.
    images: Vec<(String, String)>,
    startup: String,
    /// The command that stops it, or a signal such as `^C`.
    pub stop: Option<String>,
    files: Vec<ConfigFile>,
    pub install: Option<Install>,
    variables: Vec<Variable>,
    pub needs_eula: bool,
    /// What the game prints once players can join. Only Wings uses this.
    #[serde(default)]
    done: Vec<String>,
    /// Files that only the panel's own work may change. Only Wings uses this.
    #[serde(default)]
    denylist: Vec<String>,
}

/// A file that has to be changed before each start, for example because it has the port.
#[derive(Clone, Serialize, Deserialize)]
struct ConfigFile {
    path: String,
    parser: String,
    changes: Vec<(String, Value)>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Install {
    pub image: String,
    pub entrypoint: String,
    pub script: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Variable {
    name: String,
    label: String,
    description: String,
    default: String,
    /// In the style of Laravel, such as `max:20`.
    rules: Vec<String>,
}

/// Reads a text, also if it's written as a number or a boolean.
fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(yes) => u8::from(*yes).to_string(),
        _ => String::new(),
    }
}

/// Reads one text or a list of them.
fn texts(value: &Value) -> Vec<String> {
    let all: Vec<String> = match value {
        Value::Array(all) => all.iter().map(text).collect(),
        one => vec![text(one)],
    };
    all.into_iter().filter(|text| !text.is_empty()).collect()
}

/// Reads a part of an egg that can be written as JSON inside a text.
fn nested(value: &Value) -> Value {
    match value {
        Value::String(text) => serde_json::from_str(text).unwrap_or_default(),
        other => other.clone(),
    }
}

impl Variable {
    fn read(value: &Value) -> Option<Self> {
        let name = text(&value["env_variable"]);
        let is_name = name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if name.is_empty() || !is_name || name == IMAGE {
            return None;
        }
        let rules = match &value["rules"] {
            Value::Array(rules) => rules.iter().map(text).collect(),
            other => text(other).split('|').map(Into::into).collect(),
        };
        let label = text(&value["name"]);
        Some(Self {
            label: if label.is_empty() {
                name.clone()
            } else {
                label
            },
            name,
            description: text(&value["description"]).trim().into(),
            default: text(&value["default_value"]),
            rules,
        })
    }

    fn has(&self, rule: &str) -> bool {
        self.rules.iter().any(|one| one == rule)
    }

    fn rule(&self, name: &str) -> Option<&str> {
        let rules = self.rules.iter();
        rules
            .filter_map(|rule| rule.split_once(':'))
            .find_map(|(rule, value)| (rule == name).then_some(value))
    }

    fn is_number(&self) -> bool {
        self.has("integer") || self.has("numeric") || self.has("int")
    }

    /// What there is to choose from, if that's limited.
    fn choices(&self) -> Option<Vec<(String, String)>> {
        let choice = |value: &str, label: &str| (value.to_owned(), label.to_owned());
        let mut choices: Vec<_> = if let Some(values) = self.rule("in") {
            values
                .split(',')
                .map(|value| choice(value, value))
                .collect()
        } else if self.has("boolean") || self.has("bool") {
            match self.default.as_str() {
                "true" | "false" => vec![choice("true", "Yes"), choice("false", "No")],
                _ => vec![choice("1", "Yes"), choice("0", "No")],
            }
        } else {
            return None;
        };
        if !choices.iter().any(|(value, _)| *value == self.default)
            && (self.default.is_empty() || !self.has("required"))
        {
            choices.insert(0, choice("", "None"));
        }
        Some(choices)
    }

    /// Whether a value follows the rules that the panel knows. The game still checks the others.
    fn accepts(&self, value: &str) -> bool {
        if value.len() > 4000 || value.contains(|c: char| c.is_control()) {
            return false;
        }
        if value.is_empty() {
            return !self.has("required");
        }
        let number = value.parse::<f64>().ok();
        let is_whole = value.parse::<i64>().is_ok();
        if (self.has("integer") || self.has("int")) && !is_whole
            || self.has("numeric") && number.is_none()
        {
            return false;
        }
        #[expect(clippy::cast_precision_loss, reason = "lengths are small")]
        let size = match number {
            Some(number) if self.is_number() => number,
            _ => value.chars().count() as f64,
        };
        let limit = |rule: &str| self.rule(rule).and_then(|limit| limit.parse::<f64>().ok());
        let (least, most) = match self.rule("between").and_then(|both| both.split_once(',')) {
            Some((least, most)) => (least.parse().ok(), most.parse().ok()),
            None => (limit("min"), limit("max")),
        };
        if least.is_some_and(|least| size < least) || most.is_some_and(|most| size > most) {
            return false;
        }
        self.choices()
            .is_none_or(|choices| choices.iter().any(|(choice, _)| choice == value))
    }
}

impl Egg {
    fn read(file: &str) -> Result<Self, ApiError> {
        // Newer versions of Pelican export YAML.
        let egg: Value = serde_json::from_str(file)
            .or_else(|_| serde_yaml_ng::from_str(file))
            .map_err(|_| NOT_AN_EGG)?;
        let startup = match &egg["startup_commands"] {
            Value::Object(commands) => commands.values().next().map(text),
            _ => None,
        };
        let startup = startup.unwrap_or_else(|| text(&egg["startup"]));
        let name = text(&egg["name"]).trim().to_owned();
        if startup.is_empty() || name.is_empty() {
            return Err(NOT_AN_EGG);
        }
        if name.chars().count() > 100 || name.contains(char::is_control) || file.contains('\0') {
            return Err(NOT_AN_EGG);
        }
        let mut images: Vec<(String, String)> = match (&egg["docker_images"], &egg["images"]) {
            (Value::Object(images), _) => images
                .iter()
                .map(|(label, image)| (label.clone(), text(image)))
                .collect(),
            (_, Value::Array(images)) => images
                .iter()
                .map(|image| (text(image), text(image)))
                .collect(),
            _ => vec![(text(&egg["image"]), text(&egg["image"]))],
        };
        // Some have a ~ in front, which only means that it isn't downloaded again.
        for (_, image) in &mut images {
            *image = image.trim().trim_start_matches('~').into();
        }
        images.retain(|(_, image)| crate::services::is_image(image));
        if images.is_empty() {
            return Err(ApiError::Invalid("This egg has no Docker image."));
        }

        let config = &egg["config"];
        let files = nested(&config["files"]);
        let files = files.as_object().into_iter().flatten();
        let script = &egg["scripts"]["installation"];
        let install = Install {
            image: text(&script["container"]).trim().into(),
            entrypoint: text(&script["entrypoint"]).trim().into(),
            script: text(&script["script"]).replace("\r\n", "\n"),
        };
        let has_script = !install.script.trim().is_empty()
            && !install.entrypoint.is_empty()
            && crate::services::is_image(&install.image);
        let features = egg["features"].as_array();
        Ok(Self {
            name,
            author: text(&egg["author"]),
            description: text(&egg["description"]).trim().into(),
            images,
            startup,
            stop: Some(text(&config["stop"]).trim().to_owned()).filter(|stop| !stop.is_empty()),
            files: files.filter_map(ConfigFile::read).collect(),
            install: has_script.then_some(install),
            variables: egg["variables"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Variable::read)
                .collect(),
            needs_eula: features.is_some_and(|features| features.iter().any(|one| one == "eula")),
            done: texts(&nested(&config["startup"])["done"]),
            denylist: texts(&egg["file_denylist"]),
        })
    }

    /// What can be chosen, in the same shape as for the panel's own games.
    pub fn settings(&self) -> Vec<Setting> {
        let image = (self.images.len() > 1).then(|| Setting {
            name: IMAGE.into(),
            label: "Docker image".into(),
            kind: Kind::Choice(
                self.images
                    .iter()
                    .map(|(label, image)| (image.clone(), label.clone()))
                    .collect(),
            ),
            default: self.images[0].1.clone(),
            hint: None,
            optional: false,
        });
        let variables = self.variables.iter().map(|variable| Setting {
            name: variable.name.clone(),
            label: variable.label.clone(),
            kind: variable.choices().map_or(Kind::Line, Kind::Choice),
            default: variable.default.clone(),
            hint: Some(variable.description.clone()).filter(|hint| !hint.is_empty()),
            optional: !variable.has("required"),
        });
        image.into_iter().chain(variables).collect()
    }

    /// The image and variables to use, with the defaults for what isn't given.
    pub fn choose(&self, chosen: &Env) -> Result<(String, Env), ApiError> {
        let image = match chosen.get(IMAGE).filter(|image| !image.is_empty()) {
            Some(chosen) => self.images.iter().find(|(_, image)| image == chosen),
            None => self.images.first(),
        };
        let (_, image) = image.ok_or(ApiError::Invalid("Choose one of the egg's images."))?;
        let env = self.variables.iter().map(|variable| {
            let value = match chosen.get(&variable.name).map(|value| value.trim()) {
                Some("") if variable.has("required") => &variable.default,
                Some(value) => value,
                None => &variable.default,
            };
            if variable.accepts(value) {
                return Ok((variable.name.clone(), value.to_owned()));
            }
            Err(ApiError::Refused(if value.is_empty() {
                format!("Fill in \"{}\".", variable.label)
            } else {
                format!("This value doesn't work for \"{}\".", variable.label)
            }))
        });
        Ok((image.clone(), env.collect::<Result<_, _>>()?))
    }

    /// What was chosen for a service.
    pub fn chosen(&self, image: &str, env: &Env) -> Env {
        let names = self.variables.iter().map(|variable| &variable.name);
        let mut chosen: Env = names
            .filter_map(|name| Some((name.clone(), env.get(name)?.clone())))
            .collect();
        chosen.insert(IMAGE.into(), image.into());
        chosen
    }

    /// The whole environment, with what Pterodactyl adds to it.
    pub fn env(&self, chosen: &Env, port: i32, memory_mb: Option<i32>, id: &str) -> Env {
        let mut env = chosen.clone();
        let added = [
            ("TZ", "UTC".into()),
            ("SERVER_IP", "0.0.0.0".into()),
            ("SERVER_PORT", port.to_string()),
            ("SERVER_MEMORY", memory_mb.unwrap_or(0).to_string()),
            ("P_SERVER_LOCATION", "voltadactyl".into()),
            ("P_SERVER_UUID", id.into()),
            ("P_SERVER_ALLOCATION_LIMIT", "0".into()),
        ];
        env.extend(added.map(|(name, value)| (name.into(), value)));
        let startup = config::fill(&self.startup, &env);
        env.insert("STARTUP".into(), startup);
        env
    }

    pub fn eula(&self) -> Option<&'static str> {
        self.needs_eula.then_some(EULA)
    }

    fn properties(&self) -> Option<&ConfigFile> {
        let mut files = self.files.iter();
        files.find(|file| file.path == "server.properties" && file.parser == "properties")
    }

    /// Whether it's a Minecraft server with a `server.properties` file.
    pub fn has_properties(&self) -> bool {
        self.properties().is_some()
    }

    /// Whether this value in `server.properties` is set again on each start.
    pub fn sets_property(&self, name: &str) -> bool {
        self.properties()
            .is_some_and(|file| file.changes.iter().any(|(changed, _)| changed == name))
    }

    pub fn is_java(&self) -> bool {
        self.startup.contains("java")
    }

    /// How Wings should start and stop a game, and what to change in its files before that.
    pub fn for_wings(&self, env: &Env) -> Value {
        let stop = match self.stop.as_deref() {
            None => json!({ "type": "stop", "value": "" }),
            Some(stop) => match stop.strip_prefix('^') {
                Some(signal) => json!({ "type": "signal", "value": signal.to_uppercase() }),
                None => json!({ "type": "command", "value": stop }),
            },
        };
        let files = self.files.iter().map(|file| file.for_wings(env));
        json!({
            "startup": { "done": self.done, "user_interaction": [], "strip_ansi": false },
            "stop": stop,
            "configs": files.collect::<Vec<_>>(),
        })
    }

    pub fn denylist(&self) -> &[String] {
        &self.denylist
    }

    /// Prepares a service's files for its next start.
    pub async fn configure(&self, place: &Place, env: &Env) -> Result<(), ApiError> {
        if self.files.is_empty() && !self.needs_eula {
            return Ok(());
        }
        let files = Files::at(place).await?;
        for file in &self.files {
            // The game may still work without this, and otherwise its output says more.
            if let Err(reason) = file.apply(&files, env).await {
                tracing::warn!(reason, path = file.path, "couldn't change a file of an egg");
            }
        }
        if self.needs_eula {
            config::write(&files, "eula.txt", "eula=true\n").await?;
        }
        Ok(())
    }
}

/// A setting of an egg, in the same shape as those of the panel's own games.
#[derive(Serialize)]
pub struct Setting {
    name: String,
    label: String,
    kind: Kind,
    default: String,
    hint: Option<String>,
    optional: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    /// Any text, or a number that only the egg's rules limit.
    Line,
    Choice(Vec<(String, String)>),
}

/// An egg in the list of templates.
#[derive(Serialize)]
pub struct Template {
    id: String,
    name: String,
    description: String,
    kind: &'static str,
    image: String,
    port: u16,
    memory_mb: i32,
    eula: Option<&'static str>,
    settings: Vec<Setting>,
    group: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Saved {
    id: i64,
    group_name: Option<String>,
    egg: sqlx::types::Json<Egg>,
}

async fn load(state: &AppState) -> Result<Vec<Saved>, ApiError> {
    Ok(
        sqlx::query_as("SELECT id, group_name, egg FROM eggs ORDER BY lower(name)")
            .fetch_all(&state.db)
            .await?,
    )
}

pub async fn templates(state: &AppState) -> Result<Vec<Template>, ApiError> {
    let eggs = load(state).await?.into_iter();
    Ok(eggs
        .map(
            |Saved {
                 id,
                 group_name,
                 egg,
             }| Template {
                group: group_name,
                id: format!("{PREFIX}{id}"),
                settings: egg.settings(),
                image: egg.images[0].1.clone(),
                // It listens on its public port.
                port: 0,
                kind: "game",
                memory_mb: 4096,
                eula: egg.eula(),
                name: egg.0.name,
                description: egg.0.description,
            },
        )
        .collect())
}

/// Finds the egg of a template with its id, if it's from one.
pub async fn find(state: &AppState, template: &str) -> Result<Option<(i64, Egg)>, ApiError> {
    let Some(id) = template.strip_prefix(PREFIX) else {
        return Ok(None);
    };
    let egg: Option<Saved> = sqlx::query_as("SELECT id, group_name, egg FROM eggs WHERE id = $1")
        .bind(id.parse::<i64>().unwrap_or(-1))
        .fetch_optional(&state.db)
        .await?;
    egg.map(|egg| Some((egg.id, egg.egg.0)))
        .ok_or(ApiError::Invalid("This template doesn't exist."))
}

#[derive(Serialize)]
pub struct Listed {
    id: i64,
    name: String,
    author: String,
    description: String,
    /// Nothing means that it's in none.
    group: Option<String>,
    /// How many servers were made from it.
    servers: i64,
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Listed>>, ApiError> {
    let servers: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT egg_id, count(*) FROM services WHERE egg_id IS NOT NULL GROUP BY egg_id",
    )
    .fetch_all(&state.db)
    .await?;
    let eggs = load(&state).await?.into_iter();
    let eggs = eggs.map(
        |Saved {
             id,
             group_name,
             egg,
         }| Listed {
            group: group_name,
            id,
            servers: servers
                .iter()
                .find_map(|&(egg, count)| (egg == id).then_some(count))
                .unwrap_or(0),
            name: egg.0.name,
            author: egg.0.author,
            description: egg.0.description,
        },
    );
    Ok(Json(eggs.collect()))
}

#[derive(sqlx::FromRow)]
struct Kept {
    group_name: Option<String>,
    egg: sqlx::types::Json<Egg>,
    url: Option<String>,
    imported_by: Option<String>,
    imported_at: Option<i64>,
    has_file: bool,
}

#[derive(Serialize, sqlx::FromRow)]
struct Server {
    id: i64,
    name: String,
}

#[derive(Serialize)]
pub struct Details {
    id: i64,
    name: String,
    author: String,
    description: String,
    /// The images to choose from, after their labels.
    images: Vec<(String, String)>,
    startup: String,
    stop: Option<String>,
    /// What the game prints once players can join.
    done: Vec<String>,
    /// The files that change before each start.
    files: Vec<String>,
    /// The ones of those that the panel can't change.
    unsupported: Vec<String>,
    install: Option<Install>,
    variables: Vec<Variable>,
    servers: Vec<Server>,
    group: Option<String>,
    url: Option<String>,
    imported_by: Option<String>,
    imported_at: Option<i64>,
    /// Whether the egg can be downloaded again.
    has_file: bool,
}

pub async fn show(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Details>, ApiError> {
    let kept: Option<Kept> = sqlx::query_as(
        "SELECT egg, group_name, url, imported_by, file IS NOT NULL AS has_file,
                extract(epoch FROM imported_at)::bigint AS imported_at
         FROM eggs WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let kept = kept.ok_or(GONE)?;
    let servers = sqlx::query_as("SELECT id, name FROM services WHERE egg_id = $1 ORDER BY name")
        .bind(id)
        .fetch_all(&state.db)
        .await?;
    let egg = kept.egg.0;
    let unsupported = egg.files.iter().filter(|file| !file.is_supported());
    Ok(Json(Details {
        id,
        servers,
        unsupported: unsupported.map(|file| file.path.clone()).collect(),
        files: egg.files.iter().map(|file| file.path.clone()).collect(),
        name: egg.name,
        author: egg.author,
        description: egg.description,
        images: egg.images,
        startup: egg.startup,
        stop: egg.stop,
        done: egg.done,
        install: egg.install,
        variables: egg.variables,
        group: kept.group_name,
        url: kept.url,
        imported_by: kept.imported_by,
        imported_at: kept.imported_at,
        has_file: kept.has_file,
    }))
}

/// Gives the egg back as it was imported.
pub async fn export(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<impl IntoResponse, ApiError> {
    let egg: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT name, file FROM eggs WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (name, file) = egg.ok_or(GONE)?;
    let file = file.ok_or(ApiError::Conflict(
        "This egg was imported before the panel kept its file. Update it first.",
    ))?;
    let is_json = serde_json::from_str::<serde::de::IgnoredAny>(&file).is_ok();
    let kind = if is_json { "json" } else { "yaml" };
    let headers = [
        // Never shown as a page, because it could be anything.
        (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"egg-{}.{kind}\"", slug(&name)),
        ),
    ];
    Ok((headers, file))
}

/// Makes a name fit in the name of a file.
fn slug(name: &str) -> String {
    let parts = name.split(|c: char| !c.is_ascii_alphanumeric());
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    match parts.join("-").to_lowercase() {
        name if name.is_empty() => "game".into(),
        name => name,
    }
}

#[derive(Deserialize)]
pub struct NewEgg {
    /// Where to download the egg.
    #[serde(default)]
    url: String,
    /// The egg itself, instead of an address.
    #[serde(default)]
    egg: String,
    /// Only for new ones.
    #[serde(default)]
    group: String,
}

#[derive(Serialize)]
pub struct Created {
    id: i64,
    name: String,
}

/// Checks the name of a group. Without one, the egg is in none.
fn read_group(name: &str) -> Result<Option<String>, ApiError> {
    let name = name.trim();
    if name.chars().count() > 50 || name.contains(char::is_control) {
        return Err(ApiError::Invalid("Use up to 50 characters for the group."));
    }
    Ok(Some(name.to_owned()).filter(|name| !name.is_empty()))
}

impl NewEgg {
    /// Gives the egg with its file, and where that's from.
    async fn read(self, state: &AppState) -> Result<(Egg, String, Option<String>), ApiError> {
        let (file, url) = match (self.egg.trim(), self.url.trim()) {
            ("", "") => return Err(ApiError::Invalid("Choose a file or enter a link.")),
            ("", url) => (download(state, url).await?, Some(url.to_owned())),
            (egg, _) => (egg.to_owned(), None),
        };
        if file.len() > MOST_BYTES {
            return Err(ApiError::Invalid("Use an egg of up to 1 MB."));
        }
        Ok((Egg::read(&file)?, file, url))
    }
}

pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    log: Log,
    Json(new): Json<NewEgg>,
) -> Result<(StatusCode, Json<Created>), ApiError> {
    let group = read_group(&new.group)?;
    let (egg, file, url) = new.read(&state).await?;
    let name = egg.name.clone();
    let id = sqlx::query_scalar(
        "INSERT INTO eggs (name, egg, file, url, imported_by, group_name, imported_at)
         VALUES ($1, $2, $3, $4, $5, $6, now()) RETURNING id",
    )
    .bind(&name)
    .bind(sqlx::types::Json(egg))
    .bind(file)
    .bind(url)
    .bind(user.username)
    .bind(group)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        ApiError::unique(
            error,
            "There already is an egg with this name. Open that one to update it.",
        )
    })?;
    log.write("Imported egg", &name).await;
    Ok((StatusCode::CREATED, Json(Created { id, name })))
}

/// Replaces an egg with a newer one. Servers keep the copy they were made with.
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<NewEgg>,
) -> Result<StatusCode, ApiError> {
    let (egg, file, url) = new.read(&state).await?;
    let name = egg.name.clone();
    let updated = sqlx::query(
        "UPDATE eggs SET name = $2, egg = $3, file = $4, url = $5, imported_by = $6,
                         imported_at = now(), default_egg = NULL
         WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(sqlx::types::Json(egg))
    .bind(file)
    .bind(url)
    .bind(user.username)
    .execute(&state.db)
    .await
    .map_err(|error| ApiError::unique(error, "Another egg already has this name."))?;
    if updated.rows_affected() == 0 {
        return Err(GONE);
    }
    log.write("Updated egg", &name).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Group {
    group: String,
}

pub async fn set_group(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<Group>,
) -> Result<StatusCode, ApiError> {
    let name: Option<String> =
        sqlx::query_scalar("UPDATE eggs SET group_name = $2 WHERE id = $1 RETURNING name")
            .bind(id)
            .bind(read_group(&new.group)?)
            .fetch_optional(&state.db)
            .await?;
    log.write("Changed the group of egg", &name.ok_or(GONE)?)
        .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let name: Option<String> = sqlx::query_scalar("DELETE FROM eggs WHERE id = $1 RETURNING name")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let name = name.ok_or(ApiError::NotFound("This egg was already removed."))?;
    log.write("Removed egg", &name).await;
    Ok(StatusCode::NO_CONTENT)
}

/// GitHub shows files on a page of their own, but the page's address also says where the file is.
fn direct(url: &str) -> String {
    match url
        .strip_prefix("https://github.com/")
        .and_then(|path| path.split_once("/blob/"))
    {
        Some((repo, file)) => format!("https://raw.githubusercontent.com/{repo}/{file}"),
        None => url.into(),
    }
}

async fn download(state: &AppState, url: &str) -> Result<String, ApiError> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(ApiError::Invalid("Enter a link that starts with https://."));
    }
    let failed = |error: reqwest::Error| {
        tracing::warn!(%error, "couldn't download an egg");
        ApiError::Conflict("The panel couldn't download this link. Check it, or upload the file.")
    };
    let sent = state.http.get(direct(url)).send().await;
    let mut response = sent
        .and_then(reqwest::Response::error_for_status)
        .map_err(failed)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MOST_BYTES {
            return Err(ApiError::Invalid("Use an egg of up to 1 MB."));
        }
    }
    String::from_utf8(bytes).map_err(|_| NOT_AN_EGG)
}

/// Turns what an egg says about stopping into something for Docker.
pub fn stop(egg: &Egg) -> Option<docker::Stop> {
    let stop = egg.stop.as_deref()?;
    Some(match stop.trim_start_matches('^') {
        _ if !stop.starts_with('^') => docker::Stop::Command(stop.into()),
        "C" | "c" => docker::Stop::Signal("SIGINT".into()),
        signal => docker::Stop::Signal(signal.to_uppercase()),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Egg, direct, slug};
    use crate::templates::Env;

    fn egg() -> Egg {
        let egg = json!({
            "name": "Game",
            "author": "someone@example.com",
            "features": ["eula"],
            "docker_images": { "New": "example.com/game:2", "Old": "~example.com/game:1" },
            "startup": "./game -port {{SERVER_PORT}} -ip {{server.build.default.ip}}",
            "config": { "files": "{\r\n\"a.cfg\": {\"parser\": \"xml\", \"find\": {}}}", "stop": "^C" },
            "scripts": { "installation": {
                "script": "#!/bin/bash\r\necho hi\r\n", "container": "debian", "entrypoint": "bash"
            } },
            "variables": [
                { "name": "Players", "env_variable": "MAX", "default_value": 10, "rules": "required|integer|between:1,20" },
                { "name": "Mode", "env_variable": "MODE", "default_value": "a", "rules": ["required", "in:a,b"] },
                { "name": "Cheats", "env_variable": "CHEATS", "default_value": "0", "rules": "required|boolean" },
                { "name": "Password", "env_variable": "PASS", "default_value": "", "rules": "required|string|min:4" },
                { "name": "Note", "env_variable": "NOTE", "default_value": "x", "rules": "nullable|string|max:5" },
                { "name": "Bad", "env_variable": "A=B", "default_value": "" },
            ],
        });
        Egg::read(&egg.to_string()).unwrap()
    }

    fn chosen(pairs: &[(&str, &str)]) -> Env {
        pairs
            .iter()
            .map(|&(name, value)| (name.into(), value.into()))
            .collect()
    }

    #[test]
    fn eggs_are_read() {
        let egg = egg();
        assert_eq!(egg.images[1].1, "example.com/game:1");
        assert_eq!(
            egg.install.as_ref().unwrap().script,
            "#!/bin/bash\necho hi\n"
        );
        assert_eq!(egg.variables.len(), 5);
        assert!(!egg.files[0].is_supported());
        assert!(egg.eula().is_some());
        let env = egg.env(&Env::new(), 7000, Some(512), "x");
        assert_eq!(env["STARTUP"], "./game -port {{SERVER_PORT}} -ip 0.0.0.0");
        assert_eq!(env["SERVER_PORT"], "7000");
        for wrong in ["", "hello", "{}", "[1]", r#"{"name":"x","startup":"y"}"#] {
            assert!(Egg::read(wrong).is_err(), "{wrong}");
        }
        let yaml = "name: Game\nstartup_commands:\n  Default: ./run\ndocker_images:\n  a: b:1\n";
        assert_eq!(Egg::read(yaml).unwrap().startup, "./run");
    }

    #[test]
    fn choices_follow_the_rules() {
        let egg = egg();
        let (image, env) = egg
            .choose(&chosen(&[("PASS", "1234"), ("NOTE", "")]))
            .unwrap();
        assert_eq!(image, "example.com/game:2");
        assert_eq!(env["MAX"], "10");
        assert_eq!(env["NOTE"], "");
        for wrong in [
            ("PASS", ""),
            ("PASS", "123"),
            ("MAX", "21"),
            ("MAX", "1.5"),
            ("MODE", "c"),
            ("CHEATS", "yes"),
            ("NOTE", "123456"),
            ("NOTE", "a\nb"),
            ("docker_image", "evil:1"),
        ] {
            let mut all = chosen(&[("PASS", "1234")]);
            all.extend(chosen(&[wrong]));
            assert!(egg.choose(&all).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn names_fit_in_files() {
        assert_eq!(slug("Garry's Mod (x64)"), "garry-s-mod-x64");
        assert_eq!(slug("\"\r\n"), "game");
    }

    #[test]
    fn pages_on_github_lead_to_their_file() {
        assert_eq!(
            direct("https://github.com/a/b/blob/main/c/egg.json"),
            "https://raw.githubusercontent.com/a/b/main/c/egg.json"
        );
        assert_eq!(
            direct("https://example.com/egg.json"),
            "https://example.com/egg.json"
        );
    }
}

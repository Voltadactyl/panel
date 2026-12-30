//! Finds and installs plugins, mods and modpacks for Minecraft, and changes its software.

use std::collections::{HashMap, HashSet};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256, Sha512};
use tokio::io::AsyncWriteExt;

use crate::{
    AppState,
    activity::Log,
    error::ApiError,
    files::{Files, encode, explain},
    services,
    templates::{self, Env},
};

/// The largest file to install, in bytes.
const MOST_BYTES: u64 = 512 * 1024 * 1024;
/// How many results to show at once.
const PAGE: usize = 20;

/// The variables that make the Minecraft image install a modpack from Modrinth by itself.
const PACK_VARIABLES: [&str; 4] = [
    "MODPACK_PLATFORM",
    "MODRINTH_MODPACK",
    "MODRINTH_VERSION",
    // Only for the panel, to show what's installed.
    "VOLTADACTYL_MODPACK",
];

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Source {
    Modrinth,
    Hangar,
    Spigot,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Modrinth => "modrinth",
            Self::Hangar => "hangar",
            Self::Spigot => "spigot",
        }
    }
}

/// What a kind of Minecraft server can use.
struct Platform {
    /// "plugin" or "mod". Nothing if it takes neither.
    kind: Option<&'static str>,
    folder: &'static str,
    /// What works on it according to Modrinth, with the best match first.
    loaders: &'static [&'static str],
    /// The same for Hangar.
    hangar: Option<&'static str>,
    has_spigot: bool,
}

const BUKKIT: &[&str] = &["paper", "spigot", "bukkit"];

fn platform(template: &str, env: &Env) -> Result<Platform, ApiError> {
    let plugins = |loaders| Platform {
        kind: Some("plugin"),
        folder: "/data/plugins",
        loaders,
        hangar: Some("PAPER"),
        has_spigot: true,
    };
    let mods = |loaders| Platform {
        kind: Some("mod"),
        folder: "/data/mods",
        loaders,
        hangar: None,
        has_spigot: false,
    };
    let proxy = |loaders, hangar| Platform {
        folder: "/server/plugins",
        hangar: Some(hangar),
        has_spigot: false,
        ..plugins(loaders)
    };
    Ok(match template {
        "velocity" => proxy(&["velocity"], "VELOCITY"),
        "bungeecord" => proxy(&["bungeecord"], "WATERFALL"),
        "waterfall" => proxy(&["waterfall", "bungeecord"], "WATERFALL"),
        "minecraft" => match env.get("TYPE").map_or("", String::as_str) {
            "PURPUR" => plugins(&["purpur", "paper", "spigot", "bukkit"]),
            "PAPER" | "PUFFERFISH" | "LEAF" => plugins(BUKKIT),
            // Most plugins for Paper don't work on it.
            "FOLIA" => Platform {
                hangar: None,
                has_spigot: false,
                ..plugins(&["folia"])
            },
            "FABRIC" => mods(&["fabric"]),
            "QUILT" => mods(&["quilt", "fabric"]),
            "FORGE" | "MOHIST" => mods(&["forge"]),
            "NEOFORGE" => mods(&["neoforge"]),
            _ => Platform {
                kind: None,
                ..mods(&[])
            },
        },
        _ => {
            return Err(ApiError::Conflict(
                "Only Minecraft servers and proxies have this.",
            ));
        }
    })
}

/// Whether a service has anything to install or change here.
pub fn is_for(template: &str) -> bool {
    platform(template, &Env::new()).is_ok()
}

/// The Minecraft version of a server. If it's the latest one, the server's log says which.
async fn game_version(template: &str, env: &Env, files: Option<&Files>) -> Option<String> {
    if template != "minecraft" {
        return None;
    }
    let chosen = env.get("VERSION")?;
    if chosen.starts_with(|first: char| first.is_ascii_digit()) {
        return Some(chosen.clone());
    }
    let log = files?.start_of("/data/logs/latest.log", 256 * 1024).await?;
    find_version(&log)
}

fn find_version(log: &str) -> Option<String> {
    let (_, rest) = log.split_once("minecraft server version ")?;
    let version = rest.split_whitespace().next()?;
    let is_version = version.len() <= 40
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte));
    is_version.then(|| version.into())
}

#[derive(Serialize)]
pub struct Software {
    /// The server type and version, for servers that can change those.
    current: Option<Current>,
    /// "plugin" or "mod". Nothing if it takes neither.
    kind: Option<&'static str>,
    sources: Vec<Source>,
    /// The Minecraft version that's really used, if the panel knows.
    game_version: Option<String>,
    modpack: Option<String>,
    installed: Vec<Installed>,
    /// Why the panel can't see what's installed.
    problem: Option<String>,
}

#[derive(Serialize)]
struct Current {
    #[serde(rename = "type")]
    kind: String,
    version: String,
    /// The server types to choose from, with their names.
    types: &'static [(&'static str, &'static str)],
}

#[derive(Serialize)]
struct Installed {
    file: String,
    size: u64,
    /// Where it's from, if the panel installed it.
    #[serde(flatten)]
    addon: Option<Addon>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Addon {
    source: String,
    project: String,
    name: String,
    version: String,
    #[serde(skip)]
    file: String,
}

async fn addons(state: &AppState, id: i64) -> Result<Vec<Addon>, sqlx::Error> {
    sqlx::query_as("SELECT source, project, name, version, file FROM addons WHERE service_id = $1")
        .bind(id)
        .fetch_all(&state.db)
        .await
}

fn is_jar(file: &str) -> bool {
    file.to_lowercase().ends_with(".jar")
}

pub async fn show(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Software>, ApiError> {
    let (template, env) = services::software(&state, id).await?;
    let platform = platform(&template, &env)?;
    let (files, problem) = match Files::open(&state, id).await {
        Ok(files) => (Some(files), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let mut known: HashMap<String, Addon> = addons(&state, id)
        .await?
        .into_iter()
        .map(|addon| (addon.file.clone(), addon))
        .collect();
    let mut installed = Vec::new();
    if let Some(files) = &files {
        for (file, size) in files.sizes(platform.folder).await {
            if is_jar(&file) {
                let addon = known.remove(&file);
                installed.push(Installed { file, size, addon });
            }
        }
    }
    installed.sort_by_key(|one| {
        let name = one.addon.as_ref().map_or(&one.file, |addon| &addon.name);
        name.to_lowercase()
    });
    let mut sources = vec![Source::Modrinth];
    sources.extend(platform.hangar.map(|_| Source::Hangar));
    sources.extend(platform.has_spigot.then_some(Source::Spigot));
    let get = |name: &str| env.get(name).cloned().unwrap_or_default();
    Ok(Json(Software {
        current: (template == "minecraft").then(|| Current {
            kind: get("TYPE"),
            version: get("VERSION"),
            types: templates::choices(&template, "TYPE"),
        }),
        kind: platform.kind,
        sources,
        game_version: game_version(&template, &env, files.as_ref()).await,
        modpack: env.get("VOLTADACTYL_MODPACK").cloned(),
        installed,
        problem,
    }))
}

#[derive(Deserialize)]
pub struct NewSoftware {
    #[serde(rename = "type")]
    kind: String,
    version: String,
}

/// Changes the server type and version, which also stops using a modpack.
pub async fn set_software(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<NewSoftware>,
) -> Result<StatusCode, ApiError> {
    let (template, env) = services::software(&state, id).await?;
    if template != "minecraft" {
        return Err(ApiError::Conflict("This server only has one type."));
    }
    let game = templates::find(&template).and_then(|template| template.game.as_ref());
    let game = game.ok_or_else(|| ApiError::internal("Minecraft isn't a game"))?;
    let mut chosen = env;
    chosen.insert("TYPE".into(), new.kind);
    chosen.insert("VERSION".into(), new.version);
    let mut settings = templates::read_settings(game, &chosen)?;
    let version = settings.get("VERSION").cloned().unwrap_or_default();
    let kind = settings.get("TYPE").cloned().unwrap_or_default();
    settings.retain(|name, _| name == "TYPE" || name == "VERSION");
    services::change_env(&state, id, move |env| {
        env.retain(|name, _| !PACK_VARIABLES.contains(&name.as_str()));
        env.extend(settings);
    })
    .await?;
    let name = services::name_of(&state, id).await?;
    let target = format!("{name} to {} {version}", kind.to_lowercase());
    log.write("Changed the software of", &target).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Search {
    source: Source,
    #[serde(default)]
    query: String,
    #[serde(default)]
    page: usize,
    /// Looks for modpacks instead of plugins or mods.
    #[serde(default)]
    modpacks: bool,
}

#[derive(Serialize)]
pub struct Found {
    /// The project's id, to install it with.
    project: String,
    name: String,
    description: String,
    author: Option<String>,
    icon: Option<String>,
    downloads: u64,
    /// Its page on the website.
    url: String,
    /// It can only be downloaded somewhere else.
    external: bool,
}

#[derive(Serialize)]
pub struct Results {
    results: Vec<Found>,
    has_more: bool,
}

/// Asks another website for something.
async fn ask<T: DeserializeOwned>(
    state: &AppState,
    url: &str,
    query: &[(&str, &str)],
) -> Result<T, ApiError> {
    let send = async {
        let request = state.http.get(url).query(query);
        request.send().await?.error_for_status()?.json().await
    };
    send.await.map_err(|error: reqwest::Error| {
        if error.status() == Some(reqwest::StatusCode::NOT_FOUND) {
            return ApiError::NotFound("This is no longer there.");
        }
        tracing::warn!(%error, "couldn't ask another website");
        if error.status() == Some(reqwest::StatusCode::TOO_MANY_REQUESTS) {
            return ApiError::TooMany("The website gets too many requests. Try again in a minute.");
        }
        ApiError::BadGateway("The website with the downloads doesn't answer. Try again later.")
    })
}

mod modrinth {
    use super::{Deserialize, HashMap};

    #[derive(Deserialize)]
    pub struct Hits {
        pub hits: Vec<Hit>,
        pub total_hits: usize,
    }

    #[derive(Deserialize)]
    pub struct Hit {
        pub project_id: String,
        pub slug: Option<String>,
        pub title: String,
        pub description: String,
        pub author: String,
        pub icon_url: Option<String>,
        pub downloads: u64,
        pub project_type: String,
    }

    #[derive(Deserialize)]
    pub struct Project {
        pub id: String,
        pub title: String,
    }

    #[derive(Deserialize)]
    pub struct Version {
        pub id: String,
        pub project_id: String,
        pub version_number: String,
        pub version_type: String,
        pub game_versions: Vec<String>,
        pub loaders: Vec<String>,
        pub files: Vec<File>,
        #[serde(default)]
        pub dependencies: Vec<Dependency>,
    }

    #[derive(Deserialize)]
    pub struct File {
        pub url: String,
        pub filename: String,
        pub primary: bool,
        pub hashes: HashMap<String, String>,
    }

    #[derive(Deserialize)]
    pub struct Dependency {
        pub project_id: Option<String>,
        pub version_id: Option<String>,
        pub dependency_type: String,
    }
}

mod hangar {
    use super::{Deserialize, HashMap};

    #[derive(Deserialize)]
    pub struct List<T> {
        pub pagination: Pagination,
        pub result: Vec<T>,
    }

    #[derive(Deserialize)]
    pub struct Pagination {
        pub count: usize,
    }

    #[derive(Deserialize)]
    pub struct Project {
        pub name: String,
        pub namespace: Namespace,
        #[serde(default)]
        pub description: String,
        #[serde(rename = "avatarUrl")]
        pub avatar_url: Option<String>,
        pub stats: Stats,
    }

    #[derive(Deserialize)]
    pub struct Namespace {
        pub owner: String,
        pub slug: String,
    }

    #[derive(Deserialize)]
    pub struct Stats {
        pub downloads: u64,
    }

    #[derive(Deserialize)]
    pub struct Version {
        pub name: String,
        pub downloads: HashMap<String, Download>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Download {
        pub file_info: Option<FileInfo>,
        pub download_url: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct FileInfo {
        pub name: String,
        pub sha256_hash: String,
    }
}

mod spiget {
    use super::Deserialize;

    #[derive(Deserialize)]
    pub struct Resource {
        pub id: u64,
        pub name: String,
        #[serde(default)]
        pub tag: String,
        #[serde(default)]
        pub downloads: u64,
        #[serde(default)]
        pub external: bool,
        #[serde(default)]
        pub premium: bool,
        pub icon: Option<Icon>,
        pub file: Option<File>,
        pub version: Option<Version>,
    }

    #[derive(Deserialize)]
    pub struct Icon {
        #[serde(default)]
        pub url: String,
    }

    #[derive(Deserialize)]
    pub struct File {
        #[serde(default, rename = "type")]
        pub kind: String,
    }

    #[derive(Deserialize)]
    pub struct Version {
        pub id: u64,
    }
}

pub async fn search(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(search): Query<Search>,
) -> Result<Json<Results>, ApiError> {
    let (template, env) = services::software(&state, id).await?;
    let platform = platform(&template, &env)?;
    let query = search.query.trim();
    if query.len() > 200 || search.page > 100 {
        return Err(ApiError::Invalid("Search for something shorter."));
    }
    let page = PAGE.to_string();
    let offset = (search.page * PAGE).to_string();
    if search.modpacks && template != "minecraft" {
        return Err(ApiError::Conflict("Only Minecraft servers have modpacks."));
    }
    if !search.modpacks && platform.kind.is_none() {
        return Err(ApiError::Conflict(
            "This server type doesn't use plugins or mods.",
        ));
    }
    let results = match search.source {
        Source::Modrinth => {
            let mut facets: Vec<Vec<String>> = Vec::new();
            if search.modpacks {
                facets.push(vec!["project_type:modpack".into()]);
            } else {
                // Without its files, this only knows a version that was chosen.
                let files = Files::open(&state, id).await.ok();
                let version = game_version(&template, &env, files.as_ref()).await;
                facets.push(vec![format!(
                    "project_type:{}",
                    platform.kind.unwrap_or_default()
                )]);
                let loaders = platform.loaders.iter();
                facets.push(loaders.map(|one| format!("categories:{one}")).collect());
                facets.extend(version.map(|version| vec![format!("versions:{version}")]));
            }
            facets.push(vec![
                "server_side:required".into(),
                "server_side:optional".into(),
            ]);
            let facets = serde_json::to_string(&facets).map_err(ApiError::internal)?;
            let index = if query.is_empty() {
                "downloads"
            } else {
                "relevance"
            };
            let found: modrinth::Hits = ask(
                &state,
                &format!("{}/v2/search", state.sites.modrinth),
                &[
                    ("query", query),
                    ("facets", &facets),
                    ("index", index),
                    ("limit", &page),
                    ("offset", &offset),
                ],
            )
            .await?;
            Results {
                has_more: found.total_hits > (search.page + 1) * PAGE,
                results: found.hits.into_iter().map(from_modrinth).collect(),
            }
        }
        Source::Hangar => {
            let platform = platform.hangar.ok_or(NOT_HERE)?;
            let mut asked = vec![
                ("platform", platform),
                ("limit", &page),
                ("offset", &offset),
                ("sort", "-downloads"),
            ];
            if !query.is_empty() {
                asked.push(("query", query));
            }
            let url = format!("{}/api/v1/projects", state.sites.hangar);
            let found: hangar::List<hangar::Project> = ask(&state, &url, &asked).await?;
            Results {
                has_more: found.pagination.count > (search.page + 1) * PAGE,
                results: found.result.into_iter().map(from_hangar).collect(),
            }
        }
        Source::Spigot => {
            if !platform.has_spigot {
                return Err(NOT_HERE);
            }
            let path = if query.is_empty() {
                "resources/free".into()
            } else {
                format!("search/resources/{}", encode(query))
            };
            let page = (search.page + 1).to_string();
            let size = PAGE.to_string();
            let asked = [
                ("size", size.as_str()),
                ("page", &page),
                ("sort", "-downloads"),
                (
                    "fields",
                    "id,name,tag,downloads,external,premium,icon,file,version",
                ),
            ];
            let url = format!("{}/v2/{path}", state.sites.spiget);
            // It answers "not found" if there's nothing to show.
            let found: Vec<spiget::Resource> = match ask(&state, &url, &asked).await {
                Err(ApiError::NotFound(_)) => Vec::new(),
                other => other?,
            };
            Results {
                has_more: found.len() == PAGE,
                results: found
                    .into_iter()
                    .filter(|resource| !resource.premium)
                    .map(from_spiget)
                    .collect(),
            }
        }
    };
    Ok(Json(results))
}

const NOT_HERE: ApiError = ApiError::Conflict("This website has nothing for this server type.");

fn from_modrinth(hit: modrinth::Hit) -> Found {
    let slug = hit.slug.as_ref().unwrap_or(&hit.project_id);
    Found {
        url: format!("https://modrinth.com/{}/{slug}", hit.project_type),
        project: hit.project_id,
        name: hit.title,
        description: hit.description,
        author: Some(hit.author),
        icon: hit.icon_url.filter(|url| url.starts_with("https://")),
        downloads: hit.downloads,
        external: false,
    }
}

fn from_hangar(project: hangar::Project) -> Found {
    let hangar::Namespace { owner, slug } = project.namespace;
    Found {
        url: format!("https://hangar.papermc.io/{owner}/{slug}"),
        project: slug,
        name: project.name,
        description: project.description,
        author: Some(owner),
        icon: project.avatar_url.filter(|url| url.starts_with("https://")),
        downloads: project.stats.downloads,
        external: false,
    }
}

fn from_spiget(resource: spiget::Resource) -> Found {
    let is_jar = resource.file.is_some_and(|file| file.kind == ".jar");
    let icon = resource.icon.map(|icon| icon.url).unwrap_or_default();
    Found {
        url: format!("https://www.spigotmc.org/resources/{}/", resource.id),
        project: resource.id.to_string(),
        name: resource.name,
        description: resource.tag,
        author: None,
        icon: (!icon.is_empty()).then(|| format!("https://www.spigotmc.org/{icon}")),
        downloads: resource.downloads,
        external: resource.external || !is_jar,
    }
}

/// Something to download, and how to recognize it.
struct Download {
    source: Source,
    project: String,
    name: String,
    version: String,
    url: String,
    file: String,
    check: Check,
}

/// What a file should add up to.
enum Check {
    Sha512(String),
    Sha256(String),
    /// The website doesn't say.
    Unknown,
}

/// A file name that's safe to use, or nothing.
fn jar_name(name: &str) -> Option<String> {
    let is_safe = is_jar(name)
        && name.len() <= 200
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && !name.contains(char::is_control);
    is_safe.then(|| name.into())
}

const BAD_FILE: ApiError = ApiError::Conflict("This doesn't have a file that works here.");

fn is_id(text: &str) -> bool {
    (1..=100).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        && !text.starts_with('.')
}

/// The newest version, but rather a finished one than a test version.
fn newest(versions: Vec<modrinth::Version>) -> Option<modrinth::Version> {
    let mut versions = versions;
    let finished = versions
        .iter()
        .position(|one| one.version_type == "release");
    let index = finished.unwrap_or(0);
    (index < versions.len()).then(|| versions.swap_remove(index))
}

/// Finds a project on Modrinth, and everything it needs.
async fn from_modrinth_with_needs(
    state: &AppState,
    project: &str,
    loaders: &[&str],
    game_version: Option<&str>,
    installed: &HashSet<String>,
) -> Result<Vec<Download>, ApiError> {
    let base = format!("{}/v2", state.sites.modrinth);
    let loaders = serde_json::to_string(loaders).map_err(ApiError::internal)?;
    let versions = game_version.map(|version| format!("[\"{version}\"]"));
    let mut asked = vec![("loaders", loaders.as_str())];
    asked.extend(versions.as_deref().map(|list| ("game_versions", list)));

    let mut downloads: Vec<Download> = Vec::new();
    let mut seen = HashSet::new();
    let mut wanted = vec![(project.to_owned(), None::<String>)];
    while let Some((project, version)) = wanted.pop() {
        let is_first = downloads.is_empty();
        if !is_id(&project) || (!is_first && installed.contains(&project)) {
            continue;
        }
        if !seen.insert(project.clone()) {
            continue;
        }
        if seen.len() > 30 {
            return Err(ApiError::Conflict("This needs too many other downloads."));
        }
        let about: modrinth::Project =
            ask(state, &format!("{base}/project/{project}"), &[]).await?;
        let found: modrinth::Version = match version.filter(|version| is_id(version)) {
            Some(version) => ask(state, &format!("{base}/version/{version}"), &[]).await?,
            None => {
                let url = format!("{base}/project/{project}/version");
                newest(ask(state, &url, &asked).await?).ok_or_else(|| {
                    let version = game_version.unwrap_or("this server");
                    ApiError::Refused(format!("{} doesn't work with {version}.", about.title))
                })?
            }
        };
        for need in found.dependencies {
            if need.dependency_type != "required" {
                continue;
            }
            match (need.project_id, need.version_id) {
                (Some(project), version) => wanted.push((project, version)),
                (None, Some(version)) if is_id(&version) => {
                    let url = format!("{base}/version/{version}");
                    let found: modrinth::Version = ask(state, &url, &[]).await?;
                    wanted.push((found.project_id, Some(version)));
                }
                _ => {}
            }
        }
        let mut files = found.files;
        let primary = files.iter().position(|file| file.primary).unwrap_or(0);
        if files.is_empty() {
            return Err(BAD_FILE);
        }
        let mut file = files.swap_remove(primary);
        let hash = file.hashes.remove("sha512").ok_or(BAD_FILE)?;
        downloads.push(Download {
            source: Source::Modrinth,
            project: about.id,
            name: about.title,
            version: found.version_number,
            url: file.url,
            file: jar_name(&file.filename).ok_or(BAD_FILE)?,
            check: Check::Sha512(hash),
        });
    }
    Ok(downloads)
}

async fn find_on_hangar(
    state: &AppState,
    project: &str,
    platform: &str,
    game_version: Option<&str>,
) -> Result<Download, ApiError> {
    let url = format!("{}/api/v1/projects/{project}", state.sites.hangar);
    let about: hangar::Project = ask(state, &url, &[]).await?;
    let mut asked = vec![
        ("limit", "1"),
        ("platform", platform),
        ("channel", "Release"),
    ];
    asked.extend(game_version.map(|version| ("platformVersion", version)));
    let list = format!("{url}/versions");
    let mut found: hangar::List<hangar::Version> = ask(state, &list, &asked).await?;
    if found.result.is_empty() {
        // Some projects have other names for their finished versions.
        asked.retain(|(name, _)| *name != "channel");
        found = ask(state, &list, &asked).await?;
    }
    let version = found.result.into_iter().next().ok_or_else(|| {
        let version = game_version.unwrap_or("this server");
        ApiError::Refused(format!("{} doesn't work with {version}.", about.name))
    })?;
    let mut downloads = version.downloads;
    let download = downloads.remove(platform).ok_or(BAD_FILE)?;
    let (Some(info), Some(url)) = (download.file_info, download.download_url) else {
        return Err(ApiError::Conflict(
            "This can only be downloaded from its own website.",
        ));
    };
    Ok(Download {
        source: Source::Hangar,
        project: project.into(),
        name: about.name,
        version: version.name,
        url,
        file: jar_name(&info.name).ok_or(BAD_FILE)?,
        check: Check::Sha256(info.sha256_hash),
    })
}

async fn find_on_spigot(state: &AppState, project: &str) -> Result<Download, ApiError> {
    let id: u64 = project.parse().map_err(|_| BAD_FILE)?;
    let url = format!("{}/v2/resources/{id}", state.sites.spiget);
    let about: spiget::Resource = ask(state, &url, &[]).await?;
    let is_jar = about.file.is_some_and(|file| file.kind == ".jar");
    if about.premium || about.external || !is_jar {
        return Err(ApiError::Conflict(
            "This can only be downloaded from its own website.",
        ));
    }
    let name: String = about
        .name
        .chars()
        .filter(|char| char.is_ascii_alphanumeric() || " -_.".contains(*char))
        .take(60)
        .collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join("-");
    let name = name.trim_matches(['.', '-']);
    Ok(Download {
        source: Source::Spigot,
        project: id.to_string(),
        file: if name.is_empty() {
            format!("spigot-{id}.jar")
        } else {
            format!("{name}.jar")
        },
        name: about.name,
        version: about
            .version
            .map_or_else(String::new, |version| version.id.to_string()),
        url: format!("{url}/download"),
        check: Check::Unknown,
    })
}

#[derive(Deserialize)]
pub struct Chosen {
    source: Source,
    project: String,
}

/// Installs the newest version of a plugin or mod that works on the server, or updates it.
pub async fn install(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(chosen): Json<Chosen>,
) -> Result<StatusCode, ApiError> {
    let (template, env) = services::software(&state, id).await?;
    let platform = platform(&template, &env)?;
    if platform.kind.is_none() {
        return Err(ApiError::Conflict(
            "This server type doesn't use plugins or mods.",
        ));
    }
    if !is_id(&chosen.project) {
        return Err(ApiError::NotFound("This is no longer there."));
    }
    let files = Files::open(&state, id).await?;
    let version = game_version(&template, &env, Some(&files)).await;
    if template == "minecraft" && version.is_none() {
        return Err(ApiError::Conflict(
            "The panel doesn't know the Minecraft version yet. Let the server start once, or choose a version.",
        ));
    }
    let version = version.as_deref();
    let current = addons(&state, id).await?;
    let downloads = match chosen.source {
        Source::Modrinth => {
            let present: HashSet<String> = files
                .sizes(platform.folder)
                .await
                .into_iter()
                .map(|(file, _)| file)
                .collect();
            let installed = current
                .iter()
                .filter(|addon| addon.source == "modrinth" && present.contains(&addon.file))
                .map(|addon| addon.project.clone())
                .collect();
            from_modrinth_with_needs(
                &state,
                &chosen.project,
                platform.loaders,
                version,
                &installed,
            )
            .await?
        }
        Source::Hangar => {
            let platform = platform.hangar.ok_or(NOT_HERE)?;
            vec![find_on_hangar(&state, &chosen.project, platform, version).await?]
        }
        Source::Spigot if platform.has_spigot => {
            vec![find_on_spigot(&state, &chosen.project).await?]
        }
        Source::Spigot => return Err(NOT_HERE),
    };
    // Fails if it's there already.
    let _ = files.sftp.create_dir(platform.folder).await;
    // What it needs comes first, so that it's never there without that.
    for download in downloads.iter().rev() {
        fetch(&state, &files, platform.folder, download).await?;
        let old = current.iter().find(|addon| {
            addon.source == download.source.name() && addon.project == download.project
        });
        if let Some(old) = old.filter(|old| old.file != download.file) {
            let _ = files
                .sftp
                .remove_file(format!("{}/{}", platform.folder, old.file))
                .await;
        }
        sqlx::query(
            "INSERT INTO addons (service_id, source, project, name, version, file)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (service_id, source, project) DO UPDATE
             SET name = $4, version = $5, file = $6",
        )
        .bind(id)
        .bind(download.source.name())
        .bind(&download.project)
        .bind(&download.name)
        .bind(&download.version)
        .bind(&download.file)
        .execute(&state.db)
        .await?;
    }
    let names: Vec<_> = downloads.iter().map(|one| one.name.as_str()).collect();
    let service = services::name_of(&state, id).await?;
    let target = format!("{} on {service}", names.join(", "));
    log.write("Installed", &target).await;
    Ok(StatusCode::CREATED)
}

/// Downloads a file straight into the server's folder, and checks it before it's used.
async fn fetch(
    state: &AppState,
    files: &Files,
    folder: &str,
    download: &Download,
) -> Result<(), ApiError> {
    const CUT: ApiError = ApiError::BadGateway("The download was cut short. Try again.");
    let sent = state.http.get(&download.url).send().await;
    let response = sent.and_then(reqwest::Response::error_for_status);
    let response = response.map_err(|error| {
        tracing::warn!(%error, "couldn't download an addon");
        ApiError::BadGateway("The website doesn't give the file. Try again later.")
    })?;
    let path = format!("{folder}/{}", download.file);
    files
        .save(&path, async |file| {
            let mut content = response.bytes_stream();
            let (mut sha256, mut sha512) = (Sha256::new(), Sha512::new());
            let mut size = 0;
            let mut start = Vec::new();
            while let Some(part) = content.next().await {
                let part = part.map_err(|_| CUT)?;
                size += part.len() as u64;
                if size > MOST_BYTES {
                    return Err(ApiError::Conflict("This file is larger than 512 MB."));
                }
                if start.len() < 4 {
                    start.extend(part.iter().take(4));
                }
                match download.check {
                    Check::Sha512(_) => sha512.update(&part),
                    Check::Sha256(_) => sha256.update(&part),
                    Check::Unknown => {}
                }
                file.write_all(&part).await.map_err(ApiError::internal)?;
            }
            // Java's files are zip files, and a page with an error isn't.
            let is_right = start.starts_with(b"PK\x03\x04")
                && match &download.check {
                    Check::Sha512(hash) => hex(&sha512.finalize()) == hash.to_lowercase(),
                    Check::Sha256(hash) => hex(&sha256.finalize()) == hash.to_lowercase(),
                    Check::Unknown => true,
                };
            if is_right { Ok(()) } else { Err(BAD_DOWNLOAD) }
        })
        .await
}

const BAD_DOWNLOAD: ApiError = ApiError::BadGateway(
    "The website sent something else than the right file, so it wasn't installed.",
);

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Deserialize)]
pub struct Unwanted {
    file: String,
}

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Query(Unwanted { file }): Query<Unwanted>,
) -> Result<StatusCode, ApiError> {
    let (template, env) = services::software(&state, id).await?;
    let platform = platform(&template, &env)?;
    let file = jar_name(&file).ok_or(BAD_FILE)?;
    let files = Files::open(&state, id).await?;
    files
        .sftp
        .remove_file(format!("{}/{file}", platform.folder))
        .await
        .map_err(explain)?;
    sqlx::query("DELETE FROM addons WHERE service_id = $1 AND file = $2")
        .bind(id)
        .bind(&file)
        .execute(&state.db)
        .await?;
    let service = services::name_of(&state, id).await?;
    log.write("Removed", &format!("{file} from {service}"))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Pack {
    project: String,
}

/// Switches a server to the newest version of a modpack. The server's own image installs it.
pub async fn set_modpack(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(pack): Json<Pack>,
) -> Result<StatusCode, ApiError> {
    let (template, _) = services::software(&state, id).await?;
    if template != "minecraft" {
        return Err(ApiError::Conflict("Only Minecraft servers have modpacks."));
    }
    if !is_id(&pack.project) {
        return Err(ApiError::NotFound("This is no longer there."));
    }
    let base = format!("{}/v2/project/{}", state.sites.modrinth, pack.project);
    let about: modrinth::Project = ask(&state, &base, &[]).await?;
    let versions: Vec<modrinth::Version> = ask(&state, &format!("{base}/version"), &[]).await?;
    const LOADERS: [&str; 4] = ["fabric", "quilt", "neoforge", "forge"];
    let loader = |version: &modrinth::Version| {
        let has = |loader: &&str| version.loaders.iter().any(|one| one == loader);
        LOADERS.into_iter().find(has)
    };
    let usable = versions.into_iter().filter(|one| loader(one).is_some());
    let version = newest(usable.collect()).ok_or(BAD_FILE)?;
    let kind = loader(&version).unwrap_or_default().to_uppercase();
    let game_version = version.game_versions.last().cloned().ok_or(BAD_FILE)?;
    let name = format!("{} {}", about.title, version.version_number);
    let shown = name.clone();
    services::change_env(&state, id, move |env| {
        env.insert("TYPE".into(), kind);
        env.insert("VERSION".into(), game_version);
        let values = ["MODRINTH".into(), about.id, version.id, shown];
        env.extend(PACK_VARIABLES.map(String::from).into_iter().zip(values));
    })
    .await?;
    let service = services::name_of(&state, id).await?;
    log.write("Installed modpack", &format!("{name} on {service}"))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::{find_version, is_id, jar_name};

    #[test]
    fn the_version_is_in_the_log() {
        let log = "[12:00:00] [main/INFO]: x\n[12:00:01] [Server thread/INFO]: Starting minecraft server version 1.21.4\nmore";
        assert_eq!(find_version(log).as_deref(), Some("1.21.4"));
        assert_eq!(find_version("nothing"), None);
        assert_eq!(find_version("minecraft server version \"]&x"), None);
    }

    #[test]
    fn file_names_cannot_leave_their_folder() {
        assert!(jar_name("Essentials X-2.jar").is_some());
        for name in [
            "../a.jar", "a/b.jar", "a\\b.jar", ".jar", "a.exe", "a\n.jar",
        ] {
            assert_eq!(jar_name(name), None, "{name}");
        }
        assert!(is_id("fabric-api") && !is_id("../user") && !is_id("a/b") && !is_id(""));
    }
}

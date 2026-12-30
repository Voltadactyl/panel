//! Work on files that can take a while: archives, downloads from a link and searches.

use std::{
    collections::HashMap,
    error::Error,
    io,
    net::{IpAddr, Ipv6Addr, SocketAddr},
    sync::{Arc, Mutex, MutexGuard},
};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use futures_util::StreamExt;
use reqwest::{
    Url,
    dns::{Addrs, Name, Resolve, Resolving},
    header, redirect,
};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use crate::{
    AppState,
    activity::Log,
    docker, eggs,
    error::ApiError,
    files::{Files, explain},
    nodes::Host,
    services,
    wings::Wings,
};

/// What the panel is doing with a service's files, or how the last of that went.
#[derive(Clone, Serialize)]
pub struct Task {
    id: u64,
    text: String,
    is_done: bool,
    error: Option<String>,
}

/// The last task of each service.
#[derive(Default)]
pub struct Tasks(Mutex<HashMap<i64, Task>>);

impl Tasks {
    fn lock(&self) -> MutexGuard<'_, HashMap<i64, Task>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn start(&self, service: i64, text: String) -> Result<(), ApiError> {
        let mut tasks = self.lock();
        let last = tasks.get(&service);
        if last.is_some_and(|task| !task.is_done) {
            return Err(ApiError::Conflict(
                "The panel is still busy with this service's files. Try again when that's done.",
            ));
        }
        let task = Task {
            id: last.map_or(1, |task| task.id + 1),
            text,
            is_done: false,
            error: None,
        };
        tasks.insert(service, task);
        Ok(())
    }

    fn update(&self, service: i64, edit: impl FnOnce(&mut Task)) {
        if let Some(task) = self.lock().get_mut(&service) {
            edit(task);
        }
    }
}

/// Does something in the background, one thing at a time for each service.
fn run(
    state: &AppState,
    service: i64,
    text: String,
    work: impl Future<Output = Result<(), String>> + Send + 'static,
) -> Result<StatusCode, ApiError> {
    state.file_tasks.start(service, text)?;
    let tasks = state.file_tasks.clone();
    tokio::spawn(async move {
        // A task of its own, so that it also ends if the work panics.
        let result = tokio::spawn(work).await;
        let error = result.unwrap_or_else(|error| {
            tracing::error!(%error, service, "work on files failed");
            Err("Something went wrong in the panel. Check its logs.".into())
        });
        tasks.update(service, |task| {
            task.is_done = true;
            task.error = error.err();
        });
    });
    Ok(StatusCode::ACCEPTED)
}

pub async fn show(State(state): State<AppState>, Path(id): Path<i64>) -> Json<Option<Task>> {
    Json(state.file_tasks.lock().get(&id).cloned())
}

/// Runs a script with the files of a service, and fails with the last thing it said.
async fn run_script(
    state: AppState,
    id: i64,
    script: &'static str,
    env: Vec<String>,
    arguments: Vec<String>,
) -> Result<(), String> {
    let place = services::files(&state, id).await.map_err(|error| {
        tracing::warn!(?error, id, "couldn't reach files");
        "The panel can't reach this service's files."
    })?;
    let docker = place.host.docker().map_err(|error| error.to_string())?;
    let (code, output) =
        docker::run_with_files(docker, &place.container, script, env, arguments).await?;
    if code == Some(0) {
        return Ok(());
    }
    let output = docker::plain(&String::from_utf8_lossy(&output));
    let last = output.lines().rfind(|line| !line.trim().is_empty());
    let last = last.unwrap_or("It stopped without saying why. There may not be enough space.");
    Err(last.chars().take(500).collect())
}

/// Checks the name of something in a folder.
fn is_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name.len() <= 255
        && !name.contains(|c: char| c == '/' || c.is_control())
}

#[derive(Deserialize)]
pub struct Zip {
    folder: String,
    /// What to put in it, from this folder.
    names: Vec<String>,
    /// What to call it.
    name: String,
}

/// Packs files and folders into a zip file next to them.
pub async fn zip(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<Zip>,
) -> Result<StatusCode, ApiError> {
    if new.names.is_empty() || new.names.len() > 1000 || !new.names.iter().all(|one| is_name(one)) {
        return Err(ApiError::Invalid("Choose up to 1000 files or folders."));
    }
    let mut name = new.name.trim().to_owned();
    if !is_name(&name) {
        return Err(ApiError::Invalid("Enter a name without slashes."));
    }
    let place = services::files(&state, id).await?;
    // Wings only makes this kind of archive.
    let end = match place.host {
        Host::Docker(_) => ".zip",
        Host::Wings(_) => ".tar.gz",
    };
    if !name.to_lowercase().ends_with(end) {
        name = name.trim_end_matches(".zip").to_owned() + end;
    }
    let files = Files::at(&place).await?;
    let folder = files.check(&new.folder)?;
    let to = files.check_inside(&format!("{folder}/{name}"))?;
    if files.sftp.symlink_metadata(&to).await.is_ok() {
        return Err(EXISTS);
    }
    let target = files.target(&to);
    if let Host::Wings(wings) = place.host {
        let work = pack_on_wings(wings, place.container, files, folder, new.names, to);
        let status = run(&state, id, format!("Making {name}"), work)?;
        log.write("Zipped", &target).await;
        return Ok(status);
    }
    let env = vec![format!("FOLDER={folder}"), format!("TO={to}")];
    // Otherwise one that starts with a dash would be an option.
    let names = new.names.iter().map(|name| format!("./{name}")).collect();
    let script = include_str!("scripts/zip.sh");
    let work = run_script(state.clone(), id, script, env, names);
    let status = run(&state, id, format!("Making {name}"), work)?;
    log.write("Zipped", &target).await;
    Ok(status)
}

/// What Wings calls a path of the panel.
fn on_wings(path: &str) -> &str {
    match path.strip_prefix(eggs::HOME) {
        Some("") | None => "/",
        Some(rest) => rest,
    }
}

async fn pack_on_wings(
    wings: Wings,
    server: String,
    files: Files,
    folder: String,
    names: Vec<String>,
    to: String,
) -> Result<(), String> {
    let made = wings.compress(&server, on_wings(&folder), &names).await?;
    let renamed = files.sftp.rename(format!("{folder}/{made}"), to).await;
    renamed.map_err(|_| format!("The archive is there, but it's called {made}."))
}

/// Unpacks a file in one folder into another.
async fn unpack_on_wings(
    wings: Wings,
    server: String,
    files: Files,
    from: String,
    to: String,
) -> Result<(), String> {
    // Fails if it's there already, which is fine.
    let _ = files.sftp.create_dir(&to).await;
    let to = on_wings(&to);
    // Wings wants the path from the folder it goes to.
    let up = to.split('/').filter(|part| !part.is_empty()).count();
    let file = "../".repeat(up) + on_wings(&from).trim_start_matches('/');
    wings.decompress(&server, to, &file).await?;
    Ok(())
}

const EXISTS: ApiError = ApiError::Conflict("Something with this name already exists.");

const ARCHIVES: [&str; 10] = [
    ".zip", ".jar", ".mrpack", ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz",
];

#[derive(Deserialize)]
pub struct Unzip {
    path: String,
    /// The folder to unpack it into, which is made if it isn't there.
    to: String,
}

/// Unpacks an archive, and replaces files that are already there.
pub async fn unzip(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<Unzip>,
) -> Result<StatusCode, ApiError> {
    let place = services::files(&state, id).await?;
    let files = Files::at(&place).await?;
    let from = files.check_inside(&new.path)?;
    let to = files.check(&new.to)?;
    let lower = from.to_lowercase();
    if !ARCHIVES.iter().any(|end| lower.ends_with(end)) {
        return Err(ApiError::Invalid(
            "The panel can only unpack zip and tar files.",
        ));
    }
    let about = files.sftp.metadata(&from).await.map_err(explain)?;
    if !about.is_regular() {
        return Err(ApiError::Conflict("This isn't a normal file."));
    }
    if let Ok(about) = files.sftp.metadata(&to).await
        && !about.is_dir()
    {
        return Err(ApiError::Conflict(
            "There's a file with the name of this folder.",
        ));
    }
    let name = from.rsplit('/').next().unwrap_or_default();
    let target = files.target(&from);
    if let Host::Wings(wings) = place.host {
        let text = format!("Unpacking {name}");
        let work = unpack_on_wings(wings, place.container, files, from, to);
        let status = run(&state, id, text, work)?;
        log.write("Unpacked", &target).await;
        return Ok(status);
    }
    let env = vec![format!("FROM={from}"), format!("TO={to}")];
    let script = include_str!("scripts/unzip.sh");
    let work = run_script(state.clone(), id, script, env, Vec::new());
    let status = run(&state, id, format!("Unpacking {name}"), work)?;
    log.write("Unpacked", &target).await;
    Ok(status)
}

#[derive(Deserialize)]
pub struct Search {
    path: String,
    text: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Found {
    path: String,
    /// "folder" or "file".
    kind: &'static str,
    /// The line it's on, if it's in the file and not in its name.
    line: Option<u64>,
    text: Option<String>,
}

pub async fn search(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<Search>,
) -> Result<Json<Vec<Found>>, ApiError> {
    let text = query.text.trim();
    if text.chars().count() < 2 || text.len() > 200 || text.contains(char::is_control) {
        return Err(ApiError::Invalid("Search for 2 to 200 characters."));
    }
    let place = services::files(&state, id).await?;
    let Host::Docker(docker) = &place.host else {
        return Err(ApiError::Conflict(
            "Searching doesn't work on nodes with Wings yet.",
        ));
    };
    let files = Files::at(&place).await?;
    let folder = files.check(&query.path)?;
    let env = vec![
        format!("FOLDER={folder}"),
        format!("TEXT={text}"),
        // Names and texts aren't only in English.
        "LC_ALL=C.UTF-8".into(),
    ];
    let script = include_str!("scripts/search.sh");
    let (code, output) = docker::run_with_files(docker, &place.container, script, env, Vec::new())
        .await
        .map_err(ApiError::Docker)?;
    if code != Some(0) {
        return Err(ApiError::NotFound("This folder no longer exists."));
    }
    Ok(Json(read_found(&folder, &String::from_utf8_lossy(&output))))
}

/// Reads what the search script printed: names, a line with a slash, and then lines from files.
fn read_found(folder: &str, output: &str) -> Vec<Found> {
    let mut lines = output.lines();
    let names = lines.by_ref().take_while(|line| *line != "/");
    let mut found: Vec<Found> = names
        .filter_map(|line| {
            let (kind, path) = line.split_once(' ')?;
            Some(Found {
                path: format!("{folder}/{path}"),
                kind: if kind == "d" { "folder" } else { "file" },
                line: None,
                text: None,
            })
        })
        .collect();
    found.extend(lines.filter_map(|line| {
        let (path, rest) = line.split_once('\0')?;
        let (number, text) = rest.split_once(':')?;
        Some(Found {
            path: format!("{folder}/{}", path.trim_start_matches("./")),
            kind: "file",
            line: Some(number.parse().ok()?),
            text: Some(text.trim().chars().take(200).collect()),
        })
    }));
    found
}

#[derive(Deserialize)]
pub struct Fetch {
    url: String,
    folder: String,
    /// What to call the file. The website decides if it's left out.
    #[serde(default)]
    name: String,
}

/// Downloads a file from a link into a folder.
pub async fn fetch(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<Fetch>,
) -> Result<StatusCode, ApiError> {
    let bad_link = ApiError::Invalid("Enter a link that starts with https://.");
    let url = Url::parse(new.url.trim()).map_err(|_| bad_link)?;
    if !may_visit(&url, state.sites.allow_private) {
        return Err(ApiError::Invalid(
            "Enter a link to a website that's on the internet.",
        ));
    }
    let given = new.name.trim().to_owned();
    if !given.is_empty() && !is_name(&given) {
        return Err(ApiError::Invalid("Enter a name without slashes."));
    }
    let files = Files::open(&state, id).await?;
    let folder = files.check(&new.folder)?;
    let about = files.sftp.metadata(&folder).await.map_err(explain)?;
    if !about.is_dir() {
        return Err(ApiError::Conflict("This isn't a folder."));
    }

    let client = client(state.sites.allow_private).map_err(ApiError::internal)?;
    let sent = client.get(url).send().await;
    let response = sent
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| {
            tracing::warn!(%error, "couldn't download a file");
            ApiError::BadGateway(
                "The website doesn't give this file. Check that the link works without logging in.",
            )
        })?;
    let name = if given.is_empty() {
        name_of(&response).unwrap_or_else(|| "download".into())
    } else {
        given
    };
    let path = files.check_inside(&format!("{folder}/{name}"))?;
    if files.sftp.symlink_metadata(&path).await.is_ok() {
        return Err(EXISTS);
    }
    let target = files.target(&path);
    let tasks = state.file_tasks.clone();
    let work = async move {
        let saved = save(&files, &path, response, |text| {
            tasks.update(id, |task| task.text = text);
        });
        saved.await.map_err(|error| match error {
            ApiError::Docker(reason) => reason,
            ApiError::BadGateway(reason) => reason.into(),
            error => {
                tracing::warn!(?error, id, "couldn't save a download");
                "The file couldn't be saved. There may not be enough space.".into()
            }
        })
    };
    let status = run(&state, id, format!("Downloading {name}"), work)?;
    log.write("Downloaded from a link", &target).await;
    Ok(status)
}

async fn save(
    files: &Files,
    path: &str,
    response: reqwest::Response,
    report: impl Fn(String),
) -> Result<(), ApiError> {
    const MB: u64 = 1024 * 1024;
    let name = path.rsplit('/').next().unwrap_or_default();
    let total = response.content_length().filter(|&total| total > MB);
    files
        .save(path, async |file| {
            let mut content = response.bytes_stream();
            let mut size = 0;
            while let Some(part) = content.next().await {
                let part = part.map_err(|error| {
                    tracing::warn!(%error, "a download was cut short");
                    ApiError::BadGateway("The download was cut short. Try again.")
                })?;
                let before = size / MB;
                size += part.len() as u64;
                if size / MB != before {
                    report(match total {
                        Some(total) => {
                            let percent = (size * 100 / total).min(100);
                            format!("Downloading {name}: {percent}% of {} MB", total / MB)
                        }
                        None => format!("Downloading {name}: {} MB", size / MB),
                    });
                }
                file.write_all(&part).await.map_err(ApiError::internal)?;
            }
            Ok(())
        })
        .await
}

/// What the website calls a file.
fn name_of(response: &reqwest::Response) -> Option<String> {
    let header = response.headers().get(header::CONTENT_DISPOSITION);
    let given = header.and_then(|value| read_disposition(value.to_str().ok()?));
    let last = || {
        let last = response.url().path_segments()?.next_back()?;
        Some(decode(last))
    };
    given.or_else(last).filter(|name| is_name(name))
}

fn read_disposition(header: &str) -> Option<String> {
    let mut plain = None;
    for part in header.split(';') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        match key.trim().to_lowercase().as_str() {
            "filename*" => return Some(decode(value.rsplit_once("''")?.1)),
            "filename" => plain = Some(value.to_owned()),
            _ => {}
        }
    }
    plain
}

/// Reads text from an address, where `%20` is a space.
fn decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let digits = after.get(..2).and_then(|two| std::str::from_utf8(two).ok());
        let coded = digits.and_then(|two| u8::from_str_radix(two, 16).ok());
        match coded {
            Some(coded) if byte == b'%' => {
                bytes.push(coded);
                rest = &after[2..];
            }
            _ => {
                bytes.push(byte);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Whether an address is on the internet, and not on the server or its own network.
fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_documentation()
                || a == 0
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (b == 18 || b == 19)))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(v4.into());
            }
            // Only this part is given out, without the parts that lead to IPv4 addresses.
            let [first, second, ..] = v6.segments();
            first & 0xe000 == 0x2000
                && first != 0x2002
                && !(first == 0x2001 && (second == 0 || second == 0xdb8))
                && v6 != Ipv6Addr::UNSPECIFIED
        }
    }
}

/// Checks a link, apart from where its name leads, which [`Public`] does.
fn may_visit(url: &Url, allow_private: bool) -> bool {
    let host = url.host_str().unwrap_or_default();
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let is_web = matches!(url.scheme(), "http" | "https") && !host.is_empty();
    let is_private = host
        .parse()
        .map_or_else(|_| host == "localhost", |address| !is_public(address));
    is_web && (allow_private || !is_private)
}

/// Finds the addresses of websites, and leaves out private ones. Otherwise people with access to
/// some files could read what only the panel's own network may see.
struct Public;

impl Resolve for Public {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public: Vec<SocketAddr> = found.filter(|found| is_public(found.ip())).collect();
            if public.is_empty() {
                let error = io::Error::other("this name doesn't lead to a public address");
                return Err(Box::new(error) as Box<dyn Error + Send + Sync>);
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

fn client(allow_private: bool) -> reqwest::Result<reqwest::Client> {
    let redirects = redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > 10 || !may_visit(attempt.url(), allow_private) {
            attempt.error("this redirect isn't allowed")
        } else {
            attempt.follow()
        }
    });
    let builder = crate::http().redirect(redirects);
    if allow_private {
        builder.build()
    } else {
        builder.dns_resolver(Arc::new(Public)).build()
    }
}

#[cfg(test)]
mod tests {
    use reqwest::Url;

    use super::{Found, decode, is_public, may_visit, read_disposition, read_found};

    #[test]
    fn private_addresses_are_refused() {
        for address in [
            "127.0.0.1",
            "10.1.2.3",
            "172.17.0.1",
            "192.168.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "::",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "fd00::1",
            "fe80::1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::",
        ] {
            assert!(!is_public(address.parse().unwrap()), "{address}");
        }
        for address in ["1.1.1.1", "172.32.0.1", "2606:4700::1111"] {
            assert!(is_public(address.parse().unwrap()), "{address}");
        }
        for link in [
            "http://127.0.0.1/",
            "http://2130706433/",
            "http://0x7f.1/",
            "http://[::1]:80/",
            "http://localhost/",
            "file:///etc/passwd",
            "ftp://example.com/",
        ] {
            assert!(!may_visit(&Url::parse(link).unwrap(), false), "{link}");
        }
        assert!(may_visit(
            &Url::parse("https://example.com/a").unwrap(),
            false
        ));
    }

    #[test]
    fn names_of_downloads_are_read() {
        let read = |header| read_disposition(header).unwrap();
        assert_eq!(read("attachment; filename=\"my map.zip\""), "my map.zip");
        assert_eq!(
            read("attachment; filename=a.zip; filename*=UTF-8''Z%C3%BC.zip"),
            "Zü.zip"
        );
        assert_eq!(read_disposition("inline"), None);
        assert_eq!(decode("a%20b%2"), "a b%2");
    }

    #[test]
    fn what_was_found_is_read() {
        let output = "d a/World\nf world.zip\n/\n./a/b: c.txt\u{0}12: hello: world\nbroken\n";
        let found = |path: &str, kind, line, text: Option<&str>| Found {
            path: path.into(),
            kind,
            line,
            text: text.map(Into::into),
        };
        assert_eq!(
            read_found("/data", output),
            [
                found("/data/a/World", "folder", None, None),
                found("/data/world.zip", "file", None, None),
                found("/data/a/b: c.txt", "file", Some(12), Some("hello: world")),
            ]
        );
    }
}

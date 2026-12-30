//! Lets people manage the files of a service, also while it's stopped.
//!
//! A small helper container next to the service has the same volumes and an SFTP server. It runs
//! as the owner of the files, so that the service can still use what people add.

use std::io;

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::{StreamExt, TryStreamExt, stream};
use russh_sftp::{
    client::{
        SftpSession,
        error::Error,
        fs::{File, Metadata, ReadDir},
    },
    protocol::{FileType, OpenFlags, StatusCode as SftpStatus},
};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::io::{ReaderStream, StreamReader};

use crate::{
    AppState,
    activity::Log,
    docker, eggs,
    error::ApiError,
    nodes::Host,
    services::{self, Place},
    wings,
};

/// The largest file to edit in the browser, in bytes.
const MOST_TEXT: u64 = 1024 * 1024;
const NOT_THERE: ApiError = ApiError::NotFound("This file or folder no longer exists.");

type Done<T> = Result<T, Error>;

/// An SFTP connection. On Wings, the folder that everything is in there is called `/`, but the
/// panel uses the same paths as in the service's container everywhere.
pub struct Sftp {
    session: SftpSession,
    /// Keeps the connection to Wings open.
    wings: Option<russh::client::Handle<wings::Visitor>>,
}

impl Sftp {
    fn path(&self, path: impl Into<String>) -> String {
        let path = path.into();
        if self.wings.is_none() {
            return path;
        }
        match path.strip_prefix(eggs::HOME) {
            Some("") => "/".into(),
            Some(rest) => rest.into(),
            None => path,
        }
    }

    pub async fn create(&self, path: impl Into<String>) -> Done<File> {
        self.session.create(self.path(path)).await
    }

    pub async fn create_dir(&self, path: impl Into<String>) -> Done<()> {
        self.session.create_dir(self.path(path)).await
    }

    pub async fn metadata(&self, path: impl Into<String>) -> Done<Metadata> {
        self.session.metadata(self.path(path)).await
    }

    pub async fn symlink_metadata(&self, path: impl Into<String>) -> Done<Metadata> {
        self.session.symlink_metadata(self.path(path)).await
    }

    pub async fn open(&self, path: impl Into<String>) -> Done<File> {
        self.session.open(self.path(path)).await
    }

    pub async fn open_with_flags(&self, path: impl Into<String>, flags: OpenFlags) -> Done<File> {
        self.session.open_with_flags(self.path(path), flags).await
    }

    pub async fn read_dir(&self, path: impl Into<String>) -> Done<ReadDir> {
        self.session.read_dir(self.path(path)).await
    }

    pub async fn remove_dir(&self, path: impl Into<String>) -> Done<()> {
        self.session.remove_dir(self.path(path)).await
    }

    pub async fn remove_file(&self, path: impl Into<String>) -> Done<()> {
        self.session.remove_file(self.path(path)).await
    }

    pub async fn rename(&self, from: impl Into<String>, to: impl Into<String>) -> Done<()> {
        self.session.rename(self.path(from), self.path(to)).await
    }

    /// Puts a file in the place of another one.
    async fn replace(&self, from: &str, to: &str) -> Result<(), ApiError> {
        if self.wings.is_none() {
            return match self.session.posix_rename(from, to).await.map_err(explain)? {
                true => Ok(()),
                false => Err(ApiError::internal("the files helper can't replace files")),
            };
        }
        // Wings refuses to rename to something that's there, so that goes out of the way first.
        let old = format!("{to}.old");
        let had_one = self.symlink_metadata(to).await.is_ok();
        if had_one {
            let _ = self.remove_file(&old).await;
            self.rename(to, &old).await.map_err(explain)?;
        }
        let moved = self.rename(from, to).await;
        if had_one {
            match &moved {
                Ok(()) => drop(self.remove_file(&old).await),
                Err(_) => drop(self.rename(&old, to).await),
            }
        }
        moved.map_err(explain)
    }
}

/// A connection to the files of a service.
pub struct Files {
    pub sftp: Sftp,
    /// The folders whose contents are kept, with the most important one first.
    folders: Vec<String>,
    service: String,
}

impl Files {
    pub async fn open(state: &AppState, id: i64) -> Result<Self, ApiError> {
        Self::at(&services::files(state, id).await?).await
    }

    /// Like [`Self::open`], for the panel's own work on a service.
    pub async fn at(place: &Place) -> Result<Self, ApiError> {
        let (session, wings, folders) = match &place.host {
            Host::Docker(docker) => {
                let (stream, folders) = docker::open_files(docker, &place.container)
                    .await
                    .map_err(ApiError::Docker)?;
                (SftpSession::new(stream).await, None, folders)
            }
            Host::Wings(wings) => {
                let connection = wings.files(&place.container).await?;
                let session = SftpSession::new(connection.stream).await;
                (session, Some(connection.session), vec![eggs::HOME.into()])
            }
        };
        let session = session.map_err(ApiError::internal)?;
        // Slow disks and large folders can take longer than the default.
        session.set_timeout(60);
        Ok(Self {
            sftp: Sftp { session, wings },
            folders,
            service: place.name.clone(),
        })
    }

    /// Checks that a path is in one of the folders, so that it doesn't show the helper's own files.
    pub fn check(&self, path: &str) -> Result<String, ApiError> {
        clean(path, &self.folders).ok_or(ApiError::Invalid(
            "This isn't in the service's data folder.",
        ))
    }

    /// Like [`Self::check`], but for something in the folder and not the folder itself.
    pub fn check_inside(&self, path: &str) -> Result<String, ApiError> {
        let path = self.check(path)?;
        if self.folders.contains(&path) {
            return Err(ApiError::Invalid("The data folder itself has to stay."));
        }
        Ok(path)
    }

    /// Writes a file, and only replaces the one that's there once that worked.
    pub async fn save(
        &self,
        path: &str,
        write: impl AsyncFnOnce(&mut File) -> Result<(), ApiError>,
    ) -> Result<(), ApiError> {
        let partial = format!("{path}.upload");
        let save = async {
            let mut file = self.sftp.create(&partial).await.map_err(explain)?;
            write(&mut file).await?;
            file.close().await.map_err(ApiError::internal)?;
            self.sftp.replace(&partial, path).await
        };
        let saved = save.await;
        if saved.is_err() {
            let _ = self.sftp.remove_file(&partial).await;
        }
        saved
    }

    /// The normal files in a folder with their sizes, or nothing if it isn't there.
    pub async fn sizes(&self, folder: &str) -> Vec<(String, u64)> {
        let Ok(found) = self.sftp.read_dir(folder).await else {
            return Vec::new();
        };
        found
            .filter(|entry| entry.file_type().is_file())
            .map(|entry| (entry.file_name(), entry.metadata().size.unwrap_or(0)))
            .collect()
    }

    /// The first part of a file, or nothing if it isn't there.
    pub async fn start_of(&self, path: &str, most: u64) -> Option<String> {
        let file = self.sftp.open(path).await.ok()?;
        let mut bytes = Vec::new();
        file.take(most).read_to_end(&mut bytes).await.ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Shortens a path for the activity log.
    pub fn target(&self, path: &str) -> String {
        format!("{path} of {}", self.service)
    }
}

/// Tidies a path, and only returns it if it's in one of these folders.
fn clean(path: &str, folders: &[String]) -> Option<String> {
    if !path.starts_with('/') || path.len() > 4000 || path.contains(char::is_control) {
        return None;
    }
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    if parts.iter().any(|part| matches!(*part, "." | "..")) {
        return None;
    }
    let path = format!("/{}", parts.join("/"));
    let inside = folders.iter().any(|folder| {
        path.strip_prefix(folder.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    });
    inside.then_some(path)
}

pub fn explain(error: Error) -> ApiError {
    match &error {
        Error::Status(status) => match status.status_code {
            SftpStatus::NoSuchFile => NOT_THERE,
            SftpStatus::PermissionDenied => {
                ApiError::Forbidden("The service itself isn't allowed to do this with its files.")
            }
            _ => ApiError::Docker(format!("That didn't work: {}", status.error_message)),
        },
        Error::Timeout => ApiError::Unavailable("The node took too long to answer."),
        _ => ApiError::internal(error),
    }
}

/// Makes text safe to use in an address or a header.
pub fn encode(text: &str) -> String {
    let encode = |byte| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => {
            char::from(byte).to_string()
        }
        _ => format!("%{byte:02X}"),
    };
    text.bytes().map(encode).collect()
}

/// Turns a general failure into a more helpful message.
fn explain_or(message: &'static str) -> impl Fn(Error) -> ApiError {
    move |error| match &error {
        Error::Status(status) if status.status_code == SftpStatus::Failure => {
            ApiError::Conflict(message)
        }
        _ => explain(error),
    }
}

#[derive(Deserialize)]
pub struct At {
    /// The full path in the service's container. Empty for the data folder.
    #[serde(default)]
    path: String,
}

#[derive(Serialize)]
pub struct Entry {
    name: String,
    /// folder, file, link or other.
    kind: &'static str,
    size: u64,
    /// Unix timestamp in seconds.
    modified: u32,
}

#[derive(Serialize)]
pub struct Folder {
    path: String,
    /// The folders whose contents are kept.
    folders: Vec<String>,
    entries: Vec<Entry>,
}

pub async fn list(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(at): Query<At>,
) -> Result<Json<Folder>, ApiError> {
    let files = Files::open(&state, id).await?;
    let path = if at.path.is_empty() {
        files.folders[0].clone()
    } else {
        files.check(&at.path)?
    };
    let found = files.sftp.read_dir(&path).await.map_err(explain)?;
    let mut entries: Vec<Entry> = found
        .map(|entry| Entry {
            name: entry.file_name(),
            kind: match entry.file_type() {
                FileType::Dir => "folder",
                FileType::File => "file",
                FileType::Symlink => "link",
                FileType::Other => "other",
            },
            size: entry.metadata().size.unwrap_or(0),
            modified: entry.metadata().mtime.unwrap_or(0),
        })
        .collect();
    entries.sort_by_cached_key(|entry| (entry.kind != "folder", entry.name.to_lowercase()));
    Ok(Json(Folder {
        path,
        folders: files.folders,
        entries,
    }))
}

#[derive(Serialize)]
pub struct Text {
    path: String,
    text: String,
}

pub async fn read(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(at): Query<At>,
) -> Result<Json<Text>, ApiError> {
    let files = Files::open(&state, id).await?;
    let path = files.check(&at.path)?;
    let about = files.sftp.metadata(&path).await.map_err(explain)?;
    if about.is_dir() {
        return Err(ApiError::Conflict("This is a folder."));
    }
    // Opening something else, such as a pipe, could wait forever.
    if !about.is_regular() {
        return Err(ApiError::Conflict("This isn't a normal file."));
    }
    const TOO_LARGE: ApiError =
        ApiError::Conflict("Only files up to 1 MB can be edited here. Download it instead.");
    if about.size.unwrap_or(0) > MOST_TEXT {
        return Err(TOO_LARGE);
    }
    let file = files.sftp.open(&path).await.map_err(explain)?;
    let mut bytes = Vec::new();
    // It can grow in the meantime.
    file.take(MOST_TEXT + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(ApiError::internal)?;
    if bytes.len() as u64 > MOST_TEXT {
        return Err(TOO_LARGE);
    }
    let text = String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
        .ok_or(ApiError::Conflict(
            "This isn't a text file. Download it instead.",
        ))?;
    Ok(Json(Text { path, text }))
}

#[derive(Deserialize)]
pub struct NewText {
    path: String,
    text: String,
}

/// Saves a text file, and makes it if there isn't one.
pub async fn write(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<NewText>,
) -> Result<StatusCode, ApiError> {
    if new.text.len() as u64 > MOST_TEXT {
        return Err(ApiError::Invalid(
            "Only files up to 1 MB can be edited here.",
        ));
    }
    let files = Files::open(&state, id).await?;
    let path = files.check_inside(&new.path)?;
    if let Ok(about) = files.sftp.metadata(&path).await
        && !about.is_regular()
    {
        return Err(ApiError::Conflict("This isn't a normal file."));
    }
    // Writing to the file that's there keeps its permissions.
    let flags = OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE;
    let opened = files.sftp.open_with_flags(&path, flags).await;
    let mut file = opened.map_err(explain)?;
    file.write_all(new.text.as_bytes())
        .await
        .map_err(ApiError::internal)?;
    file.close().await.map_err(ApiError::internal)?;
    log.write("Changed file", &files.target(&path)).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn make_folder(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(at): Json<At>,
) -> Result<StatusCode, ApiError> {
    let files = Files::open(&state, id).await?;
    let path = files.check_inside(&at.path)?;
    let made = files.sftp.create_dir(&path).await;
    made.map_err(explain_or("Something with this name already exists."))?;
    log.write("Added folder", &files.target(&path)).await;
    Ok(StatusCode::CREATED)
}

#[derive(Deserialize)]
pub struct Rename {
    from: String,
    to: String,
}

/// Renames or moves a file or folder.
pub async fn rename(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<Rename>,
) -> Result<StatusCode, ApiError> {
    let files = Files::open(&state, id).await?;
    let from = files.check_inside(&new.from)?;
    let to = files.check_inside(&new.to)?;
    if files.sftp.symlink_metadata(&to).await.is_ok() {
        return Err(ApiError::Conflict(
            "Something with this name already exists.",
        ));
    }
    let renamed = files.sftp.rename(&from, &to).await;
    renamed.map_err(explain_or("It can't be moved there."))?;
    let target = format!("{from} to {to} of {}", files.service);
    log.write("Renamed", &target).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes a file, or a folder with everything in it.
pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Query(at): Query<At>,
) -> Result<StatusCode, ApiError> {
    let files = Files::open(&state, id).await?;
    let path = files.check_inside(&at.path)?;
    let sftp = &files.sftp;
    // Links count as files, so what they lead to stays.
    let about = sftp.symlink_metadata(&path).await.map_err(explain)?;
    if !about.is_dir() {
        sftp.remove_file(&path).await.map_err(explain)?;
        log.write("Deleted", &files.target(&path)).await;
        return Ok(StatusCode::NO_CONTENT);
    }

    // SFTP only deletes empty folders. Parents come before what's in them here.
    let mut folders = vec![path.clone()];
    let mut next = 0;
    while let Some(folder) = folders.get(next).cloned() {
        next += 1;
        let mut inside = Vec::new();
        for entry in sftp.read_dir(&folder).await.map_err(explain)? {
            let path = format!("{folder}/{}", entry.file_name());
            if entry.file_type().is_dir() {
                folders.push(path);
            } else {
                inside.push(path);
            }
        }
        stream::iter(inside)
            .map(|path| sftp.remove_file(path))
            .buffer_unordered(16)
            .try_collect::<()>()
            .await
            .map_err(explain)?;
    }
    for folder in folders.into_iter().rev() {
        sftp.remove_dir(folder).await.map_err(explain)?;
    }
    log.write("Deleted", &files.target(&path)).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn download(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Query(at): Query<At>,
) -> Result<Response, ApiError> {
    let files = Files::open(&state, id).await?;
    let path = files.check(&at.path)?;
    let about = files.sftp.metadata(&path).await.map_err(explain)?;
    if !about.is_regular() {
        return Err(ApiError::Conflict("Only files can be downloaded."));
    }
    let file = files.sftp.open(&path).await.map_err(explain)?;
    log.write("Downloaded", &files.target(&path)).await;
    let name = path.rsplit('/').next().unwrap_or_default();
    // The connection has to stay open as long as the file is being read.
    let content = ReaderStream::with_capacity(file, 256 * 1024).map(move |chunk| {
        let _open = &files;
        chunk
    });
    let disposition = format!("attachment; filename*=UTF-8''{}", encode(name));
    let mut response = Body::from_stream(content).into_response();
    let headers = response.headers_mut();
    // Never shown as a page, because it could be anything.
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        disposition.parse().map_err(ApiError::internal)?,
    );
    Ok(response)
}

/// Saves the body as a file, and replaces the one that's there.
pub async fn upload(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Query(at): Query<At>,
    body: Body,
) -> Result<StatusCode, ApiError> {
    let files = Files::open(&state, id).await?;
    let path = files.check_inside(&at.path)?;
    if let Ok(about) = files.sftp.metadata(&path).await
        && !about.is_regular()
    {
        return Err(ApiError::Conflict(
            "A folder or something else with this name already exists.",
        ));
    }
    let mut body = StreamReader::new(body.into_data_stream().map_err(io::Error::other));
    files
        .save(&path, async |file| {
            tokio::io::copy_buf(&mut body, file)
                .await
                .map(drop)
                .map_err(|error| {
                    tracing::warn!(%error, "an upload failed");
                    ApiError::Invalid("The upload was cut short. Try again.")
                })
        })
        .await?;
    log.write("Uploaded", &files.target(&path)).await;
    Ok(StatusCode::CREATED)
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn paths_stay_in_the_data_folders() {
        let folders = ["/data".to_owned(), "/srv/world".to_owned()];
        for (path, expected) in [
            ("/data", "/data"),
            ("/data//plugins/", "/data/plugins"),
            ("/srv/world/a b.txt", "/srv/world/a b.txt"),
        ] {
            assert_eq!(clean(path, &folders).as_deref(), Some(expected));
        }
        for path in [
            "",
            "data",
            "/",
            "/etc/passwd",
            "/database",
            "/data/../etc",
            "/data/./a",
            "/data/a\nb",
        ] {
            assert_eq!(clean(path, &folders), None, "{path}");
        }
    }
}

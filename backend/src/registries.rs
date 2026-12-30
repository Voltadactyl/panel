//! Logins for registries with private Docker images.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use bollard::auth::DockerCredentials;
use reqwest::header::WWW_AUTHENTICATE;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{AppState, activity::Log, error::ApiError, secrets::Sealed};

const DOCKER_HUB: &str = "docker.io";
/// What Docker's own tools call Docker Hub.
const DOCKER_HUB_KEY: &str = "https://index.docker.io/v1/";

#[derive(sqlx::FromRow)]
pub struct Login {
    host: String,
    username: String,
    password: Sealed,
}

impl Login {
    fn credentials(&self) -> DockerCredentials {
        DockerCredentials {
            username: Some(self.username.clone()),
            password: Some(self.password.0.clone()),
            serveraddress: Some(self.key().into()),
            ..Default::default()
        }
    }

    fn key(&self) -> &str {
        if self.host == DOCKER_HUB {
            DOCKER_HUB_KEY
        } else {
            &self.host
        }
    }
}

/// The registry an image comes from.
fn host_of(image: &str) -> &str {
    match image.split_once('/') {
        Some((host, _)) if host.contains(['.', ':']) || host == "localhost" => clean(host),
        _ => DOCKER_HUB,
    }
}

/// Docker Hub has a few names.
fn clean(host: &str) -> &str {
    match host {
        "index.docker.io"
        | "registry-1.docker.io"
        | "hub.docker.com"
        | "registry.hub.docker.com" => DOCKER_HUB,
        host => host,
    }
}

async fn all(state: &AppState) -> Vec<Login> {
    let logins = sqlx::query_as("SELECT host, username, password FROM registries")
        .fetch_all(&state.db)
        .await;
    // Public images also work without them.
    logins.unwrap_or_else(|error| {
        tracing::error!(%error, "couldn't load the registries");
        Vec::new()
    })
}

/// How to log in to download an image, if the panel has a login for its registry.
pub async fn login(state: &AppState, image: &str) -> Option<DockerCredentials> {
    let host = host_of(image);
    let logins = all(state).await;
    logins
        .iter()
        .find(|login| login.host == host)
        .map(Login::credentials)
}

/// Every login, for builds that start from private images.
pub async fn logins(state: &AppState) -> HashMap<String, DockerCredentials> {
    let logins = all(state).await;
    logins
        .iter()
        .map(|login| {
            // The name that builds use for Docker Hub.
            let host = if login.host == DOCKER_HUB {
                "registry-1.docker.io"
            } else {
                &login.host
            };
            (host.to_owned(), login.credentials())
        })
        .collect()
}

/// Every login, as the file that Docker's own tools read.
pub async fn config(state: &AppState) -> String {
    let logins = all(state).await;
    let auths: HashMap<_, _> = logins
        .iter()
        .map(|login| {
            let auth = STANDARD.encode(format!("{}:{}", login.username, login.password.0));
            (login.key(), json!({ "auth": auth }))
        })
        .collect();
    json!({ "auths": auths }).to_string()
}

#[derive(Serialize, sqlx::FromRow)]
pub struct View {
    id: i64,
    host: String,
    username: String,
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<View>>, ApiError> {
    let registries = sqlx::query_as("SELECT id, host, username FROM registries ORDER BY host")
        .fetch_all(&state.db)
        .await?;
    Ok(Json(registries))
}

#[derive(Deserialize)]
pub struct NewRegistry {
    /// Docker Hub if left out.
    #[serde(default)]
    host: String,
    username: String,
    password: String,
}

/// Adds a login once it works, or changes the one that's already there.
pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Json(new): Json<NewRegistry>,
) -> Result<StatusCode, ApiError> {
    let host = new.host.trim().to_lowercase();
    let host = host.strip_prefix("https://").unwrap_or(&host);
    let host = match host.split('/').next().unwrap_or_default() {
        "" if new.host.trim().is_empty() => DOCKER_HUB,
        host => clean(host),
    };
    let host_ok = (1..=253).contains(&host.len())
        && host.contains(['.', ':'])
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b));
    if !host_ok {
        return Err(ApiError::Invalid("Enter a registry such as ghcr.io."));
    }
    let username = new.username.trim();
    let password = new.password.trim();
    if username.is_empty()
        || username.len() > 200
        || username.contains(|c: char| c == ':' || c.is_control())
        || password.is_empty()
        || password.len() > 10_000
        || password.contains(char::is_control)
    {
        return Err(ApiError::Invalid("Enter the username and access token."));
    }
    check(&state, host, username, password)
        .await
        .map_err(ApiError::Refused)?;
    sqlx::query(
        "INSERT INTO registries (host, username, password) VALUES ($1, $2, $3)
         ON CONFLICT (host) DO UPDATE SET username = $2, password = $3",
    )
    .bind(host)
    .bind(username)
    .bind(Sealed(password.to_owned()))
    .execute(&state.db)
    .await?;
    log.write("Added the login for registry", host).await;
    Ok(StatusCode::CREATED)
}

/// Logs in the way Docker does: the registry says where to get a token, unless it takes the
/// password itself.
async fn check(state: &AppState, host: &str, username: &str, password: &str) -> Result<(), String> {
    let server = if host == DOCKER_HUB {
        "registry-1.docker.io"
    } else {
        host
    };
    // Like Docker, which only trusts a registry without HTTPS on the server itself.
    let name = server.split(':').next().unwrap_or_default();
    let scheme = if matches!(name, "127.0.0.1" | "localhost") {
        "http"
    } else {
        "https"
    };
    let url = format!("{scheme}://{server}/v2/");
    let unreachable = |error: reqwest::Error| {
        tracing::warn!(%error, host, "couldn't reach a registry");
        format!("The panel can't reach {host}. Check the address.")
    };
    let answer = state.http.get(&url).send().await.map_err(unreachable)?;
    if answer.status().is_success() {
        return Err(format!("{host} doesn't ask for a login."));
    }
    let how = answer.headers().get(WWW_AUTHENTICATE);
    let how = how.and_then(|how| how.to_str().ok()).unwrap_or_default();
    let (kind, details) = how.split_once(' ').unwrap_or((how, ""));
    let request = if kind.eq_ignore_ascii_case("bearer") {
        let find = |name: &str| {
            let start = format!("{name}=\"");
            let (_, rest) = details.split_once(&start)?;
            rest.split('"').next()
        };
        let realm = find("realm").ok_or("The registry doesn't say how to log in.")?;
        let is_safe = realm.starts_with("https://") || scheme == "http";
        if !is_safe {
            return Err("The registry wants the password without encryption.".into());
        }
        let service = find("service").unwrap_or_default();
        let query = [("service", service), ("account", username)];
        state.http.get(realm).query(&query)
    } else if kind.eq_ignore_ascii_case("basic") {
        state.http.get(&url)
    } else {
        return Err(format!("{host} doesn't look like a Docker registry."));
    };
    let answer = request.basic_auth(username, Some(password)).send().await;
    let status = answer.map_err(unreachable)?.status();
    match status.as_u16() {
        200..300 => Ok(()),
        400..404 => Err(format!(
            "{host} doesn't accept this username and access token."
        )),
        code => Err(format!(
            "{host} answered with error {code}. Try again later."
        )),
    }
}

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let host: String = sqlx::query_scalar("DELETE FROM registries WHERE id = $1 RETURNING host")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("This registry no longer exists."))?;
    log.write("Removed the login for registry", &host).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::host_of;

    #[test]
    fn images_have_a_registry() {
        for (image, host) in [
            ("nginx", "docker.io"),
            ("owner/app:1", "docker.io"),
            ("index.docker.io/owner/app", "docker.io"),
            ("ghcr.io/owner/app:1", "ghcr.io"),
            ("localhost/app", "localhost"),
            ("127.0.0.1:5000/app", "127.0.0.1:5000"),
        ] {
            assert_eq!(host_of(image), host, "{image}");
        }
    }
}

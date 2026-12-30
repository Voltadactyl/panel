//! What Wings asks the panel. These are the paths and answers that Pterodactyl's own panel has.

use std::time::Duration;

use axum::{
    Json,
    extract::{FromRequestParts, Path, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::{
    AppState,
    activity::Log,
    auth::{bearer_token, token_hash},
    error::ApiError,
    secrets::Sealed,
    services, sftp, two_factor,
    wings::{new_uuid, user_uuid},
};

/// The node whose Wings asks something. It only gets to know about its own servers.
pub struct Asking {
    node: i64,
}

impl FromRequestParts<AppState> for Asking {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        const WRONG: ApiError = ApiError::Forbidden("This isn't the token of a node.");
        let (id, token) = bearer_token(&parts.headers)
            .and_then(|token| token.split_once('.'))
            .ok_or(WRONG)?;
        let found: Option<(i64, Sealed)> =
            sqlx::query_as("SELECT node_id, token FROM wings WHERE token_id = $1")
                .bind(id)
                .fetch_optional(&state.db)
                .await?;
        let (node, right) = found.ok_or(WRONG)?;
        // Hashed, so that how long this takes says nothing about the right one.
        if token_hash(token) != token_hash(&right) {
            return Err(WRONG);
        }
        Ok(Self { node })
    }
}

/// Every server of the node, which Wings loads when it starts.
pub async fn servers(
    State(state): State<AppState>,
    Asking { node }: Asking,
) -> Result<Json<Value>, ApiError> {
    let servers = services::for_wings(&state, node, None).await?;
    let count = servers.len();
    // Always on one page, also if it asks for less.
    Ok(Json(json!({
        "data": servers,
        "meta": {
            "current_page": 1, "from": 1, "last_page": 1,
            "per_page": count.max(1), "to": count, "total": count,
        },
    })))
}

pub async fn server(
    State(state): State<AppState>,
    Asking { node }: Asking,
    Path(server): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let mut found = services::for_wings(&state, node, Some(&server)).await?;
    found.pop().map(Json).ok_or(UNKNOWN)
}

const UNKNOWN: ApiError = ApiError::NotFound("This node has no such server.");

/// Wings just started, so what it was doing before is over.
pub async fn reset(
    State(state): State<AppState>,
    Asking { node }: Asking,
) -> Result<StatusCode, ApiError> {
    state.nodes.desk.give_up(node);
    // It may have made new keys. This request shows that it's still the same node.
    sqlx::query("UPDATE wings SET sftp_key = NULL WHERE node_id = $1")
        .bind(node)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM wings_logins WHERE node_id = $1")
        .bind(node)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn script(
    State(state): State<AppState>,
    Asking { node }: Asking,
    Path(server): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let egg = services::egg_for_wings(&state, node, &server).await?;
    let install = egg.ok_or(UNKNOWN)?.install.ok_or(ApiError::NotFound(
        "The egg of this server has no install script.",
    ))?;
    Ok(Json(json!({
        "container_image": install.image,
        "entrypoint": install.entrypoint,
        "script": install.script,
    })))
}

#[derive(Deserialize)]
pub struct Installed {
    successful: bool,
}

pub async fn installed(
    State(state): State<AppState>,
    Asking { node }: Asking,
    Path(server): Path<String>,
    Json(how): Json<Installed>,
) -> Result<StatusCode, ApiError> {
    if how.successful {
        // Saved here, so that it also counts if the panel restarted in the meantime.
        sqlx::query("UPDATE services SET installed = TRUE WHERE node_id = $1 AND container = $2")
            .bind(node)
            .bind(&server)
            .execute(&state.db)
            .await?;
    }
    let answer = match how.successful {
        true => Ok(None),
        false => Err("Wings couldn't install it. The install log may say more.".into()),
    };
    let about = format!("install {server}");
    state.nodes.desk.answer(node, &about, answer);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct BackedUp {
    successful: bool,
    #[serde(default)]
    size: i64,
}

pub async fn backed_up(
    State(state): State<AppState>,
    Asking { node }: Asking,
    Path(backup): Path<String>,
    Json(how): Json<BackedUp>,
) -> StatusCode {
    let answer = match how.successful {
        true => Ok(Some(how.size)),
        false => Err("Wings couldn't make the backup. Its own log on the node says why.".into()),
    };
    let about = format!("backup {backup}");
    state.nodes.desk.answer(node, &about, answer);
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
pub struct Restored {
    successful: bool,
}

pub async fn restored(
    State(state): State<AppState>,
    Asking { node }: Asking,
    Path(backup): Path<String>,
    Json(how): Json<Restored>,
) -> StatusCode {
    let answer = match how.successful {
        true => Ok(None),
        false => Err("Wings couldn't put it back. Its own log on the node says why.".into()),
    };
    let about = format!("restore {backup}");
    state.nodes.desk.answer(node, &about, answer);
    StatusCode::NO_CONTENT
}

/// Things that Wings reports and the panel doesn't use.
pub async fn ignore(_: Asking) -> StatusCode {
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
pub struct Login {
    #[serde(rename = "type", default)]
    kind: String,
    username: String,
    #[serde(default)]
    password: String,
}

/// Checks someone who logs in to the SFTP server that Wings has.
pub async fn sftp(
    State(state): State<AppState>,
    Asking { node }: Asking,
    Json(login): Json<Login>,
) -> Result<Response, ApiError> {
    const WRONG: ApiError = ApiError::Forbidden("The username or password is wrong.");
    if login.kind != "password" && !login.kind.is_empty() {
        return Err(WRONG);
    }
    if let Some(server) = state.nodes.desk.redeem(&login.password) {
        // Another one each time, because Calagopus Wings limits the connections of each account.
        return Ok(let_in(&new_uuid()?, &server));
    }
    let short = login.username.rsplit_once('.').map(|(_, short)| short);
    let found = match short {
        Some(short) => services::by_short(&state, node, short).await?,
        None => None,
    };
    let service = found.as_ref().map(|(id, ..)| *id);
    let known = sftp::check(&state, &login.username, service, &login.password).await;
    let ((service, name, server), known) = match found.zip(known) {
        // Wings can't ask for the code.
        Some(both) if !two_factor::is_on(&state.db, both.1.user).await? => both,
        _ => {
            // Slows down guessing passwords.
            sleep(Duration::from_secs(2)).await;
            return Err(WRONG);
        }
    };
    sqlx::query(
        "INSERT INTO wings_logins (node_id, server, service_id, user_id, password_check)
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
    )
    .bind(node)
    .bind(&server)
    .bind(service)
    .bind(known.user)
    .bind(token_hash(&known.password_hash))
    .execute(&state.db)
    .await?;
    Log::of(&state, &known.username)
        .on(service)
        .write("Opened SFTP for", &name)
        .await;
    Ok(let_in(&user_uuid(known.user), &server))
}

fn let_in(user: &str, server: &str) -> Response {
    Json(json!({
        "user": user,
        "server": server,
        "permissions": [
            "file.read", "file.read-content", "file.create", "file.update", "file.delete",
            "file.archive", "file.sftp",
        ],
    }))
    .into_response()
}

/// Closes the SFTP connections on Wings of people who lost access or have a new password.
pub async fn check_logins(state: &AppState) -> Result<(), ApiError> {
    let logins: Vec<(i64, String, i64, i64, Vec<u8>)> = sqlx::query_as(
        "SELECT node_id, server, service_id, user_id, password_check FROM wings_logins",
    )
    .fetch_all(&state.db)
    .await?;
    for (node, server, service, user, check) in logins {
        let password: Option<String> =
            sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
                .bind(user)
                .fetch_optional(&state.db)
                .await?;
        let same = password.is_some_and(|password| token_hash(&password) == check);
        if same
            && crate::members::still_may(&state.db, user, service, "files").await
            && !two_factor::is_on(&state.db, user).await?
        {
            continue;
        }
        let Ok(wings) = state.nodes.wings(node) else {
            continue;
        };
        match wings.shut_out(&server, user).await {
            Ok(()) => {
                sqlx::query(
                    "DELETE FROM wings_logins WHERE node_id = $1 AND server = $2 AND user_id = $3
                                                AND password_check = $4",
                )
                .bind(node)
                .bind(&server)
                .bind(user)
                .bind(&check)
                .execute(&state.db)
                .await?;
            }
            Err(problem) => tracing::warn!(?problem, node, "couldn't close SFTP connections"),
        }
    }
    Ok(())
}

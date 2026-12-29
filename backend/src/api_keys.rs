//! Lets other programs use the panel. A key can do what its account can with services and
//! nodes, but it can't touch accounts, settings or other keys.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::{
    AppState,
    activity::Log,
    auth::{CurrentUser, random_hex, token_hash},
    error::ApiError,
};

/// Tells keys apart from session tokens.
pub const PREFIX: &str = "volta_";

/// The key a request was made with.
#[derive(Clone)]
pub struct UsedKey {
    pub name: String,
    pub read_only: bool,
}

/// The account that a key belongs to.
pub async fn find_user(db: &PgPool, token: &str) -> Result<Option<CurrentUser>, sqlx::Error> {
    let hash = token_hash(token);
    let key: Option<(i64, String, bool)> =
        sqlx::query_as("SELECT user_id, name, read_only FROM api_keys WHERE token_hash = $1")
            .bind(&hash)
            .fetch_optional(db)
            .await?;
    let Some((user, name, read_only)) = key else {
        return Ok(None);
    };
    sqlx::query(
        "UPDATE api_keys SET last_used_at = now()
         WHERE token_hash = $1 AND coalesce(last_used_at < now() - interval '1 minute', true)",
    )
    .bind(&hash)
    .execute(db)
    .await?;
    let user: Option<CurrentUser> = sqlx::query_as(
        "SELECT id, username, first_name, last_name, email, email_confirmed, must_confirm_email,
                is_admin
         FROM users WHERE id = $1",
    )
    .bind(user)
    .fetch_optional(db)
    .await?;
    Ok(user.map(|user| CurrentUser {
        key: Some(UsedKey { name, read_only }),
        ..user
    }))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct ApiKey {
    id: i64,
    name: String,
    read_only: bool,
    /// Unix timestamps in seconds.
    created_at: i64,
    last_used_at: Option<i64>,
}

pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<ApiKey>>, ApiError> {
    let keys = sqlx::query_as(
        "SELECT id, name, read_only, extract(epoch FROM created_at)::bigint AS created_at,
                extract(epoch FROM last_used_at)::bigint AS last_used_at
         FROM api_keys WHERE user_id = $1 ORDER BY id",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(keys))
}

#[derive(Deserialize)]
pub struct NewKey {
    name: String,
    #[serde(default)]
    read_only: bool,
}

#[derive(Serialize)]
pub struct Created {
    /// Can't be shown again.
    key: String,
}

pub async fn create(
    State(state): State<AppState>,
    log: Log,
    user: CurrentUser,
    Json(new): Json<NewKey>,
) -> Result<(StatusCode, Json<Created>), ApiError> {
    let name = new.name.trim();
    if !(1..=60).contains(&name.chars().count()) || name.contains(char::is_control) {
        return Err(ApiError::Invalid("Use 1 to 60 characters for the name."));
    }
    let key = format!("{PREFIX}{}", random_hex(32)?);
    sqlx::query(
        "INSERT INTO api_keys (user_id, name, token_hash, read_only) VALUES ($1, $2, $3, $4)",
    )
    .bind(user.id)
    .bind(name)
    .bind(token_hash(&key))
    .bind(new.read_only)
    .execute(&state.db)
    .await?;
    log.write("Added API key", name).await;
    Ok((StatusCode::CREATED, Json(Created { key })))
}

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let name: Option<String> =
        sqlx::query_scalar("DELETE FROM api_keys WHERE id = $1 AND user_id = $2 RETURNING name")
            .bind(id)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let name = name.ok_or(ApiError::NotFound("This API key no longer exists."))?;
    log.write("Removed API key", &name).await;
    Ok(StatusCode::NO_CONTENT)
}

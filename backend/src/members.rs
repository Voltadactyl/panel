//! Which accounts can use a service without being an admin, and for what.

use axum::{
    Json,
    extract::{Path, RawPathParams, Request, State},
    http::StatusCode,
    middleware::Next,
    response::Response,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::{AppState, activity::Log, auth::CurrentUser, error::ApiError};

/// What an admin can let someone do with a service.
pub const PERMISSIONS: [&str; 8] = [
    "console",
    "power",
    "files",
    "software",
    "backups",
    "schedules",
    "databases",
    "activity",
];

/// What everyone who was added to a service can do.
pub const SEE: &str = "";

const NO_ACCESS: ApiError = ApiError::Forbidden("You don't have access to this.");

/// What an account may do with a service, or nothing if it can't even see it.
pub async fn permissions(
    db: &PgPool,
    user: &CurrentUser,
    service: i64,
) -> Result<Option<Vec<String>>, sqlx::Error> {
    if user.is_admin {
        return Ok(Some(PERMISSIONS.map(String::from).into()));
    }
    sqlx::query_scalar("SELECT permissions FROM members WHERE service_id = $1 AND user_id = $2")
        .bind(service)
        .bind(user.id)
        .fetch_optional(db)
        .await
}

/// Fails if an account may not do this with a service.
pub async fn check(
    db: &PgPool,
    user: &CurrentUser,
    service: i64,
    need: &str,
) -> Result<(), ApiError> {
    match permissions(db, user, service).await? {
        Some(may) if need == SEE || may.iter().any(|one| one == need) => Ok(()),
        _ => Err(NO_ACCESS),
    }
}

/// Whether an account that stays connected still has access. The checks before each request
/// don't cover those.
pub async fn still_may(db: &PgPool, user: i64, service: i64, need: &str) -> bool {
    sqlx::query_scalar(
        "SELECT NOT must_confirm_email AND (is_admin OR EXISTS (
            SELECT 1 FROM members
            WHERE user_id = users.id AND service_id = $2 AND $3 = ANY (permissions)))
         FROM users WHERE id = $1",
    )
    .bind(user)
    .bind(service)
    .bind(need)
    .fetch_optional(db)
    .await
    .is_ok_and(|may| may == Some(true))
}

/// Like [`still_may`], for the account of a session that has to be valid too.
pub async fn session_may(db: &PgPool, session: &[u8], service: i64, need: &str) -> bool {
    let user: Result<Option<i64>, _> = sqlx::query_scalar(
        "SELECT user_id FROM sessions WHERE token_hash = $1 AND expires_at > now()",
    )
    .bind(session)
    .fetch_optional(db)
    .await;
    match user {
        Ok(Some(user)) => still_may(db, user, service, need).await,
        _ => false,
    }
}

/// Lets a request about a service through if the account may do this with it. Runs after
/// [`crate::auth::require_login`].
pub async fn require(
    State((state, need)): State<(AppState, &'static str)>,
    user: CurrentUser,
    params: RawPathParams,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if !user.is_admin {
        let id = params.iter().find(|(name, _)| *name == "id");
        let id = id.and_then(|(_, id)| id.parse().ok()).ok_or(NO_ACCESS)?;
        check(&state.db, &user, id, need).await?;
    }
    Ok(next.run(request).await)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Member {
    user_id: i64,
    username: String,
    first_name: String,
    last_name: String,
    permissions: Vec<String>,
    /// Changes with their profile picture. Nothing if they have none.
    picture: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Member>>, ApiError> {
    let members = sqlx::query_as(
        "SELECT user_id, username, first_name, last_name, permissions,
                (SELECT version FROM pictures WHERE user_id = users.id) AS picture
         FROM members JOIN users ON users.id = user_id
         WHERE service_id = $1 ORDER BY username",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(members))
}

#[derive(Deserialize)]
pub struct NewMember {
    /// A username or an email address.
    username: String,
    permissions: Vec<String>,
}

async fn service_name(db: &PgPool, id: i64) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT name FROM services WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound("This service no longer exists."))
}

/// Adds someone to a service, or changes what they can do with it.
pub async fn set(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<NewMember>,
) -> Result<StatusCode, ApiError> {
    let known = |one: &String| PERMISSIONS.contains(&one.as_str());
    if !new.permissions.iter().all(known) {
        return Err(ApiError::Invalid("This permission doesn't exist."));
    }
    // Leaves out duplicates.
    let permissions: Vec<&str> = PERMISSIONS
        .into_iter()
        .filter(|one| new.permissions.iter().any(|asked| asked == one))
        .collect();
    let service = service_name(&state.db, id).await?;
    let found: Option<(i64, String, bool)> = sqlx::query_as(
        "SELECT id, username, is_admin FROM users WHERE username = $1 OR email = $1",
    )
    .bind(new.username.trim().to_lowercase())
    .fetch_optional(&state.db)
    .await?;
    let (user, username, is_admin) = found.ok_or(ApiError::Invalid(
        "There's no account with this username or email. Add it under Admin first.",
    ))?;
    if is_admin {
        return Err(ApiError::Conflict("Admins can already use every service."));
    }
    sqlx::query(
        "INSERT INTO members (service_id, user_id, permissions) VALUES ($1, $2, $3)
         ON CONFLICT (service_id, user_id) DO UPDATE SET permissions = $3",
    )
    .bind(id)
    .bind(user)
    .bind(permissions)
    .execute(&state.db)
    .await?;
    log.write("Set the access of", &format!("{username} to {service}"))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path((id, user)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    let service = service_name(&state.db, id).await?;
    let username: Option<String> = sqlx::query_scalar(
        "DELETE FROM members USING users
         WHERE service_id = $1 AND user_id = $2 AND users.id = user_id RETURNING username",
    )
    .bind(id)
    .bind(user)
    .fetch_optional(&state.db)
    .await?;
    let username = username.ok_or(ApiError::NotFound("This person no longer has access."))?;
    log.write("Removed the access of", &format!("{username} to {service}"))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

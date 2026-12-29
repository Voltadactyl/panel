use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sqlx::{PgExecutor, PgPool, PgTransaction};

use crate::{
    AppState,
    auth::{self, CurrentUser, NewSession},
    error::ApiError,
};

#[derive(Serialize, sqlx::FromRow)]
pub struct User {
    pub id: i64,
    pub username: String,
    is_admin: bool,
    /// Unix timestamp in seconds.
    created_at: i64,
}

#[derive(Deserialize)]
pub struct NewUser {
    username: String,
    password: String,
    #[serde(default)]
    is_admin: bool,
}

#[derive(Deserialize)]
pub struct Role {
    is_admin: bool,
}

impl NewUser {
    fn validate(&self) -> Result<(), ApiError> {
        let username_ok = (3..=32).contains(&self.username.len())
            && self
                .username
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
        if !username_ok {
            return Err(ApiError::Invalid(
                "Use 3 to 32 lowercase letters, numbers, hyphens or underscores for the username.",
            ));
        }
        if self.password.chars().count() < 12 {
            return Err(ApiError::Invalid(
                "Use at least 12 characters for the password.",
            ));
        }
        if self.password.len() > auth::MAX_PASSWORD_BYTES {
            return Err(ApiError::Invalid("This password is too long."));
        }
        Ok(())
    }
}

async fn insert(
    db: impl PgExecutor<'_>,
    username: &str,
    password_hash: &str,
    is_admin: bool,
) -> Result<User, ApiError> {
    sqlx::query_as(
        "INSERT INTO users (username, password_hash, is_admin) VALUES ($1, $2, $3)
         RETURNING id, username, is_admin, extract(epoch FROM created_at)::bigint AS created_at",
    )
    .bind(username)
    .bind(password_hash)
    .bind(is_admin)
    .fetch_one(db)
    .await
    .map_err(|error| ApiError::unique(error, "This username is already taken."))
}

/// Makes other changes to accounts wait until this transaction ends.
async fn lock(tx: &mut PgTransaction<'_>) -> Result<(), sqlx::Error> {
    sqlx::query("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Whether the panel still needs its first account.
pub async fn setup_required(db: impl PgExecutor<'_>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM users)")
        .fetch_one(db)
        .await
}

/// Creates the first account, which is always an admin. Closed as soon as any account exists.
pub async fn setup(
    State(state): State<AppState>,
    Json(new): Json<NewUser>,
) -> Result<(StatusCode, Json<NewSession>), ApiError> {
    const DONE: ApiError = ApiError::Conflict("The first account already exists. Log in instead.");

    new.validate()?;
    if !setup_required(&state.db).await? {
        return Err(DONE);
    }
    let hash = state.passwords.hash(new.password).await?;

    // The lock stops two simultaneous requests from both creating a first account.
    let mut tx = state.db.begin().await?;
    lock(&mut tx).await?;
    if !setup_required(&mut *tx).await? {
        return Err(DONE);
    }
    let user = insert(&mut *tx, &new.username, &hash, true).await?;
    tx.commit().await?;

    let session = auth::start_session(&state.db, user.id).await?;
    Ok((StatusCode::CREATED, Json(session)))
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<User>>, ApiError> {
    let users = sqlx::query_as(
        "SELECT id, username, is_admin, extract(epoch FROM created_at)::bigint AS created_at
         FROM users ORDER BY username",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(users))
}

pub async fn create(
    State(state): State<AppState>,
    Json(new): Json<NewUser>,
) -> Result<(StatusCode, Json<User>), ApiError> {
    new.validate()?;
    let hash = state.passwords.hash(new.password).await?;
    let user = insert(&state.db, &new.username, &hash, new.is_admin).await?;
    Ok((StatusCode::CREATED, Json(user)))
}

/// Locks the accounts for a change by `admin` to another account.
///
/// Admins can't change themselves and are checked again under the lock, so there is always
/// at least one admin left, even when two admins remove each other at the same time.
async fn begin_change(
    db: &PgPool,
    admin: &CurrentUser,
    target: i64,
) -> Result<PgTransaction<'static>, ApiError> {
    if target == admin.id {
        return Err(ApiError::Conflict("You can't change your own account."));
    }
    let mut tx = db.begin().await?;
    lock(&mut tx).await?;
    let still_admin: Option<bool> = sqlx::query_scalar("SELECT is_admin FROM users WHERE id = $1")
        .bind(admin.id)
        .fetch_optional(&mut *tx)
        .await?;
    if still_admin != Some(true) {
        return Err(ApiError::Forbidden("Only admins can do this."));
    }
    Ok(tx)
}

pub async fn set_role(
    State(state): State<AppState>,
    admin: CurrentUser,
    Path(id): Path<i64>,
    Json(role): Json<Role>,
) -> Result<StatusCode, ApiError> {
    let mut tx = begin_change(&state.db, &admin, id).await?;
    let result = sqlx::query("UPDATE users SET is_admin = $1 WHERE id = $2")
        .bind(role.is_admin)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    finish_change(tx, result.rows_affected()).await
}

pub async fn remove(
    State(state): State<AppState>,
    admin: CurrentUser,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let mut tx = begin_change(&state.db, &admin, id).await?;
    let result = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    finish_change(tx, result.rows_affected()).await
}

async fn finish_change(tx: PgTransaction<'_>, changed: u64) -> Result<StatusCode, ApiError> {
    tx.commit().await?;
    if changed == 0 {
        return Err(ApiError::NotFound("This account no longer exists."));
    }
    Ok(StatusCode::NO_CONTENT)
}

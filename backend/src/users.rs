use std::mem::take;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgExecutor, PgPool, PgTransaction};

use crate::{
    AppState, account,
    activity::Log,
    auth::{self, CurrentUser, NewSession},
    captcha,
    error::ApiError,
    mail,
};

const COLUMNS: &str = "id, username, first_name, last_name, email, email_confirmed, is_admin, \
     EXISTS (SELECT 1 FROM two_factor WHERE user_id = users.id AND enabled) AS two_factor, \
     (SELECT version FROM pictures WHERE user_id = users.id) AS picture, \
     extract(epoch FROM created_at)::bigint AS created_at";

#[derive(Serialize, sqlx::FromRow)]
pub struct User {
    pub id: i64,
    pub username: String,
    first_name: String,
    last_name: String,
    email: Option<String>,
    email_confirmed: bool,
    is_admin: bool,
    two_factor: bool,
    /// Changes with their profile picture. Nothing if they have none.
    picture: Option<String>,
    /// Unix timestamp in seconds.
    created_at: i64,
}

#[derive(Deserialize)]
pub struct NewUser {
    first_name: String,
    last_name: String,
    email: String,
    username: String,
    password: String,
    /// Only used when an admin adds the account.
    #[serde(default)]
    is_admin: bool,
    /// Only used when a visitor signs up.
    captcha: Option<String>,
}

#[derive(Deserialize)]
pub struct Role {
    is_admin: bool,
}

/// Trims a name and checks that it's usable.
pub fn clean_name(name: &str, missing: &'static str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ApiError::Invalid(missing));
    }
    if name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err(ApiError::Invalid("Use at most 60 characters for a name."));
    }
    Ok(name.into())
}

pub fn validate_password(password: &str) -> Result<(), ApiError> {
    if password.chars().count() < 12 {
        return Err(ApiError::Invalid(
            "Use at least 12 characters for the password.",
        ));
    }
    if password.len() > auth::MAX_PASSWORD_BYTES {
        return Err(ApiError::Invalid("This password is too long."));
    }
    Ok(())
}

impl NewUser {
    /// Checks every field and tidies the names and email.
    fn validate(mut self) -> Result<Self, ApiError> {
        self.first_name = clean_name(&self.first_name, "Enter a first name.")?;
        self.last_name = clean_name(&self.last_name, "Enter a last name.")?;
        self.email = mail::normalize_email(&self.email)?;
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
        validate_password(&self.password)?;
        Ok(self)
    }
}

async fn insert(
    db: impl PgExecutor<'_>,
    new: &NewUser,
    password_hash: &str,
    is_admin: bool,
    must_confirm_email: bool,
) -> Result<User, ApiError> {
    sqlx::query_as(AssertSqlSafe(format!(
        "INSERT INTO users (username, first_name, last_name, email, password_hash, is_admin,
                            must_confirm_email)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {COLUMNS}"
    )))
    .bind(&new.username)
    .bind(&new.first_name)
    .bind(&new.last_name)
    .bind(&new.email)
    .bind(password_hash)
    .bind(is_admin)
    .bind(must_confirm_email)
    .fetch_one(db)
    .await
    .map_err(|error| ApiError::unique(error, "This username or email address is already used."))
}

/// The username of an account.
pub async fn name(db: &PgPool, id: i64) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT username FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound("This account no longer exists."))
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

    let mut new = new.validate()?;
    if !setup_required(&state.db).await? {
        return Err(DONE);
    }
    let hash = state.passwords.hash(take(&mut new.password)).await?;

    // The lock stops two simultaneous requests from both creating a first account.
    let mut tx = state.db.begin().await?;
    lock(&mut tx).await?;
    if !setup_required(&mut *tx).await? {
        return Err(DONE);
    }
    let user = insert(&mut *tx, &new, &hash, true, false).await?;
    tx.commit().await?;

    Log::of(&state, &user.username)
        .write("Set up the panel", "")
        .await;
    let session = auth::start_session(&state.db, user.id).await?;
    Ok((StatusCode::CREATED, Json(session)))
}

/// Creates an account for a visitor. It can't be used until its email is confirmed.
pub async fn sign_up(
    State(state): State<AppState>,
    Json(new): Json<NewUser>,
) -> Result<(StatusCode, Json<NewSession>), ApiError> {
    if !mail::availability(&state.db).await?.signup {
        return Err(ApiError::Forbidden("Sign-up is closed on this panel."));
    }
    let mut new = new.validate()?;
    captcha::check(&state, new.captcha.as_deref()).await?;

    // Keeps a bot from filling the panel with accounts or using it to send spam.
    let recent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM users
         WHERE must_confirm_email AND created_at > now() - interval '1 hour'",
    )
    .fetch_one(&state.db)
    .await?;
    if recent >= 20 {
        return Err(ApiError::TooMany(
            "Too many people are signing up right now. Try again in an hour.",
        ));
    }

    let hash = state.passwords.hash(take(&mut new.password)).await?;
    let user = insert(&state.db, &new, &hash, false, true).await?;
    // The account exists either way. If this fails, the next page offers to send it again.
    if let Err(error) = account::send_code(&state.db, user.id, &new.email).await {
        tracing::warn!(?error, "couldn't send the sign-up code");
    }
    Log::of(&state, &user.username).write("Signed up", "").await;
    let session = auth::start_session(&state.db, user.id).await?;
    Ok((StatusCode::CREATED, Json(session)))
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<User>>, ApiError> {
    let users = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM users ORDER BY username"
    )))
    .fetch_all(&state.db)
    .await?;
    Ok(Json(users))
}

/// Adds an account as an admin. Its email has to be confirmed if the panel can send email.
pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Json(new): Json<NewUser>,
) -> Result<(StatusCode, Json<User>), ApiError> {
    let mut new = new.validate()?;
    let must_confirm = mail::availability(&state.db).await?.email;
    let hash = state.passwords.hash(take(&mut new.password)).await?;
    let user = insert(&state.db, &new, &hash, new.is_admin, must_confirm).await?;
    log.write("Added account", &user.username).await;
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
    log: Log,
    admin: CurrentUser,
    Path(id): Path<i64>,
    Json(role): Json<Role>,
) -> Result<StatusCode, ApiError> {
    let mut tx = begin_change(&state.db, &admin, id).await?;
    let name =
        sqlx::query_scalar("UPDATE users SET is_admin = $1 WHERE id = $2 RETURNING username")
            .bind(role.is_admin)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let name = finish_change(tx, name).await?;
    let action = if role.is_admin {
        "Made admin"
    } else {
        "Made member"
    };
    log.write(action, &name).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    admin: CurrentUser,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let mut tx = begin_change(&state.db, &admin, id).await?;
    let name = sqlx::query_scalar("DELETE FROM users WHERE id = $1 RETURNING username")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let name = finish_change(tx, name).await?;
    log.write("Removed account", &name).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Saves a change to the account with this name, if there was one.
async fn finish_change(tx: PgTransaction<'_>, name: Option<String>) -> Result<String, ApiError> {
    tx.commit().await?;
    name.ok_or(ApiError::NotFound("This account no longer exists."))
}

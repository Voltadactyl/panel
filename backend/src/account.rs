//! What people can change about their own account.

use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::{
    AppState,
    activity::Log,
    auth::{self, CurrentUser, Token},
    error::ApiError,
    mail, users,
};

const EMAIL_TAKEN: &str = "Another account already uses this email address.";

#[derive(Deserialize)]
pub struct Profile {
    first_name: String,
    last_name: String,
}

pub async fn set_profile(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(profile): Json<Profile>,
) -> Result<StatusCode, ApiError> {
    let first_name = users::clean_name(&profile.first_name, "Enter a first name.")?;
    let last_name = users::clean_name(&profile.last_name, "Enter a last name.")?;
    sqlx::query("UPDATE users SET first_name = $1, last_name = $2 WHERE id = $3")
        .bind(first_name)
        .bind(last_name)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn check_password(
    state: &AppState,
    user: &CurrentUser,
    password: String,
) -> Result<(), ApiError> {
    let hash = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
    if state.passwords.verify(password, hash).await? {
        Ok(())
    } else {
        Err(ApiError::Invalid("Your current password is wrong."))
    }
}

#[derive(Deserialize)]
pub struct PasswordChange {
    current_password: String,
    new_password: String,
}

/// Changes the password and ends every other session of this account.
pub async fn set_password(
    State(state): State<AppState>,
    log: Log,
    user: CurrentUser,
    token: Token,
    Json(change): Json<PasswordChange>,
) -> Result<StatusCode, ApiError> {
    users::validate_password(&change.new_password)?;
    check_password(&state, &user, change.current_password).await?;
    let hash = state.passwords.hash(change.new_password).await?;

    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE users SET password_hash = $1 WHERE id = $2")
        .bind(hash)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2")
        .bind(user.id)
        .bind(auth::token_hash(&token.0))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    log.write("Changed their password", "").await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct EmailChange {
    email: String,
    current_password: String,
}

/// Changes the email address. When the panel can send email, the new address only takes
/// effect once it's confirmed.
pub async fn set_email(
    State(state): State<AppState>,
    log: Log,
    user: CurrentUser,
    Json(change): Json<EmailChange>,
) -> Result<StatusCode, ApiError> {
    let email = mail::normalize_email(&change.email)?;
    check_password(&state, &user, change.current_password).await?;
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE email = $1 AND id <> $2)")
            .bind(&email)
            .bind(user.id)
            .fetch_one(&state.db)
            .await?;
    if taken {
        return Err(ApiError::Conflict(EMAIL_TAKEN));
    }

    if mail::availability(&state.db).await?.email {
        send_code(&state.db, user.id, &email).await?;
    } else {
        sqlx::query(
            "UPDATE users SET email = $1, email_confirmed = email_confirmed AND email = $1
             WHERE id = $2",
        )
        .bind(email)
        .bind(user.id)
        .execute(&state.db)
        .await
        .map_err(|error| ApiError::unique(error, EMAIL_TAKEN))?;
    }
    log.write("Changed their email address", "").await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Confirmation {
    /// The address being confirmed.
    email: Option<String>,
    /// Whether a code was sent that still works.
    code_sent: bool,
}

pub async fn confirmation(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Confirmation>, ApiError> {
    let confirmation = sqlx::query_as(
        "SELECT coalesce(email_codes.email, users.email) AS email,
                coalesce(expires_at > now() AND attempts < 5, false) AS code_sent
         FROM users LEFT JOIN email_codes ON user_id = users.id
         WHERE users.id = $1",
    )
    .bind(user.id)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(confirmation))
}

pub async fn resend_code(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<StatusCode, ApiError> {
    let Json(confirmation) = confirmation(State(state.clone()), user.clone()).await?;
    let email = confirmation
        .email
        .ok_or(ApiError::Conflict("Add an email address first."))?;
    send_code(&state.db, user.id, &email).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn code_hash(code: &str) -> Vec<u8> {
    Sha256::digest(code.as_bytes()).to_vec()
}

/// Emails an 8-digit code that works for 15 minutes, at most once a minute per account.
pub async fn send_code(db: &PgPool, user_id: i64, email: &str) -> Result<(), ApiError> {
    let number = getrandom::u64().map_err(ApiError::internal)? % 100_000_000;
    let code = format!("{number:08}");

    let saved = sqlx::query(
        "INSERT INTO email_codes (user_id, email, code_hash, expires_at)
         VALUES ($1, $2, $3, now() + interval '15 minutes')
         ON CONFLICT (user_id) DO UPDATE
         SET email = excluded.email, code_hash = excluded.code_hash, attempts = 0,
             sent_at = now(), expires_at = excluded.expires_at
         WHERE email_codes.sent_at < now() - interval '1 minute'",
    )
    .bind(user_id)
    .bind(email)
    .bind(code_hash(&code))
    .execute(db)
    .await?;
    if saved.rows_affected() == 0 {
        return Err(ApiError::TooMany(
            "Wait a minute before asking for another code.",
        ));
    }

    let body = format!(
        "Your Voltadactyl confirmation code is {code}\n\n\
         It works for 15 minutes. If you didn't ask for this, you can ignore this email.\n"
    );
    let sent = mail::send(db, email, "Confirm your email address", body).await;
    if sent.is_err() {
        // Nobody received this code, so allow another try right away.
        sqlx::query(
            "UPDATE email_codes SET expires_at = now(), sent_at = '-infinity' WHERE user_id = $1",
        )
        .bind(user_id)
        .execute(db)
        .await?;
    }
    sent
}

#[derive(Deserialize)]
pub struct Code {
    code: String,
}

pub async fn confirm(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(code): Json<Code>,
) -> Result<StatusCode, ApiError> {
    // Counting the attempt first means parallel guesses can't get around the limit.
    let pending: Option<(String, Vec<u8>)> = sqlx::query_as(
        "UPDATE email_codes SET attempts = attempts + 1
         WHERE user_id = $1 AND expires_at > now() AND attempts < 5
         RETURNING email, code_hash",
    )
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?;
    let (email, hash) = pending.ok_or(ApiError::Invalid(
        "This code no longer works. Send a new one.",
    ))?;
    if code_hash(code.code.trim()) != hash {
        return Err(ApiError::Invalid("That code isn't right."));
    }

    let mut tx = state.db.begin().await?;
    // The hash is checked again in case a newer code replaced this one.
    let used = sqlx::query("DELETE FROM email_codes WHERE user_id = $1 AND code_hash = $2")
        .bind(user.id)
        .bind(hash)
        .execute(&mut *tx)
        .await?;
    if used.rows_affected() == 0 {
        return Err(ApiError::Invalid(
            "This code no longer works. Send a new one.",
        ));
    }
    sqlx::query(
        "UPDATE users SET email = $1, email_confirmed = true, must_confirm_email = false
         WHERE id = $2",
    )
    .bind(email)
    .bind(user.id)
    .execute(&mut *tx)
    .await
    .map_err(|error| ApiError::unique(error, EMAIL_TAKEN))?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

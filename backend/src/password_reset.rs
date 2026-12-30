//! Lets people who forgot their password choose a new one, with a code from an email or an admin.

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
    auth::{Passwords, random_hex, token_hash},
    captcha,
    error::ApiError,
    mail, users,
};

const WRONG: ApiError =
    ApiError::Invalid("That code isn't right, or it no longer works. You can ask for a new one.");

/// Saves a new code of 8 digits that works for this many minutes. Returns nothing if the last one
/// was made less than a minute ago, unless it doesn't matter.
async fn new_code(
    db: &PgPool,
    user: i64,
    minutes: i32,
    always: bool,
) -> Result<Option<String>, ApiError> {
    let number = getrandom::u64().map_err(ApiError::internal)? % 100_000_000;
    let code = format!("{number:08}");
    let saved = sqlx::query(
        "INSERT INTO password_codes (user_id, code_hash, expires_at)
         VALUES ($1, $2, now() + make_interval(mins => $3))
         ON CONFLICT (user_id) DO UPDATE
         SET code_hash = excluded.code_hash, attempts = 0, sent_at = now(),
             expires_at = excluded.expires_at
         WHERE $4 OR password_codes.sent_at < now() - interval '1 minute'",
    )
    .bind(user)
    .bind(token_hash(&code))
    .bind(minutes)
    .bind(always)
    .execute(db)
    .await?;
    Ok((saved.rows_affected() == 1).then_some(code))
}

#[derive(Deserialize)]
pub struct Forgot {
    /// A username or an email address.
    username: String,
    captcha: Option<String>,
}

/// Emails a code if there's an account with a confirmed address. Doesn't tell whether there is.
pub async fn forgot(
    State(state): State<AppState>,
    Json(forgot): Json<Forgot>,
) -> Result<StatusCode, ApiError> {
    if !mail::availability(&state.db).await?.email {
        return Err(ApiError::Conflict(
            "This panel can't send email. Ask an admin for a code.",
        ));
    }
    captcha::check(&state, forgot.captcha.as_deref()).await?;
    let found: Option<(i64, String)> = sqlx::query_as(
        "SELECT id, email FROM users
         WHERE (username = $1 OR email = $1) AND email_confirmed AND email IS NOT NULL",
    )
    .bind(forgot.username.trim().to_lowercase())
    .fetch_optional(&state.db)
    .await?;
    // Done later, because how long that takes would tell too.
    if let Some((user, email)) = found {
        tokio::spawn(async move {
            if let Err(error) = send(&state.db, user, &email).await {
                tracing::warn!(?error, "couldn't send a code for a new password");
            }
        });
    }
    Ok(StatusCode::ACCEPTED)
}

async fn send(db: &PgPool, user: i64, email: &str) -> Result<(), ApiError> {
    let Some(code) = new_code(db, user, 15, false).await? else {
        return Ok(());
    };
    let body = format!(
        "Your code to choose a new password is {code}\n\n\
         It works for 15 minutes. If you didn't ask for this, you can ignore this email.\n"
    );
    let sent = mail::send(db, email, "Choose a new password", body).await;
    if sent.is_err() {
        // Nobody received this code, so allow another try right away.
        sqlx::query("DELETE FROM password_codes WHERE user_id = $1")
            .bind(user)
            .execute(db)
            .await?;
    }
    sent
}

#[derive(Serialize)]
pub struct Code {
    code: String,
}

/// Makes a code for someone else, which works for a day.
pub async fn make_code(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<Json<Code>, ApiError> {
    let name = users::name(&state.db, id).await?;
    let code = new_code(&state.db, id, 24 * 60, true).await?;
    let code = code.ok_or(ApiError::NotFound("This account no longer exists."))?;
    log.write("Made a password reset code for", &name).await;
    Ok(Json(Code { code }))
}

#[derive(Deserialize)]
pub struct Reset {
    username: String,
    code: String,
    password: String,
}

/// Saves a new password, which ends every session of the account.
pub async fn reset(
    State(state): State<AppState>,
    Json(new): Json<Reset>,
) -> Result<StatusCode, ApiError> {
    users::validate_password(&new.password)?;
    // Counting the attempt first means parallel guesses can't get around the limit.
    let found: Option<(i64, String, Vec<u8>)> = sqlx::query_as(
        "UPDATE password_codes SET attempts = attempts + 1 FROM users
         WHERE user_id = users.id AND (username = $1 OR email = $1)
             AND expires_at > now() AND attempts < 5
         RETURNING users.id, username, code_hash",
    )
    .bind(new.username.trim().to_lowercase())
    .fetch_optional(&state.db)
    .await?;
    let (user, name, hash) = found.ok_or(WRONG)?;
    let code: String = new.code.split_whitespace().collect();
    if token_hash(&code) != hash {
        return Err(WRONG);
    }
    let password = state.passwords.hash(new.password).await?;
    if !save(&state.db, user, &password, Some(&hash)).await? {
        return Err(WRONG);
    }
    Log::of(&state, &name)
        .write("Chose a new password with a code", "")
        .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Returns false if the code was used or replaced in the meantime.
async fn save(
    db: &PgPool,
    user: i64,
    password: &str,
    code: Option<&[u8]>,
) -> Result<bool, sqlx::Error> {
    let mut transaction = db.begin().await?;
    let used = sqlx::query(
        "DELETE FROM password_codes WHERE user_id = $1 AND code_hash = coalesce($2, code_hash)",
    )
    .bind(user)
    .bind(code)
    .execute(&mut *transaction)
    .await?;
    if code.is_some() && used.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1")
        .bind(user)
        .bind(password)
        .execute(&mut *transaction)
        .await?;
    for table in ["sessions", "login_tickets"] {
        let delete = format!("DELETE FROM {table} WHERE user_id = $1");
        sqlx::query(sqlx::AssertSqlSafe(delete))
            .bind(user)
            .execute(&mut *transaction)
            .await?;
    }
    transaction.commit().await?;
    Ok(true)
}

/// For someone at the server itself: gives an account a new password and turns off its two-factor
/// login. Returns the password, or nothing if there's no such account.
pub async fn rescue(db: &PgPool, username: &str) -> Result<Option<String>, ApiError> {
    let user: Option<i64> = sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(username.trim().to_lowercase())
        .fetch_optional(db)
        .await?;
    let Some(user) = user else { return Ok(None) };
    let password = random_hex(12)?;
    let passwords = Passwords::new().map_err(ApiError::internal)?;
    let hash = passwords.hash(password.clone()).await?;
    save(db, user, &hash, None).await?;
    sqlx::query("DELETE FROM two_factor WHERE user_id = $1")
        .bind(user)
        .execute(db)
        .await?;
    sqlx::query("INSERT INTO activity (action, target) VALUES ('Reset the password of', $1)")
        .bind(username)
        .execute(db)
        .await?;
    Ok(Some(password))
}

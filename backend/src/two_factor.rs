//! Asks for a code from someone's phone after their password.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use ring::hmac::{HMAC_SHA1_FOR_LEGACY_USE_ONLY, Key, sign};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::{
    AppState,
    account::check_password,
    activity::Log,
    auth::{self, CurrentUser, NewSession, Token, random_hex, token_hash},
    branding,
    error::ApiError,
    files::encode,
    secrets::Sealed,
    users,
};

/// How long each code is for, in seconds.
const STEP: u64 = 30;
const WRONG: ApiError = ApiError::Invalid("That code isn't right.");

/// Writes bytes the way that apps want them, in letters and digits that are hard to mix up.
fn base32(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let bits: Vec<u8> = bytes
        .iter()
        .flat_map(|byte| (0..8).rev().map(move |shift| byte >> shift & 1))
        .collect();
    bits.chunks(5)
        .map(|chunk| {
            let value = (0..5).fold(0, |value, i| {
                value << 1 | usize::from(chunk.get(i).copied().unwrap_or(0))
            });
            char::from(ALPHABET[value])
        })
        .collect()
}

/// The code for a moment, as in RFC 6238.
fn code_at(secret: &[u8], step: i64) -> String {
    let key = Key::new(HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = sign(&key, &step.to_be_bytes());
    let tag = tag.as_ref();
    let start = usize::from(tag[19] & 15);
    let number = tag[start..start + 4]
        .iter()
        .fold(0u32, |number, &byte| number << 8 | u32::from(byte));
    format!("{:06}", (number & 0x7fff_ffff) % 1_000_000)
}

/// The secret is saved in hexadecimal.
fn read_secret(hex: &str) -> Vec<u8> {
    let digits: Vec<u8> = hex
        .chars()
        .filter_map(|digit| digit.to_digit(16)?.try_into().ok())
        .collect();
    digits
        .as_chunks()
        .0
        .iter()
        .map(|[high, low]| high << 4 | low)
        .collect()
}

/// The moment that a code is for, if that's about now and after the last one that was used.
fn matching_step(secret: &str, code: &str, last: i64) -> Option<i64> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() / STEP;
    let now = i64::try_from(now).ok()?;
    let secret = read_secret(secret);
    // Clocks can be a bit off, and typing takes time.
    (now - 1..=now + 1).find(|&step| step > last && code_at(&secret, step) == code)
}

pub async fn is_on(db: &PgPool, user: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM two_factor WHERE user_id = $1 AND enabled)")
        .bind(user)
        .fetch_one(db)
        .await
}

/// Checks a code from the app or a recovery code. Neither works twice.
pub async fn check(state: &AppState, user: i64, code: &str) -> Result<(), ApiError> {
    // Counting the attempt first means parallel guesses can't get around the limit.
    let found: Option<(Sealed, i64)> = sqlx::query_as(
        "UPDATE two_factor
         SET failures = CASE WHEN failed_at > now() - interval '15 minutes'
                             THEN failures + 1 ELSE 1 END,
             failed_at = CASE WHEN failed_at > now() - interval '15 minutes'
                              THEN failed_at ELSE now() END
         WHERE user_id = $1 AND enabled
             AND (failures < 10 OR failed_at <= now() - interval '15 minutes')
         RETURNING secret, last_step",
    )
    .bind(user)
    .fetch_optional(&state.db)
    .await?;
    let (secret, last) = found.ok_or(ApiError::TooMany(
        "Too many wrong codes. Try again in 15 minutes.",
    ))?;

    let code: String = code
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    if code.len() == 6 {
        let step = matching_step(&secret, &code, last).ok_or(WRONG)?;
        let used = sqlx::query(
            "UPDATE two_factor SET last_step = $2, failures = 0
             WHERE user_id = $1 AND last_step < $2",
        )
        .bind(user)
        .bind(step)
        .execute(&state.db)
        .await?;
        return (used.rows_affected() == 1).then_some(()).ok_or(WRONG);
    }
    let used = sqlx::query("DELETE FROM recovery_codes WHERE user_id = $1 AND code_hash = $2")
        .bind(user)
        .bind(token_hash(&code))
        .execute(&state.db)
        .await?;
    if used.rows_affected() == 0 {
        return Err(WRONG);
    }
    sqlx::query("UPDATE two_factor SET failures = 0 WHERE user_id = $1")
        .bind(user)
        .execute(&state.db)
        .await?;
    let name: String = sqlx::query_scalar("SELECT username FROM users WHERE id = $1")
        .bind(user)
        .fetch_one(&state.db)
        .await?;
    Log::of(state, &name)
        .write("Used a recovery code", "")
        .await;
    Ok(())
}

/// Proves for ten minutes that someone knows the password.
pub async fn new_ticket(db: &PgPool, user: i64) -> Result<String, ApiError> {
    let ticket = random_hex(32)?;
    sqlx::query("DELETE FROM login_tickets WHERE expires_at <= now()")
        .execute(db)
        .await?;
    sqlx::query(
        "INSERT INTO login_tickets (token_hash, user_id, expires_at)
         VALUES ($1, $2, now() + interval '10 minutes')",
    )
    .bind(token_hash(&ticket))
    .bind(user)
    .execute(db)
    .await?;
    Ok(ticket)
}

#[derive(Deserialize)]
pub struct Answer {
    ticket: String,
    code: String,
}

/// The second step of logging in.
pub async fn log_in(
    State(state): State<AppState>,
    Json(answer): Json<Answer>,
) -> Result<Json<NewSession>, ApiError> {
    const TOO_LATE: ApiError = ApiError::Unauthorized("This took too long. Log in again.");

    let hash = token_hash(&answer.ticket);
    let user: Option<i64> = sqlx::query_scalar(
        "SELECT user_id FROM login_tickets WHERE token_hash = $1 AND expires_at > now()",
    )
    .bind(&hash)
    .fetch_optional(&state.db)
    .await?;
    let user = user.ok_or(TOO_LATE)?;
    // An admin can turn it off in the meantime.
    if is_on(&state.db, user).await? {
        check(&state, user, &answer.code).await?;
    }
    let used = sqlx::query("DELETE FROM login_tickets WHERE token_hash = $1")
        .bind(&hash)
        .execute(&state.db)
        .await?;
    if used.rows_affected() == 0 {
        return Err(TOO_LATE);
    }
    auth::finish_login(&state, user).await.map(Json)
}

#[derive(Deserialize)]
pub struct Password {
    current_password: String,
}

#[derive(Serialize)]
pub struct Setup {
    /// To type into an app that can't scan the other one.
    secret: String,
    /// To show as a QR code.
    url: String,
}

/// Makes a secret for someone's app. It isn't used until [`enable`].
pub async fn start(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(password): Json<Password>,
) -> Result<Json<Setup>, ApiError> {
    check_password(&state, &user, password.current_password).await?;
    let secret = random_hex(20)?;
    let saved = sqlx::query(
        "INSERT INTO two_factor (user_id, secret) VALUES ($1, $2)
         ON CONFLICT (user_id) DO UPDATE SET secret = $2 WHERE NOT two_factor.enabled",
    )
    .bind(user.id)
    .bind(Sealed(secret.clone()))
    .execute(&state.db)
    .await?;
    if saved.rows_affected() == 0 {
        return Err(ApiError::Conflict("Two-factor login is already on."));
    }
    let secret = base32(&read_secret(&secret));
    let issuer = encode(&branding::name(&state.db).await?);
    let url = format!(
        "otpauth://totp/{issuer}:{}?secret={secret}&issuer={issuer}",
        encode(&user.username)
    );
    Ok(Json(Setup { secret, url }))
}

#[derive(Deserialize)]
pub struct Code {
    code: String,
}

#[derive(Serialize)]
pub struct Recovery {
    codes: Vec<String>,
}

/// Turns it on once a code is right, which ends every other session of this account.
pub async fn enable(
    State(state): State<AppState>,
    log: Log,
    user: CurrentUser,
    token: Token,
    Json(code): Json<Code>,
) -> Result<Json<Recovery>, ApiError> {
    let secret: Option<Sealed> =
        sqlx::query_scalar("SELECT secret FROM two_factor WHERE user_id = $1 AND NOT enabled")
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let secret = secret.ok_or(ApiError::Conflict("Start again."))?;
    let code: String = code.code.split_whitespace().collect();
    let step = matching_step(&secret, &code, 0).ok_or(ApiError::Invalid(
        "That code isn't right. Check that the time on your phone is.",
    ))?;

    let mut transaction = state.db.begin().await?;
    sqlx::query("UPDATE two_factor SET enabled = true, last_step = $2 WHERE user_id = $1")
        .bind(user.id)
        .bind(step)
        .execute(&mut *transaction)
        .await?;
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = $1")
        .bind(user.id)
        .execute(&mut *transaction)
        .await?;
    let mut codes = Vec::new();
    for _ in 0..10 {
        let code = random_hex(8)?;
        sqlx::query("INSERT INTO recovery_codes (user_id, code_hash) VALUES ($1, $2)")
            .bind(user.id)
            .bind(token_hash(&code))
            .execute(&mut *transaction)
            .await?;
        // Easier to copy by hand.
        codes.push([&code[..4], &code[4..8], &code[8..12], &code[12..]].join("-"));
    }
    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2")
        .bind(user.id)
        .bind(token_hash(&token.0))
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    log.write("Turned on two-factor login", "").await;
    Ok(Json(Recovery { codes }))
}

async fn forget(db: &PgPool, user: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "WITH codes AS (DELETE FROM recovery_codes WHERE user_id = $1)
         DELETE FROM two_factor WHERE user_id = $1",
    )
    .bind(user)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn disable(
    State(state): State<AppState>,
    log: Log,
    user: CurrentUser,
    Json(password): Json<Password>,
) -> Result<StatusCode, ApiError> {
    check_password(&state, &user, password.current_password).await?;
    forget(&state.db, user.id).await?;
    log.write("Turned off two-factor login", "").await;
    Ok(StatusCode::NO_CONTENT)
}

/// Turns it off for someone who lost their phone and recovery codes.
pub async fn disable_for(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let name = users::name(&state.db, id).await?;
    forget(&state.db, id).await?;
    log.write("Turned off two-factor login of", &name).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::{base32, code_at};

    #[test]
    fn codes_match_the_standard() {
        let secret = b"12345678901234567890";
        assert_eq!(base32(secret), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        for (time, code) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (20_000_000_000, "353130"),
        ] {
            assert_eq!(code_at(secret, time / 30), code);
        }
    }
}

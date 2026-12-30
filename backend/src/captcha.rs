//! Keeps bots away from the login and sign-up pages.

use std::{collections::HashMap, env};

use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::{AppState, activity::Log, error::ApiError, secrets::Sealed};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Provider {
    Turnstile,
    Hcaptcha,
    Recaptcha,
}

impl Provider {
    fn name(self) -> &'static str {
        match self {
            Self::Turnstile => "turnstile",
            Self::Hcaptcha => "hcaptcha",
            Self::Recaptcha => "recaptcha",
        }
    }
}

/// Where each provider checks answers.
pub fn sites() -> HashMap<String, String> {
    [
        (
            Provider::Turnstile,
            "https://challenges.cloudflare.com/turnstile/v0/siteverify",
        ),
        (Provider::Hcaptcha, "https://api.hcaptcha.com/siteverify"),
        (
            Provider::Recaptcha,
            "https://www.google.com/recaptcha/api/siteverify",
        ),
    ]
    .map(|(provider, site)| (provider.name().into(), site.into()))
    .into()
}

/// What a browser needs to show the captcha.
#[derive(Serialize, sqlx::FromRow)]
pub struct Shown {
    provider: String,
    site_key: String,
}

/// The way back in for an admin who is locked out, for example because a key was deleted.
fn is_off() -> bool {
    env::var("VOLTADACTYL_CAPTCHA").is_ok_and(|value| value == "off")
}

pub async fn shown(db: &PgPool) -> Result<Option<Shown>, sqlx::Error> {
    if is_off() {
        return Ok(None);
    }
    sqlx::query_as(
        "SELECT captcha_provider AS provider, captcha_site_key AS site_key
         FROM settings WHERE captcha_provider IS NOT NULL",
    )
    .fetch_optional(db)
    .await
}

/// Checks the answer that came with a login or sign-up, if there's a captcha.
pub async fn check(state: &AppState, answer: Option<&str>) -> Result<(), ApiError> {
    if is_off() {
        return Ok(());
    }
    let settings: Option<(String, Sealed)> = sqlx::query_as(
        "SELECT captcha_provider, captcha_secret FROM settings
         WHERE captcha_provider IS NOT NULL",
    )
    .fetch_optional(&state.db)
    .await?;
    match settings {
        Some((provider, secret)) => ask(state, &provider, &secret, answer).await,
        None => Ok(()),
    }
}

#[derive(Deserialize)]
struct Verdict {
    success: bool,
    #[serde(default, rename = "error-codes")]
    errors: Vec<String>,
}

async fn ask(
    state: &AppState,
    provider: &str,
    secret: &str,
    answer: Option<&str>,
) -> Result<(), ApiError> {
    let answer = answer.unwrap_or_default();
    if answer.is_empty() || answer.len() > 10_000 {
        return Err(ApiError::Invalid("Complete the captcha first."));
    }
    let site = state.sites.captcha.get(provider);
    let site = site.ok_or_else(|| ApiError::internal("no such captcha"))?;
    let send = async {
        let form = [("secret", secret), ("response", answer)];
        let response = state.http.post(site).form(&form).send().await?;
        response.json::<Verdict>().await
    };
    let verdict = send.await.map_err(|error| {
        tracing::error!(%error, "couldn't check a captcha");
        ApiError::BadGateway("The captcha couldn't be checked. Try again in a moment.")
    })?;
    if verdict.success {
        return Ok(());
    }
    if verdict.errors.iter().any(|error| error.contains("secret")) {
        tracing::error!(provider, "the captcha's secret key doesn't work");
        return Err(ApiError::Invalid("The captcha's secret key doesn't work."));
    }
    Err(ApiError::Invalid("The captcha didn't work. Try it again."))
}

#[derive(Deserialize)]
pub struct NewCaptcha {
    /// Nothing turns it off.
    provider: Option<Provider>,
    #[serde(default)]
    site_key: String,
    #[serde(default)]
    secret: String,
    /// The answer to the captcha with these keys, which proves that they work.
    #[serde(default)]
    captcha: Option<String>,
}

/// Only saves keys that just worked, because others would lock everyone out.
pub async fn set(
    State(state): State<AppState>,
    log: Log,
    Json(new): Json<NewCaptcha>,
) -> Result<StatusCode, ApiError> {
    let Some(provider) = new.provider else {
        sqlx::query(
            "UPDATE settings SET captcha_provider = NULL, captcha_site_key = '', captcha_secret = ''",
        )
        .execute(&state.db)
        .await?;
        log.write("Turned off the captcha", "").await;
        return Ok(StatusCode::NO_CONTENT);
    };
    let (site_key, secret) = (new.site_key.trim(), new.secret.trim());
    let is_key = |key: &str| {
        (1..=200).contains(&key.len()) && key.bytes().all(|byte| byte.is_ascii_graphic())
    };
    if !is_key(site_key) || !is_key(secret) {
        return Err(ApiError::Invalid("Enter the site key and the secret key."));
    }
    ask(&state, provider.name(), secret, new.captcha.as_deref()).await?;
    sqlx::query(
        "UPDATE settings SET captcha_provider = $1, captcha_site_key = $2, captcha_secret = $3",
    )
    .bind(provider.name())
    .bind(site_key)
    .bind(Sealed(secret.to_owned()))
    .execute(&state.db)
    .await?;
    log.write("Turned on the captcha", provider.name()).await;
    Ok(StatusCode::NO_CONTENT)
}

use std::sync::Arc;

use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use axum::{
    Json,
    extract::{FromRequestParts, Request, State},
    http::{HeaderMap, StatusCode, header, request::Parts},
    middleware::Next,
    response::Response,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::sync::Semaphore;

use crate::{
    AppState,
    activity::Log,
    api_keys::{self, UsedKey},
    branding::{self, Brand},
    captcha,
    error::ApiError,
    mail, two_factor, users,
};

pub const MAX_PASSWORD_BYTES: usize = 512;

/// Hashes and checks passwords with Argon2id, a few at a time because each one is slow
/// and memory-hungry on purpose.
#[derive(Clone)]
pub struct Passwords {
    slots: Arc<Semaphore>,
    /// Checked when a username doesn't exist, so that login takes just as long.
    decoy: Arc<str>,
}

impl Passwords {
    pub fn new() -> Result<Self, argon2::password_hash::Error> {
        Ok(Self {
            slots: Arc::new(Semaphore::new(4)),
            decoy: Argon2::default()
                .hash_password(b"decoy")?
                .to_string()
                .into(),
        })
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let _slot = self.slots.acquire().await.map_err(ApiError::internal)?;
        tokio::task::spawn_blocking(work)
            .await
            .map_err(ApiError::internal)?
    }

    pub async fn hash(&self, password: String) -> Result<String, ApiError> {
        self.run(move || {
            Argon2::default()
                .hash_password(password.as_bytes())
                .map(|hash| hash.to_string())
                .map_err(ApiError::internal)
        })
        .await
    }

    pub async fn verify(&self, password: String, hash: Option<String>) -> Result<bool, ApiError> {
        let decoy = self.decoy.clone();
        self.run(move || {
            let known = hash.is_some();
            let hash = hash.as_deref().unwrap_or(&decoy);
            let hash = PasswordHash::new(hash).map_err(ApiError::internal)?;
            let matches = Argon2::default()
                .verify_password(password.as_bytes(), &hash)
                .is_ok();
            Ok(known && matches)
        })
        .await
    }
}

/// The account a request is logged in as.
#[derive(Clone, Serialize, sqlx::FromRow)]
pub struct CurrentUser {
    pub id: i64,
    pub username: String,
    pub first_name: String,
    pub last_name: String,
    pub email: Option<String>,
    pub email_confirmed: bool,
    pub must_confirm_email: bool,
    pub is_admin: bool,
    /// Whether it also needs a code to log in.
    #[sqlx(default)]
    pub two_factor: bool,
    /// Changes with their profile picture. Nothing if they have none.
    #[sqlx(default)]
    pub picture: Option<String>,
    /// The API key it uses, instead of being logged in.
    #[serde(skip)]
    #[sqlx(skip)]
    pub key: Option<UsedKey>,
}

impl<S: Send + Sync> FromRequestParts<S> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, ApiError> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or(ApiError::Unauthorized("Log in to continue."))
    }
}

/// Rejects requests without a valid session or API key.
pub async fn require_login(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let key = bearer_token(request.headers()).filter(|token| token.starts_with(api_keys::PREFIX));
    let user = if let Some(key) = key {
        api_keys::find_user(&state.db, key)
            .await?
            .ok_or(ApiError::Unauthorized("This API key doesn't work."))?
    } else {
        find_user(&state.db, request.headers())
            .await?
            .ok_or(ApiError::Unauthorized("Log in to continue."))?
    };
    let is_read_only = user.key.as_ref().is_some_and(|key| key.read_only);
    if is_read_only && !request.method().is_safe() {
        return Err(ApiError::Forbidden("This API key can't change anything."));
    }
    request.extensions_mut().insert(user);
    Ok(next.run(request).await)
}

/// The session token a request was sent with.
pub struct Token(pub String);

impl<S: Send + Sync> FromRequestParts<S> for Token {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, ApiError> {
        bearer_token(&parts.headers)
            .map(|token| Self(token.into()))
            .ok_or(ApiError::Unauthorized("Log in to continue."))
    }
}

/// Rejects accounts that still have to confirm their email. Runs after [`require_login`].
pub async fn require_confirmed(
    user: CurrentUser,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if user.must_confirm_email {
        return Err(ApiError::Unconfirmed);
    }
    Ok(next.run(request).await)
}

/// Rejects API keys. Runs after [`require_login`].
pub async fn require_person(
    user: CurrentUser,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if user.key.is_some() {
        return Err(ApiError::Forbidden("API keys can't be used for this."));
    }
    Ok(next.run(request).await)
}

/// Rejects accounts that aren't admins. Runs after [`require_login`].
pub async fn require_admin(
    user: CurrentUser,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if !user.is_admin {
        return Err(ApiError::Forbidden("Only admins can do this."));
    }
    Ok(next.run(request).await)
}

/// A random secret of this many bytes, written in hexadecimal.
pub fn random_hex(bytes: usize) -> Result<String, ApiError> {
    let mut random = vec![0u8; bytes];
    getrandom::fill(&mut random).map_err(ApiError::internal)?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

async fn find_user(db: &PgPool, headers: &HeaderMap) -> Result<Option<CurrentUser>, ApiError> {
    let Some(token) = bearer_token(headers) else {
        return Ok(None);
    };
    let user = sqlx::query_as(
        "SELECT users.id, username, first_name, last_name, email, email_confirmed,
                must_confirm_email, is_admin,
                EXISTS (SELECT 1 FROM two_factor WHERE user_id = users.id AND enabled) AS two_factor,
                (SELECT version FROM pictures WHERE user_id = users.id) AS picture
         FROM sessions
         JOIN users ON users.id = sessions.user_id
         WHERE sessions.token_hash = $1 AND sessions.expires_at > now()",
    )
    .bind(token_hash(token))
    .fetch_optional(db)
    .await?;
    Ok(user)
}

#[derive(Serialize)]
pub struct NewSession {
    token: String,
}

/// Starts a session that lasts 30 days.
pub async fn start_session(db: &PgPool, user_id: i64) -> Result<NewSession, ApiError> {
    let token = random_hex(32)?;

    sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(db)
        .await?;
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, expires_at)
         VALUES ($1, $2, now() + interval '30 days')",
    )
    .bind(token_hash(&token))
    .bind(user_id)
    .execute(db)
    .await?;
    Ok(NewSession { token })
}

/// What the right password gives.
#[derive(Serialize)]
#[serde(untagged)]
pub enum LoggedIn {
    Yes(NewSession),
    /// Has to be sent back with a code.
    NeedsCode {
        ticket: String,
    },
}

/// Starts a session for someone who proved who they are.
pub async fn finish_login(state: &AppState, user: i64) -> Result<NewSession, ApiError> {
    let name = users::name(&state.db, user).await?;
    let session = start_session(&state.db, user).await?;
    Log::of(state, &name).write("Logged in", "").await;
    Ok(session)
}

#[derive(Serialize)]
pub struct SessionStatus {
    setup_required: bool,
    signup_enabled: bool,
    email_enabled: bool,
    brand: Brand,
    captcha: Option<captcha::Shown>,
    user: Option<CurrentUser>,
}

pub async fn status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<SessionStatus>, ApiError> {
    let available = mail::availability(&state.db).await?;
    Ok(Json(SessionStatus {
        signup_enabled: available.signup,
        email_enabled: available.email,
        brand: branding::load(&state.db).await?,
        captcha: captcha::shown(&state.db).await?,
        setup_required: users::setup_required(&state.db).await?,
        user: find_user(&state.db, &headers).await?,
    }))
}

#[derive(Deserialize)]
pub struct Credentials {
    /// A username or an email address. Usernames can't contain an @, so they never clash.
    username: String,
    password: String,
    captcha: Option<String>,
}

pub async fn login(
    State(state): State<AppState>,
    Json(credentials): Json<Credentials>,
) -> Result<Json<LoggedIn>, ApiError> {
    const WRONG: ApiError = ApiError::Unauthorized("Wrong username, email or password.");

    if credentials.password.len() > MAX_PASSWORD_BYTES {
        return Err(WRONG);
    }
    captcha::check(&state, credentials.captcha.as_deref()).await?;
    let found: Option<(i64, String)> =
        sqlx::query_as("SELECT id, password_hash FROM users WHERE username = $1 OR email = $1")
            .bind(credentials.username.trim().to_lowercase())
            .fetch_optional(&state.db)
            .await?;
    let (user, hash) = found.unzip();
    let valid = state.passwords.verify(credentials.password, hash).await?;
    let user = user.filter(|_| valid).ok_or(WRONG)?;
    Ok(Json(if two_factor::is_on(&state.db, user).await? {
        let ticket = two_factor::new_ticket(&state.db, user).await?;
        LoggedIn::NeedsCode { ticket }
    } else {
        LoggedIn::Yes(finish_login(&state, user).await?)
    }))
}

pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    if let Some(token) = bearer_token(&headers) {
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(token_hash(token))
            .execute(&state.db)
            .await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

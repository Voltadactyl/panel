use std::time::Duration;

use axum::{Json, extract::State, http::StatusCode};
use lettre::{
    Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::Mailbox,
    transport::smtp::{authentication::Credentials, client::Tls, client::TlsParameters},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::{AppState, activity::Log, auth::CurrentUser, error::ApiError, secrets::Sealed};

#[derive(sqlx::FromRow)]
struct Settings {
    signup_enabled: bool,
    smtp_host: Option<String>,
    smtp_port: i32,
    smtp_security: String,
    smtp_username: String,
    smtp_password: Sealed,
    smtp_from: String,
    brand_name: String,
}

async fn load(db: &PgPool) -> Result<Settings, sqlx::Error> {
    sqlx::query_as(
        "SELECT signup_enabled, smtp_host, smtp_port, smtp_security, smtp_username,
                smtp_password, smtp_from, brand_name
         FROM settings",
    )
    .fetch_one(db)
    .await
}

/// Whether the panel can send email, and whether visitors can sign up.
pub struct Availability {
    pub email: bool,
    pub signup: bool,
}

pub async fn availability(db: &PgPool) -> Result<Availability, sqlx::Error> {
    let settings = load(db).await?;
    let email = settings.smtp_host.is_some();
    Ok(Availability {
        email,
        signup: email && settings.signup_enabled,
    })
}

/// Checks an email address and returns it in lowercase.
pub fn normalize_email(email: &str) -> Result<String, ApiError> {
    let email = email.trim().to_lowercase();
    if email.len() > 254 || email.parse::<Address>().is_err() {
        return Err(ApiError::Invalid("Enter a valid email address."));
    }
    Ok(email)
}

/// Sends a plain text email with the saved mail server.
pub async fn send(db: &PgPool, to: &str, subject: &str, body: String) -> Result<(), ApiError> {
    let settings = load(db).await?;
    let Some(host) = settings.smtp_host else {
        return Err(ApiError::Conflict("Email isn't set up on this panel yet."));
    };
    let sender = if settings.brand_name.is_empty() {
        "Voltadactyl".into()
    } else {
        settings.brand_name
    };
    let from: Address = settings.smtp_from.parse().map_err(ApiError::internal)?;
    let to: Address = to.parse().map_err(ApiError::internal)?;
    let message = Message::builder()
        .from(Mailbox::new(Some(sender), from))
        .to(Mailbox::new(None, to))
        .subject(subject)
        .body(body)
        .map_err(ApiError::internal)?;

    let tls = match settings.smtp_security.as_str() {
        "none" => Tls::None,
        security => {
            let parameters = TlsParameters::new(host.clone()).map_err(ApiError::internal)?;
            if security == "tls" {
                Tls::Wrapper(parameters)
            } else {
                Tls::Required(parameters)
            }
        }
    };
    let port = u16::try_from(settings.smtp_port).map_err(ApiError::internal)?;
    let mut transport = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
        .port(port)
        .tls(tls)
        .timeout(Some(Duration::from_secs(10)));
    if !settings.smtp_username.is_empty() {
        transport = transport.credentials(Credentials::new(
            settings.smtp_username,
            settings.smtp_password.0,
        ));
    }
    transport.build().send(message).await.map_err(|error| {
        tracing::error!(%error, "couldn't send email");
        ApiError::BadGateway("The email couldn't be sent. Check the mail server settings.")
    })?;
    Ok(())
}

#[derive(Serialize)]
pub struct SettingsView {
    signup_enabled: bool,
    smtp: Option<SmtpView>,
}

/// The mail server without its password, which never leaves the backend.
#[derive(Serialize)]
struct SmtpView {
    host: String,
    port: i32,
    security: String,
    username: String,
    has_password: bool,
    from: String,
}

pub async fn show(State(state): State<AppState>) -> Result<Json<SettingsView>, ApiError> {
    let settings = load(&state.db).await?;
    Ok(Json(SettingsView {
        signup_enabled: settings.signup_enabled,
        smtp: settings.smtp_host.map(|host| SmtpView {
            host,
            port: settings.smtp_port,
            security: settings.smtp_security,
            username: settings.smtp_username,
            has_password: !settings.smtp_password.is_empty(),
            from: settings.smtp_from,
        }),
    }))
}

#[derive(Deserialize)]
pub struct Signup {
    enabled: bool,
}

pub async fn set_signup(
    State(state): State<AppState>,
    log: Log,
    Json(signup): Json<Signup>,
) -> Result<StatusCode, ApiError> {
    if signup.enabled && !availability(&state.db).await?.email {
        return Err(ApiError::Conflict(
            "Set up email first, so new accounts can confirm their address.",
        ));
    }
    sqlx::query("UPDATE settings SET signup_enabled = $1")
        .bind(signup.enabled)
        .execute(&state.db)
        .await?;
    let action = if signup.enabled {
        "Opened sign-up"
    } else {
        "Closed sign-up"
    };
    log.write(action, "").await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Security {
    Starttls,
    Tls,
    None,
}

#[derive(Deserialize)]
pub struct Smtp {
    host: String,
    port: u16,
    security: Security,
    username: String,
    /// Empty keeps the saved password.
    password: String,
    from: String,
}

pub async fn set_smtp(
    State(state): State<AppState>,
    log: Log,
    Json(smtp): Json<Smtp>,
) -> Result<StatusCode, ApiError> {
    let host = smtp.host.trim().to_lowercase();
    let host_ok = (1..=253).contains(&host.len())
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':'));
    if !host_ok {
        return Err(ApiError::Invalid(
            "Enter the mail server's address, such as smtp.example.com.",
        ));
    }
    if smtp.port == 0 {
        return Err(ApiError::Invalid("Enter a port from 1 to 65535."));
    }
    let from = normalize_email(&smtp.from)?;
    let username = smtp.username.trim();

    let password = if username.is_empty() {
        Sealed(String::new())
    } else if smtp.password.is_empty() {
        // The saved password only goes to the server and username it was entered for.
        let saved = load(&state.db).await?;
        if saved.smtp_host.as_deref() != Some(&host) || saved.smtp_username != username {
            return Err(ApiError::Invalid("Enter the mail server password."));
        }
        saved.smtp_password
    } else {
        Sealed(smtp.password)
    };

    sqlx::query(
        "UPDATE settings SET smtp_host = $1, smtp_port = $2, smtp_security = $3,
                smtp_username = $4, smtp_password = $5, smtp_from = $6",
    )
    .bind(host)
    .bind(i32::from(smtp.port))
    .bind(match smtp.security {
        Security::Starttls => "starttls",
        Security::Tls => "tls",
        Security::None => "none",
    })
    .bind(username)
    .bind(password)
    .bind(from)
    .execute(&state.db)
    .await?;
    log.write("Changed the mail server", "").await;
    Ok(StatusCode::NO_CONTENT)
}

/// Sends a test email to the admin who asked for it.
pub async fn test(
    State(state): State<AppState>,
    admin: CurrentUser,
) -> Result<StatusCode, ApiError> {
    let Some(email) = admin.email else {
        return Err(ApiError::Conflict(
            "Add your own email address in Settings first.",
        ));
    };
    let body = "Email works on your Voltadactyl panel.\n".into();
    send(&state.db, &email, "Voltadactyl test email", body).await?;
    Ok(StatusCode::NO_CONTENT)
}

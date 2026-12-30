//! The name and logo that a panel shows instead of Voltadactyl's own.

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::{AppState, activity::Log, auth::random_hex, error::ApiError};

/// The largest logo, in bytes.
const MOST: usize = 500 * 1000;

#[derive(Serialize, sqlx::FromRow)]
pub struct Brand {
    /// Empty for Voltadactyl's own name.
    name: String,
    /// Changes with the logo. Nothing means Voltadactyl's own.
    logo: Option<String>,
}

pub async fn load(db: &PgPool) -> Result<Brand, sqlx::Error> {
    sqlx::query_as("SELECT brand_name AS name, logo_version AS logo FROM settings")
        .fetch_one(db)
        .await
}

/// What the panel calls itself.
pub async fn name(db: &PgPool) -> Result<String, sqlx::Error> {
    let name = load(db).await?.name;
    Ok(if name.is_empty() {
        "Voltadactyl".into()
    } else {
        name
    })
}

pub async fn logo(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    const NONE: ApiError = ApiError::NotFound("This panel uses the normal logo.");
    let version = load(&state.db).await?.logo.ok_or(NONE)?;
    let found: Option<(Vec<u8>, String)> =
        sqlx::query_as("SELECT logo, logo_type FROM settings WHERE logo IS NOT NULL")
            .fetch_optional(&state.db)
            .await?;
    let (image, kind) = found.ok_or(NONE)?;
    Ok(answer_with(&headers, &version, kind, image))
}

/// Sends an image, unless the browser already has this version.
pub fn answer_with(headers: &HeaderMap, version: &str, kind: String, image: Vec<u8>) -> Response {
    let tag = format!("\"{version}\"");
    let caching = [
        (header::ETAG, tag.clone()),
        // Asks each time whether it changed.
        (header::CACHE_CONTROL, "private, no-cache".into()),
    ];
    if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|known| known.as_bytes() == tag.as_bytes())
    {
        return (StatusCode::NOT_MODIFIED, caching).into_response();
    }
    let safety = [
        (header::CONTENT_TYPE, kind),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
    ];
    (caching, safety, image).into_response()
}

/// Goes by what's in the file, because its name could say anything. SVG isn't here, because
/// those can hold scripts.
pub fn image_type(image: &[u8]) -> Option<&'static str> {
    match image {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
}

/// Saves the body as the logo.
pub async fn set_logo(
    State(state): State<AppState>,
    log: Log,
    image: Bytes,
) -> Result<StatusCode, ApiError> {
    if image.len() > MOST {
        return Err(ApiError::Invalid("Use an image of up to 500 KB."));
    }
    let kind = image_type(&image).ok_or(ApiError::Invalid("Use a PNG, JPEG or WebP image."))?;
    sqlx::query("UPDATE settings SET logo = $1, logo_type = $2, logo_version = $3")
        .bind(image.as_ref())
        .bind(kind)
        .bind(random_hex(4)?)
        .execute(&state.db)
        .await?;
    log.write("Changed the logo", "").await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_logo(State(state): State<AppState>, log: Log) -> Result<StatusCode, ApiError> {
    sqlx::query("UPDATE settings SET logo = NULL, logo_type = NULL, logo_version = NULL")
        .execute(&state.db)
        .await?;
    log.write("Removed the logo", "").await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Name {
    name: String,
}

pub async fn set_name(
    State(state): State<AppState>,
    log: Log,
    Json(new): Json<Name>,
) -> Result<StatusCode, ApiError> {
    let name = new.name.trim();
    if name.chars().count() > 24 || name.contains(char::is_control) {
        return Err(ApiError::Invalid("Use at most 24 characters for the name."));
    }
    sqlx::query("UPDATE settings SET brand_name = $1")
        .bind(name)
        .execute(&state.db)
        .await?;
    log.write("Changed the panel's name", name).await;
    Ok(StatusCode::NO_CONTENT)
}

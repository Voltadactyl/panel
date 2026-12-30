//! The profile pictures that people choose for themselves.

use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};

use crate::{
    AppState,
    auth::{CurrentUser, random_hex},
    branding::{answer_with, image_type},
    error::ApiError,
};

/// The largest picture, in bytes. The settings page makes them much smaller.
const MOST: usize = 500 * 1000;

/// Someone's picture. Only admins see those of others.
pub async fn show(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    const NONE: ApiError = ApiError::NotFound("This account has no picture.");
    if id != user.id && !user.is_admin {
        return Err(NONE);
    }
    let found: Option<(Vec<u8>, String, String)> =
        sqlx::query_as("SELECT image, type, version FROM pictures WHERE user_id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (image, kind, version) = found.ok_or(NONE)?;
    Ok(answer_with(&headers, &version, kind, image))
}

/// Saves the body as your own picture.
pub async fn set(
    State(state): State<AppState>,
    user: CurrentUser,
    image: Bytes,
) -> Result<StatusCode, ApiError> {
    if image.len() > MOST {
        return Err(ApiError::Invalid("Use an image of up to 500 KB."));
    }
    let kind = image_type(&image).ok_or(ApiError::Invalid("Use a PNG, JPEG or WebP image."))?;
    sqlx::query(
        "INSERT INTO pictures (user_id, image, type, version) VALUES ($1, $2, $3, $4)
         ON CONFLICT (user_id) DO UPDATE
         SET image = excluded.image, type = excluded.type, version = excluded.version",
    )
    .bind(user.id)
    .bind(image.as_ref())
    .bind(kind)
    .bind(random_hex(4)?)
    .execute(&state.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<StatusCode, ApiError> {
    sqlx::query("DELETE FROM pictures WHERE user_id = $1")
        .bind(user.id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

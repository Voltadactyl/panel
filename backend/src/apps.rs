use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};

use crate::{AppState, error::ApiError};

#[derive(Serialize, sqlx::FromRow)]
pub struct App {
    id: i64,
    name: String,
    image: String,
    port: u16,
    /// Unix timestamp in seconds.
    created_at: i64,
}

#[derive(Deserialize)]
pub struct NewApp {
    name: String,
    image: String,
    port: u16,
}

impl NewApp {
    fn validate(&self) -> Result<(), ApiError> {
        let name_ok = (1..=40).contains(&self.name.len())
            && !self.name.starts_with('-')
            && !self.name.ends_with('-')
            && self
                .name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !name_ok {
            return Err(ApiError::Invalid(
                "Use 1 to 40 lowercase letters, numbers or hyphens for the name. It can't start or end with a hyphen.",
            ));
        }
        if !(1..=255).contains(&self.image.len())
            || !self.image.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(ApiError::Invalid(
                "Enter an image such as nginx:latest, without spaces.",
            ));
        }
        if self.port == 0 {
            return Err(ApiError::Invalid("Enter a port from 1 to 65535."));
        }
        Ok(())
    }
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<App>>, ApiError> {
    let apps = sqlx::query_as("SELECT id, name, image, port, created_at FROM apps ORDER BY name")
        .fetch_all(&state.db)
        .await?;
    Ok(Json(apps))
}

pub async fn create(
    State(state): State<AppState>,
    Json(new): Json<NewApp>,
) -> Result<(StatusCode, Json<App>), ApiError> {
    new.validate()?;
    let app = sqlx::query_as(
        "INSERT INTO apps (name, image, port) VALUES (?, ?, ?)
         RETURNING id, name, image, port, created_at",
    )
    .bind(new.name)
    .bind(new.image)
    .bind(new.port)
    .fetch_one(&state.db)
    .await
    .map_err(|error| match error.as_database_error() {
        Some(db) if db.is_unique_violation() => {
            ApiError::Conflict("An app with this name already exists.")
        }
        _ => ApiError::Database(error),
    })?;
    Ok((StatusCode::CREATED, Json(app)))
}

pub async fn remove(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let result = sqlx::query("DELETE FROM apps WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("This app no longer exists."));
    }
    Ok(StatusCode::NO_CONTENT)
}

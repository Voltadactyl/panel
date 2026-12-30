//! Keeps track of who did what.

use axum::{
    Json,
    extract::{FromRequestParts, Path, Query, State},
    http::request::Parts,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::{AppState, auth::CurrentUser, error::ApiError};

/// How many entries to show at once.
const PAGE: i64 = 50;

/// Writes down what the account behind a request does.
pub struct Log {
    db: PgPool,
    username: Option<String>,
    /// The service this is about, if any.
    service: Option<i64>,
}

impl FromRequestParts<AppState> for Log {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let log = match user.key {
            Some(key) => Self::of(state, &format!("{} (API key {})", user.username, key.name)),
            None => Self::of(state, &user.username),
        };
        let rest = parts.uri.path().strip_prefix("/api/services/");
        let service = rest.and_then(|rest| rest.split('/').next()?.parse().ok());
        Ok(Self { service, ..log })
    }
}

impl Log {
    pub fn of(state: &AppState, username: &str) -> Self {
        Self {
            db: state.db.clone(),
            username: Some(username.into()),
            service: None,
        }
    }

    /// For what the panel does by itself.
    pub fn panel(state: &AppState) -> Self {
        Self {
            db: state.db.clone(),
            username: None,
            service: None,
        }
    }

    /// Also shows it on the page of this service.
    pub fn on(self, service: i64) -> Self {
        Self {
            service: Some(service),
            ..self
        }
    }

    /// Adds an entry, such as "Restarted service" with the service's name as its target.
    ///
    /// The action itself already happened, so a failure here doesn't undo it.
    pub async fn write(&self, action: &str, target: &str) {
        let written = async {
            sqlx::query("DELETE FROM activity WHERE at < now() - interval '90 days'")
                .execute(&self.db)
                .await?;
            sqlx::query("INSERT INTO activity (username, action, target, service_id) VALUES ($1, $2, $3, $4)")
                .bind(&self.username)
                .bind(action)
                .bind(target)
                .bind(self.service)
                .execute(&self.db)
                .await
        };
        if let Err(error) = written.await {
            tracing::error!(%error, action, target, "couldn't write to the activity log");
        }
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Entry {
    id: i64,
    /// Unix timestamp in seconds.
    at: i64,
    username: Option<String>,
    action: String,
    target: String,
}

#[derive(Deserialize)]
pub struct Before {
    /// Only show what happened before the entry with this id.
    before: Option<i64>,
}

#[derive(Serialize)]
pub struct Page {
    entries: Vec<Entry>,
    has_more: bool,
}

pub async fn list(
    State(state): State<AppState>,
    Query(Before { before }): Query<Before>,
) -> Result<Json<Page>, ApiError> {
    page(&state, None, before).await
}

/// What happened to one service.
pub async fn of_service(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(Before { before }): Query<Before>,
) -> Result<Json<Page>, ApiError> {
    page(&state, Some(id), before).await
}

async fn page(
    state: &AppState,
    service: Option<i64>,
    before: Option<i64>,
) -> Result<Json<Page>, ApiError> {
    let mut entries: Vec<Entry> = sqlx::query_as(
        "SELECT id, extract(epoch FROM at)::bigint AS at, username, action, target
         FROM activity
         WHERE ($1::bigint IS NULL OR id < $1) AND ($3::bigint IS NULL OR service_id = $3)
         ORDER BY id DESC LIMIT $2",
    )
    .bind(before)
    .bind(PAGE + 1)
    .bind(service)
    .fetch_all(&state.db)
    .await?;
    let has_more = entries.len() > PAGE as usize;
    entries.truncate(PAGE as usize);
    Ok(Json(Page { entries, has_more }))
}

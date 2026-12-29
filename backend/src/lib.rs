mod apps;
mod error;
mod server;

use std::{
    error::Error,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    routing::{delete, get},
};
use sqlx::SqlitePool;
use sysinfo::System;
use tower_http::trace::TraceLayer;

#[derive(Clone)]
pub struct AppState {
    pub(crate) db: SqlitePool,
    /// Kept between requests because CPU usage is measured since the last refresh.
    pub(crate) system: Arc<Mutex<System>>,
}

impl AppState {
    /// Runs pending migrations and prepares the shared state.
    pub async fn new(db: SqlitePool) -> Result<Self, Box<dyn Error>> {
        sqlx::migrate!().run(&db).await?;
        let mut system = System::new()?;
        system.refresh_cpu_usage();
        Ok(Self {
            db,
            system: Arc::new(Mutex::new(system)),
        })
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/server", get(server::show))
        .route("/api/apps", get(apps::list).post(apps::create))
        .route("/api/apps/{id}", delete(apps::remove))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

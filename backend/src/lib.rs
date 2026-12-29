mod apps;
mod auth;
mod error;
mod server;
mod users;

use std::{
    error::Error,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router, middleware,
    routing::{delete, get, patch, post},
};
use sqlx::PgPool;
use sysinfo::System;
use tower_http::trace::TraceLayer;

#[derive(Clone)]
pub struct AppState {
    pub(crate) db: PgPool,
    pub(crate) passwords: auth::Passwords,
    /// Kept between requests because CPU usage is measured since the last refresh.
    pub(crate) system: Arc<Mutex<System>>,
}

impl AppState {
    /// Runs pending migrations and prepares the shared state.
    pub async fn new(db: PgPool) -> Result<Self, Box<dyn Error>> {
        sqlx::migrate!().run(&db).await?;
        let mut system = System::new()?;
        system.refresh_cpu_usage();
        Ok(Self {
            db,
            passwords: auth::Passwords::new().map_err(|error| error.to_string())?,
            system: Arc::new(Mutex::new(system)),
        })
    }
}

pub fn router(state: AppState) -> Router {
    let public = Router::new()
        .route("/api/health", get(health))
        .route("/api/session", get(auth::status))
        .route("/api/setup", post(users::setup))
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout));

    let admin = Router::new()
        .route("/api/users", get(users::list).post(users::create))
        .route(
            "/api/users/{id}",
            patch(users::set_role).delete(users::remove),
        )
        .route_layer(middleware::from_fn(auth::require_admin));

    // The login check wraps the admin routes too, so it runs before the admin check.
    let private = Router::new()
        .route("/api/server", get(server::show))
        .route("/api/apps", get(apps::list).post(apps::create))
        .route("/api/apps/{id}", delete(apps::remove))
        .merge(admin)
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_login,
        ));

    public
        .merge(private)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

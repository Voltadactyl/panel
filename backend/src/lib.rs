mod account;
mod apps;
mod auth;
mod error;
mod mail;
mod server;
mod users;

use std::{
    error::Error,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router, middleware,
    routing::{delete, get, patch, post, put},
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
        .route("/api/signup", post(users::sign_up))
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout));

    let admin = Router::new()
        .route("/api/users", get(users::list).post(users::create))
        .route(
            "/api/users/{id}",
            patch(users::set_role).delete(users::remove),
        )
        .route("/api/settings", get(mail::show))
        .route("/api/settings/signup", put(mail::set_signup))
        .route("/api/settings/smtp", put(mail::set_smtp))
        .route("/api/settings/smtp/test", post(mail::test))
        .route_layer(middleware::from_fn(auth::require_admin));

    let panel = Router::new()
        .route("/api/server", get(server::show))
        .route("/api/apps", get(apps::list).post(apps::create))
        .route("/api/apps/{id}", delete(apps::remove))
        .merge(admin)
        .route_layer(middleware::from_fn(auth::require_confirmed));

    // Your own account, which also has to work while its email isn't confirmed yet.
    let account = Router::new()
        .route("/api/account/profile", put(account::set_profile))
        .route("/api/account/password", put(account::set_password))
        .route("/api/account/email", put(account::set_email))
        .route(
            "/api/account/confirmation",
            get(account::confirmation).post(account::confirm),
        )
        .route("/api/account/confirmation/send", post(account::resend_code));

    // The login check is the outermost layer, so it runs before the checks inside.
    let private = panel
        .merge(account)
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

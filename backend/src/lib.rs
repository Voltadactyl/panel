mod account;
mod activity;
mod allocations;
mod api_keys;
mod auth;
mod databases;
mod disk;
mod docker;
mod error;
mod files;
mod github;
mod mail;
mod mcp;
mod nodes;
mod schedules;
mod server;
mod services;
mod sftp;
mod templates;
mod terminal;
mod tunnel;
mod users;

use std::{
    error::Error,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, patch, post, put},
};
use sqlx::PgPool;
use sysinfo::System;
use tokio::net::TcpListener;
use tower_http::trace::TraceLayer;

#[derive(Clone)]
pub struct AppState {
    pub(crate) db: PgPool,
    pub(crate) passwords: auth::Passwords,
    /// Kept between requests because CPU usage is measured since the last refresh.
    pub(crate) system: Arc<Mutex<System>>,
    pub(crate) nodes: Arc<nodes::Nodes>,
    pub(crate) runtime: Arc<services::Runtime>,
    pub(crate) tickets: Arc<terminal::Tickets>,
}

impl AppState {
    /// Runs pending migrations and prepares the shared state.
    pub async fn new(db: PgPool) -> Result<Self, Box<dyn Error>> {
        sqlx::migrate!().run(&db).await?;
        let nodes = nodes::Nodes::load(&db).await?;
        let mut system = System::new()?;
        system.refresh_cpu_usage();
        Ok(Self {
            db,
            passwords: auth::Passwords::new().map_err(|error| error.to_string())?,
            system: Arc::new(Mutex::new(system)),
            nodes: Arc::new(nodes),
            runtime: Arc::default(),
            tickets: Arc::default(),
        })
    }
}

/// Keeps the panel connected to its nodes. Runs until the panel stops.
pub async fn watch_nodes(state: AppState) {
    nodes::stay_connected(state).await;
}

/// Deploys new commits of services that are built from GitHub. Runs until the panel stops.
pub async fn watch_github(state: AppState) {
    services::deploy_new_commits(state).await;
}

/// Stops services that use too much disk space. Runs until the panel stops.
pub async fn watch_disks(state: AppState) {
    services::limit_disks(state).await;
}

/// Does what people scheduled. Runs until the panel stops.
pub async fn watch_schedules(state: AppState) {
    schedules::keep_running(state).await;
}

/// Serves files over SFTP. Runs until the panel stops.
pub async fn serve_sftp(state: AppState) {
    // The rest of the panel works without it.
    if let Err(error) = sftp::serve(state).await {
        tracing::error!(%error, "couldn't serve SFTP");
    }
}

/// Like [`serve_sftp`], on a port that's already open.
pub async fn serve_sftp_on(state: AppState, listener: TcpListener) {
    if let Err(error) = sftp::serve_on(state, listener).await {
        tracing::error!(%error, "couldn't serve SFTP");
    }
}

pub fn router(state: AppState) -> Router {
    let public = Router::new()
        .route("/api/health", get(health))
        .route("/api/session", get(auth::status))
        .route("/api/setup", post(users::setup))
        .route("/api/signup", post(users::sign_up))
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout))
        // Checks its own single-use ticket, because browsers can't send a login token here.
        .route("/api/terminal", get(terminal::open))
        // Checks the API key itself, because read-only keys can also use it.
        .route("/api/mcp", post(mcp::answer));

    // What an admin has to do in person, because an API key isn't enough.
    let in_person = Router::new()
        .route("/api/users", get(users::list).post(users::create))
        .route(
            "/api/users/{id}",
            patch(users::set_role).delete(users::remove),
        )
        .route("/api/settings", get(mail::show))
        .route("/api/settings/signup", put(mail::set_signup))
        .route("/api/settings/smtp", put(mail::set_smtp))
        .route("/api/settings/smtp/test", post(mail::test))
        .route("/api/services/{id}/terminal", post(terminal::ticket))
        .route("/api/keys", get(api_keys::list).post(api_keys::create))
        .route("/api/keys/{id}", delete(api_keys::remove))
        .route_layer(middleware::from_fn(auth::require_person));

    let admin = Router::new()
        .merge(in_person)
        .route("/api/nodes", post(nodes::create))
        .route("/api/nodes/key", get(nodes::key))
        .route("/api/nodes/{id}", delete(nodes::remove))
        .route("/api/nodes/{id}/allocations", post(allocations::create))
        .route(
            "/api/nodes/{id}/allocations/{port}",
            delete(allocations::remove),
        )
        .route("/api/allocations", get(allocations::list))
        .route("/api/activity", get(activity::list))
        .route("/api/templates", get(templates::list))
        .route("/api/services", post(services::create))
        .route(
            "/api/services/{id}",
            get(services::show).delete(services::remove),
        )
        .route("/api/services/{id}/access", put(services::set_access))
        .route("/api/services/{id}/settings", put(services::set_settings))
        .route("/api/services/{id}/source", put(services::set_source))
        .route("/api/services/{id}/deploy", post(services::deploy))
        .route("/api/services/{id}/start", post(services::start))
        .route("/api/services/{id}/reinstall", post(services::reinstall))
        .route(
            "/api/services/{id}/databases",
            get(databases::list).post(databases::create),
        )
        .route(
            "/api/services/{id}/databases/{database}",
            delete(databases::remove),
        )
        .route(
            "/api/services/{id}/files",
            get(files::list).delete(files::remove),
        )
        .route(
            "/api/services/{id}/files/text",
            get(files::read).put(files::write),
        )
        .route("/api/services/{id}/files/folder", post(files::make_folder))
        .route("/api/services/{id}/files/rename", post(files::rename))
        .route(
            "/api/services/{id}/files/content",
            get(files::download)
                .post(files::upload)
                .layer(DefaultBodyLimit::disable()),
        )
        .route(
            "/api/services/{id}/schedules",
            get(schedules::list).post(schedules::create),
        )
        .route(
            "/api/services/{id}/schedules/{schedule}",
            delete(schedules::remove),
        )
        .route("/api/services/{id}/command", post(services::command))
        .route("/api/services/{id}/move", post(services::move_to))
        .route("/api/services/{id}/suspend", post(services::suspend))
        .route("/api/services/{id}/unsuspend", post(services::unsuspend))
        .route("/api/services/{id}/stop", post(services::stop))
        .route("/api/services/{id}/restart", post(services::restart))
        .route("/api/services/{id}/logs", get(services::logs))
        .route_layer(middleware::from_fn(auth::require_admin));

    let panel = Router::new()
        .route("/api/server", get(server::show))
        .route("/api/nodes", get(nodes::list))
        .route("/api/services", get(services::list))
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
        .route("/api/account/confirmation/send", post(account::resend_code))
        .route_layer(middleware::from_fn(auth::require_person));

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

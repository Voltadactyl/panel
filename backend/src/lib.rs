mod account;
mod activity;
mod addons;
mod allocations;
mod api_keys;
mod auth;
mod backups;
mod branding;
mod buckets;
mod captcha;
mod compose;
mod databases;
mod disk;
mod dns;
mod docker;
mod eggs;
mod error;
mod file_tasks;
mod files;
mod github;
mod mail;
mod mcp;
mod members;
mod nodes;
mod password_reset;
mod pictures;
mod players;
mod properties;
mod recipes;
mod registries;
mod remote;
mod schedules;
mod secrets;
mod server;
mod services;
mod sftp;
mod templates;
mod terminal;
mod tunnel;
mod two_factor;
pub mod updates;
mod usage;
mod users;
mod wings;

use std::{
    collections::HashMap,
    error::Error,
    sync::{Arc, Mutex},
    time::Duration,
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

pub use usage::Before;

#[derive(Clone)]
pub struct AppState {
    pub(crate) db: PgPool,
    pub(crate) passwords: auth::Passwords,
    /// Kept between requests because CPU usage is measured since the last refresh.
    pub(crate) system: Arc<Mutex<System>>,
    pub(crate) nodes: Arc<nodes::Nodes>,
    pub(crate) runtime: Arc<services::Runtime>,
    pub(crate) tickets: Arc<terminal::Tickets>,
    pub(crate) file_tasks: Arc<file_tasks::Tasks>,
    pub(crate) dns: Arc<dns::Dns>,
    pub(crate) http: reqwest::Client,
    pub(crate) updates: Arc<updates::Updates>,
    pub sites: Arc<Sites>,
}

/// Other websites that the panel uses.
pub struct Sites {
    pub modrinth: String,
    pub hangar: String,
    pub spiget: String,
    /// Where to check the answers to a captcha, by its provider.
    pub captcha: HashMap<String, String>,
    pub cloudflare: String,
    /// Where to look up names, in Cloudflare's JSON form.
    pub dns: String,
    /// A page that says which address it's visited from.
    pub trace: String,
    /// What says which release of the panel is the newest, and where its images are.
    pub releases: String,
    pub image: String,
    /// Whether files can also be downloaded from the panel's own network. Only for tests.
    pub allow_private: bool,
}

impl Default for Sites {
    fn default() -> Self {
        Self {
            modrinth: "https://api.modrinth.com".into(),
            hangar: "https://hangar.papermc.io".into(),
            spiget: "https://api.spiget.org".into(),
            captcha: captcha::sites(),
            cloudflare: "https://api.cloudflare.com/client/v4".into(),
            dns: "https://cloudflare-dns.com/dns-query".into(),
            trace: "https://www.cloudflare.com/cdn-cgi/trace".into(),
            // Someone with their own version of the panel can use their own releases.
            releases: std::env::var("VOLTADACTYL_RELEASES").unwrap_or_else(|_| {
                "https://api.github.com/repos/Voltadactyl/panel/releases/latest".into()
            }),
            image: std::env::var("VOLTADACTYL_IMAGE")
                .unwrap_or_else(|_| "ghcr.io/voltadactyl/panel".into()),
            allow_private: false,
        }
    }
}

impl AppState {
    /// Runs pending migrations and prepares the shared state.
    pub async fn new(db: PgPool) -> Result<Self, Box<dyn Error>> {
        sqlx::migrate!().run(&db).await?;
        secrets::unlock(&db)
            .await
            .map_err(|error| -> Box<dyn Error> { error })?;
        eggs::defaults::add(&db).await?;
        let mut system = System::new()?;
        system.refresh_cpu_usage();
        // The rest of the panel already uses ring, and the newer one needs more to build it.
        #[expect(deprecated)]
        let crypto = rustls::crypto::ring::default_provider();
        // Fails if there already is one, which is just as good.
        let _ = crypto.install_default();
        let nodes = nodes::Nodes::load(&db).await?;
        let http = http().build()?;
        Ok(Self {
            db,
            passwords: auth::Passwords::new().map_err(|error| error.to_string())?,
            system: Arc::new(Mutex::new(system)),
            nodes: Arc::new(nodes),
            runtime: Arc::default(),
            tickets: Arc::default(),
            file_tasks: Arc::default(),
            dns: Arc::default(),
            http,
            updates: Arc::default(),
            sites: Arc::default(),
        })
    }
}

/// How the panel visits other websites.
fn http() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent(concat!(
            "Voltadactyl/panel/",
            env!("CARGO_PKG_VERSION"),
            " (github.com/Voltadactyl/panel)"
        ))
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
}

/// Gives an account a new password, for someone at the server who can't log in anymore.
pub async fn reset_password(db: &PgPool, username: &str) -> Result<String, Box<dyn Error>> {
    match password_reset::rescue(db, username).await {
        Ok(Some(password)) => Ok(password),
        Ok(None) => Err(format!("there's no account called {username}").into()),
        Err(error) => Err(error.to_string().into()),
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

/// Measures what services use every minute. Runs until the panel stops.
pub async fn watch_usage(state: AppState) {
    usage::watch(state).await;
}

/// Measures what services used since the last time.
pub async fn measure_usage(state: &AppState, before: &mut Before) {
    if let Err(error) = usage::measure(state, before).await {
        tracing::error!(?error, "couldn't save what services use");
    }
}

/// Keeps the DNS records of game servers up to date. Runs until the panel stops.
pub async fn watch_dns(state: AppState) {
    dns::watch(state).await;
}

/// Looks for new versions of the panel. Runs until the panel stops.
pub async fn watch_updates(state: AppState) {
    updates::watch(state).await;
}

/// Stops services that use too much disk space. Runs until the panel stops.
pub async fn watch_disks(state: AppState) {
    services::limit_disks(state).await;
}

/// Lets services go on that were frozen for a backup when the panel stopped.
pub async fn recover_backups(state: AppState) {
    backups::recover(state).await;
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
        .route("/api/logo", get(branding::logo))
        .route("/api/setup", post(users::setup))
        .route("/api/signup", post(users::sign_up))
        .route("/api/login", post(auth::login))
        .route("/api/login/code", post(two_factor::log_in))
        .route("/api/password/forgot", post(password_reset::forgot))
        .route("/api/password/reset", post(password_reset::reset))
        .route("/api/logout", post(auth::logout))
        // Checks its own single-use ticket, because browsers can't send a login token here.
        .route("/api/terminal", get(terminal::open))
        // Checks the API key itself, because read-only keys can also use it.
        .route("/api/mcp", post(mcp::answer))
        .merge(for_wings());

    // What an admin has to do in person, because an API key isn't enough.
    let in_person = Router::new()
        .route("/api/users", get(users::list).post(users::create))
        .route(
            "/api/users/{id}",
            patch(users::set_role).delete(users::remove),
        )
        .route("/api/users/{id}/code", post(password_reset::make_code))
        .route(
            "/api/users/{id}/two-factor",
            delete(two_factor::disable_for),
        )
        .route("/api/settings", get(mail::show))
        .route("/api/settings/signup", put(mail::set_signup))
        .route("/api/settings/smtp", put(mail::set_smtp))
        .route("/api/settings/smtp/test", post(mail::test))
        .route("/api/settings/captcha", put(captcha::set))
        .route("/api/settings/name", put(branding::set_name))
        .route("/api/update", get(updates::show).post(updates::begin))
        .route("/api/update/check", post(updates::check))
        .route(
            "/api/settings/logo",
            put(branding::set_logo).delete(branding::remove_logo),
        )
        .route("/api/domains", get(dns::list).post(dns::create))
        .route("/api/domains/{id}", delete(dns::remove))
        .route(
            "/api/services/{id}/address",
            get(dns::show_address).put(dns::set_address),
        )
        .route(
            "/api/registries",
            get(registries::list).post(registries::create),
        )
        .route("/api/registries/{id}", delete(registries::remove))
        .route("/api/buckets", get(buckets::list).post(buckets::create))
        .route("/api/buckets/{id}", delete(buckets::remove))
        .route("/api/nodes/{id}/bucket", put(buckets::choose))
        // The config has the node's token.
        .route("/api/nodes/{id}/wings", get(nodes::show_wings))
        .route(
            "/api/services/{id}/members",
            get(members::list).put(members::set),
        )
        .route("/api/services/{id}/members/{user}", delete(members::remove))
        .route("/api/keys", get(api_keys::list).post(api_keys::create))
        .route("/api/keys/{id}", delete(api_keys::remove))
        .route_layer(middleware::from_fn(auth::require_person));

    let admin = Router::new()
        .merge(in_person)
        .route("/api/nodes/wings", post(nodes::create_wings))
        .route("/api/nodes/{id}", delete(nodes::remove))
        .route("/api/nodes/{id}/allocations", post(allocations::create))
        .route(
            "/api/nodes/{id}/allocations/{port}",
            delete(allocations::remove),
        )
        .route("/api/allocations", get(allocations::list))
        .route("/api/activity", get(activity::list))
        .route("/api/templates", get(templates::list))
        .route("/api/eggs", get(eggs::list).post(eggs::create))
        .route(
            "/api/eggs/{id}",
            get(eggs::show).put(eggs::update).delete(eggs::remove),
        )
        .route("/api/eggs/{id}/file", get(eggs::export))
        .route("/api/eggs/{id}/group", put(eggs::set_group))
        .route("/api/services", post(services::create))
        .route("/api/services/{id}", delete(services::remove))
        .route("/api/services/{id}/access", put(services::set_access))
        .route("/api/services/{id}/settings", put(services::set_settings))
        .route("/api/services/{id}/source", put(services::set_source))
        .route("/api/services/{id}/deploy", post(services::deploy))
        .route(
            "/api/services/{id}/deploys/{deploy}",
            post(services::roll_back),
        )
        .route("/api/services/{id}/compose", put(services::set_compose))
        .route("/api/services/{id}/reinstall", post(services::reinstall))
        .route("/api/services/{id}/move", post(services::move_to))
        .route("/api/services/{id}/suspend", post(services::suspend))
        .route("/api/services/{id}/unsuspend", post(services::unsuspend))
        .route_layer(middleware::from_fn(auth::require_admin));

    // What an admin can let others do with a service.
    let members = Router::new()
        .merge(allowed(&state, members::SEE, seeing()))
        .merge(allowed(&state, "power", power()))
        .merge(allowed(&state, "console", console()))
        .merge(allowed(&state, "files", service_files()))
        .merge(allowed(&state, "software", software()))
        .merge(allowed(&state, "backups", service_backups()))
        .merge(allowed(&state, "schedules", service_schedules()))
        .merge(allowed(&state, "databases", service_databases()))
        .merge(allowed(&state, "activity", service_activity()));

    let panel = Router::new()
        .route("/api/server", get(server::show))
        .route("/api/nodes", get(nodes::list))
        .route("/api/services", get(services::list))
        .merge(admin)
        .merge(members)
        .route_layer(middleware::from_fn(auth::require_confirmed));

    // Your own account, which also has to work while its email isn't confirmed yet.
    let account = Router::new()
        .route("/api/account/profile", put(account::set_profile))
        .route("/api/account/password", put(account::set_password))
        .route(
            "/api/account/picture",
            put(pictures::set).delete(pictures::remove),
        )
        .route("/api/users/{id}/picture", get(pictures::show))
        .route(
            "/api/account/two-factor",
            post(two_factor::start)
                .put(two_factor::enable)
                .delete(two_factor::disable),
        )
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

/// Only lets accounts through that have this permission for the service.
fn allowed(state: &AppState, need: &'static str, routes: Router<AppState>) -> Router<AppState> {
    routes.route_layer(middleware::from_fn_with_state(
        (state.clone(), need),
        members::require,
    ))
}

/// What Wings asks. Each of these checks the token of its node.
fn for_wings() -> Router<AppState> {
    Router::new()
        .route("/api/remote/servers", get(remote::servers))
        .route("/api/remote/servers/reset", post(remote::reset))
        .route("/api/remote/servers/{server}", get(remote::server))
        .route(
            "/api/remote/servers/{server}/install",
            get(remote::script).post(remote::installed),
        )
        .route("/api/remote/backups/{backup}", post(remote::backed_up))
        .route(
            "/api/remote/backups/{backup}/restore",
            post(remote::restored),
        )
        .route(
            "/api/remote/backups/{backup}/deletion",
            post(remote::ignore),
        )
        .route("/api/remote/activity", post(remote::ignore))
        .route("/api/remote/sftp/auth", post(remote::sftp))
}

fn seeing() -> Router<AppState> {
    Router::new().route("/api/services/{id}", get(services::show))
}

fn power() -> Router<AppState> {
    Router::new()
        .route("/api/services/{id}/start", post(services::start))
        .route("/api/services/{id}/stop", post(services::stop))
        .route("/api/services/{id}/restart", post(services::restart))
}

fn console() -> Router<AppState> {
    Router::new()
        .route("/api/services/{id}/terminal", post(terminal::ticket))
        .route_layer(middleware::from_fn(auth::require_person))
        .route("/api/services/{id}/logs", get(services::logs))
        .route("/api/services/{id}/usage", get(usage::show))
        .route("/api/services/{id}/command", post(services::command))
        .route(
            "/api/services/{id}/players",
            get(players::show).post(players::change),
        )
}

fn service_files() -> Router<AppState> {
    Router::new()
        .route(
            "/api/services/{id}/files",
            get(files::list).delete(files::remove),
        )
        .route(
            "/api/services/{id}/files/text",
            get(files::read).put(files::write),
        )
        .route(
            "/api/services/{id}/properties",
            get(properties::show).put(properties::save),
        )
        .route("/api/services/{id}/files/folder", post(files::make_folder))
        .route("/api/services/{id}/files/rename", post(files::rename))
        .route("/api/services/{id}/files/task", get(file_tasks::show))
        .route("/api/services/{id}/files/zip", post(file_tasks::zip))
        .route("/api/services/{id}/files/unzip", post(file_tasks::unzip))
        .route("/api/services/{id}/files/fetch", post(file_tasks::fetch))
        .route("/api/services/{id}/files/search", get(file_tasks::search))
        .route(
            "/api/services/{id}/files/content",
            get(files::download)
                .post(files::upload)
                .layer(DefaultBodyLimit::disable()),
        )
}

fn software() -> Router<AppState> {
    Router::new()
        .route(
            "/api/services/{id}/software",
            get(addons::show).put(addons::set_software),
        )
        .route("/api/services/{id}/software/search", get(addons::search))
        .route(
            "/api/services/{id}/software/modpack",
            post(addons::set_modpack),
        )
        .route(
            "/api/services/{id}/software/addons",
            post(addons::install).delete(addons::remove),
        )
}

fn service_backups() -> Router<AppState> {
    Router::new()
        .route(
            "/api/services/{id}/backups",
            get(backups::list).post(backups::create),
        )
        .route(
            "/api/services/{id}/backups/{backup}",
            get(backups::download).delete(backups::remove),
        )
        .route(
            "/api/services/{id}/backups/{backup}/restore",
            post(backups::restore),
        )
}

fn service_schedules() -> Router<AppState> {
    Router::new()
        .route(
            "/api/services/{id}/schedules",
            get(schedules::list).post(schedules::create),
        )
        .route(
            "/api/services/{id}/schedules/{schedule}",
            put(schedules::update).delete(schedules::remove),
        )
}

fn service_databases() -> Router<AppState> {
    Router::new()
        .route(
            "/api/services/{id}/databases",
            get(databases::list).post(databases::create),
        )
        .route(
            "/api/services/{id}/databases/{database}",
            delete(databases::remove),
        )
}

fn service_activity() -> Router<AppState> {
    Router::new().route("/api/services/{id}/activity", get(activity::of_service))
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

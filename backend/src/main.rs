use std::{env, error::Error};

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tokio::net::TcpListener;
use voltadactyl::{
    AppState, recover_backups, reset_password, router, serve_sftp, updates, watch_disks, watch_dns,
    watch_github, watch_nodes, watch_schedules, watch_updates, watch_usage,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt::init();

    // The frontend is the only client, so this only listens on the same machine by default.
    let addr = env::var("VOLTADACTYL_ADDR").unwrap_or_else(|_| "127.0.0.1:4000".into());

    // Without DATABASE_URL, the standard PGHOST, PGUSER, PGPASSWORD and PGDATABASE apply.
    let options: PgConnectOptions = match env::var("DATABASE_URL") {
        Ok(url) => url.parse()?,
        Err(_) => PgConnectOptions::new(),
    };
    let arguments: Vec<String> = env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    // The panel starts itself like this to update. This can't be connected to the database, because
    // Postgres only copies one that nobody uses.
    if let ["replace", panel, image] = arguments[..] {
        let docker = bollard::Docker::connect_with_local_defaults()?;
        let docker = docker.negotiate_version().await?;
        return Ok(updates::replace(&docker, &options, panel, image).await?);
    }
    let db = PgPoolOptions::new()
        .connect_with(options)
        .await
        .map_err(|error| format!("couldn't connect to Postgres: {error}"))?;
    match arguments[..] {
        [] => {}
        ["reset-password", username] => {
            let password = reset_password(&db, username).await?;
            println!("Log in as {username} with this password, and change it: {password}");
            return Ok(());
        }
        _ => return Err("use it like this: voltadactyl reset-password USERNAME".into()),
    }
    let state = AppState::new(db).await?;
    tokio::spawn(watch_nodes(state.clone()));
    tokio::spawn(watch_github(state.clone()));
    tokio::spawn(watch_disks(state.clone()));
    tokio::spawn(watch_usage(state.clone()));
    tokio::spawn(watch_dns(state.clone()));
    tokio::spawn(recover_backups(state.clone()));
    tokio::spawn(watch_schedules(state.clone()));
    tokio::spawn(watch_updates(state.clone()));
    tokio::spawn(serve_sftp(state.clone()));

    let listener = TcpListener::bind(&addr).await?;
    tracing::info!("listening on http://{}", listener.local_addr()?);
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

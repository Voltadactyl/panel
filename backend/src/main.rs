use std::{env, error::Error};

use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use tokio::net::TcpListener;
use voltadactyl::{AppState, router};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt::init();

    // The API has no authentication yet, so it only listens on this machine by default.
    let addr = env::var("VOLTADACTYL_ADDR").unwrap_or_else(|_| "127.0.0.1:4000".into());
    let db_path = env::var("VOLTADACTYL_DB").unwrap_or_else(|_| "voltadactyl.db".into());

    let options = SqliteConnectOptions::new()
        .filename(&db_path)
        .create_if_missing(true);
    let db = SqlitePoolOptions::new().connect_with(options).await?;
    let state = AppState::new(db).await?;

    let listener = TcpListener::bind(&addr).await?;
    tracing::info!("listening on http://{}", listener.local_addr()?);
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

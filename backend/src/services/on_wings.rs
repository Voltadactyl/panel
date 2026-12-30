//! Game servers from eggs on nodes that run Wings.

use serde_json::{Value, json};

use super::{COLUMNS, INSTALL_TIME, MOST_LOG, Row};
use crate::{
    AppState, docker,
    eggs::Egg,
    error::ApiError,
    wings::{Wings, short},
};

/// The services from eggs on a node, or only the one that Wings knows by this id.
async fn load(state: &AppState, node: i64, server: Option<&str>) -> Result<Vec<Row>, ApiError> {
    let query = format!(
        "SELECT {COLUMNS} FROM services
         WHERE node_id = $1 AND egg IS NOT NULL AND ($2 IS NULL OR container = $2)"
    );
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(node)
        .bind(server)
        .fetch_all(&state.db)
        .await?)
}

/// Everything that Wings wants to know about the servers of its node, or about one of them.
pub async fn for_wings(
    state: &AppState,
    node: i64,
    server: Option<&str>,
) -> Result<Vec<Value>, ApiError> {
    let rows = load(state, node, server).await?;
    Ok(rows.iter().filter_map(describe).collect())
}

pub async fn egg_for_wings(
    state: &AppState,
    node: i64,
    server: &str,
) -> Result<Option<Egg>, ApiError> {
    let row = load(state, node, Some(server)).await?.pop();
    Ok(row.and_then(|row| row.egg).map(|egg| egg.0))
}

/// The id, name and server of the service that someone means with the first part of its id.
pub async fn by_short(
    state: &AppState,
    node: i64,
    text: &str,
) -> Result<Option<(i64, String, String)>, ApiError> {
    let mut rows = load(state, node, None).await?;
    rows.retain(|row| short(&row.container) == text);
    let row = rows.pop().filter(|_| rows.is_empty());
    Ok(row.map(|row| (row.id, row.name, row.container)))
}

fn describe(row: &Row) -> Option<Value> {
    let egg = row.egg.as_ref()?;
    let mut env = row.egg_env(egg);
    let process = egg.for_wings(&env);
    let invocation = env.remove("STARTUP");
    let mut ports = row.extra_ports.clone();
    ports.push(row.port);
    Some(json!({
        "uuid": row.container,
        "settings": {
            "uuid": row.container,
            "meta": { "name": row.name, "description": "" },
            "suspended": row.suspended,
            "invocation": invocation,
            "skip_egg_scripts": egg.install.is_none(),
            "environment": env,
            "labels": {},
            "allocations": {
                "force_outgoing_ip": false,
                "default": { "ip": "0.0.0.0", "port": row.port },
                "mappings": { "0.0.0.0": ports },
            },
            "build": {
                "memory_limit": row.memory_mb.unwrap_or(0),
                "swap": 0,
                "io_weight": 500,
                // In percent of one core.
                "cpu_limit": row.cpu_millis.unwrap_or(0) / 10,
                "disk_space": row.disk_mb.unwrap_or(0),
                "threads": null,
                "oom_disabled": false,
            },
            "mounts": [],
            "egg": { "id": row.container, "file_denylist": egg.denylist() },
            "container": { "image": row.image },
        },
        "process_configuration": process,
    }))
}

/// Starts a game, and installs it first if it isn't yet.
pub async fn launch(state: &AppState, wings: &Wings, row: &Row) -> Result<(), String> {
    let server = &row.container;
    let egg = row.egg.as_ref().ok_or("Wings only runs game servers.")?;
    if !row.installed || wings.server(server).await?.is_none() {
        let mut log = String::new();
        let mut show = |line: &str| {
            log.push_str(&docker::plain(line));
            log.push('\n');
            if log.len() > MOST_LOG {
                log.drain(..log.ceil_char_boundary(log.len() / 2));
            }
            state.runtime.installs().insert(row.id, log.clone());
        };
        state.runtime.installs().insert(row.id, String::new());
        wings.install(server, INSTALL_TIME, &mut show).await?;
    }
    if egg.needs_eula {
        wings.write(server, "eula.txt", "eula=true\n").await?;
    }
    wings.start(server).await
}

/// Lets a server use what was just saved about it.
pub async fn apply(wings: &Wings, row: &Row) -> Result<(), String> {
    let server = &row.container;
    let was_running = wings.is_running(server).await?;
    if was_running {
        wings.stop(server).await?;
    }
    wings.sync(server).await?;
    if was_running && !row.suspended {
        wings.start(server).await?;
    }
    Ok(())
}

/// Deletes the files of a server that's going to be installed again.
pub async fn empty(wings: &Wings, server: &str) -> Result<(), String> {
    if wings.server(server).await?.is_none() {
        return Ok(());
    }
    wings.stop(server).await?;
    wings.empty(server).await?;
    Ok(())
}

/// Whether an egg can only run on Wings, because the panel has a node with that.
pub fn check(egg: Option<&Egg>, is_wings: bool, has_wings: bool) -> Result<(), ApiError> {
    match (egg, is_wings) {
        (None, true) => Err(ApiError::Conflict(
            "This node runs Wings, which only runs game servers from eggs. Choose another node.",
        )),
        (Some(_), false) if has_wings => Err(ApiError::Conflict(
            "Game servers from eggs run on Wings. Choose a node that has it.",
        )),
        _ => Ok(()),
    }
}

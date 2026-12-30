//! Gives a service its own database on a database service of the same node.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    activity::Log,
    auth::random_hex,
    docker,
    error::ApiError,
    secrets::Sealed,
    templates::{self, Detail},
};

const GONE: &str = "This service no longer exists.";

#[derive(sqlx::FromRow)]
struct Host {
    node_id: i64,
    name: String,
    container: String,
    template: String,
}

impl Host {
    async fn find(state: &AppState, id: i64) -> Result<Self, ApiError> {
        sqlx::query_as("SELECT node_id, name, container, template FROM services WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound(GONE))
    }

    /// Runs SQL as the database's administrator.
    async fn run(&self, state: &AppState, sql: String) -> Result<(), ApiError> {
        // A database only listens on the network once it's completely set up.
        let client = match self.template.as_str() {
            "postgres" => {
                "psql -h 127.0.0.1 -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\" -qv ON_ERROR_STOP=1"
            }
            "mysql" => "MYSQL_PWD=\"$MYSQL_ROOT_PASSWORD\" mysql -h 127.0.0.1 -u root",
            "mariadb" => "MYSQL_PWD=\"$MARIADB_ROOT_PASSWORD\" mariadb -h 127.0.0.1 -u root",
            _ => return Err(ApiError::Invalid("Choose a database service.")),
        };
        let docker = state.nodes.docker(self.node_id).await?;
        // Passwords would be visible to others on the server as an argument.
        let script = format!("printf '%s' \"$SQL\" | {client}");
        docker::run(
            &docker,
            &self.container,
            &script,
            vec![format!("SQL={sql}")],
        )
        .await
        .map(drop)
        .map_err(|reason| {
            ApiError::Docker(format!("The database service {} said: {reason}", self.name))
        })
    }

    /// Makes a user and a database that only this user can open.
    ///
    /// The names only have letters, digits and underscores, and the password is hexadecimal.
    async fn create(&self, state: &AppState, name: &str, password: &str) -> Result<(), ApiError> {
        let (user, database) = if self.template == "postgres" {
            (
                format!("CREATE ROLE \"{name}\" LOGIN PASSWORD '{password}';"),
                format!(
                    "CREATE DATABASE \"{name}\" OWNER \"{name}\";
                     REVOKE ALL ON DATABASE \"{name}\" FROM PUBLIC;"
                ),
            )
        } else {
            (
                format!("CREATE USER '{name}'@'%' IDENTIFIED BY '{password}';"),
                // An underscore would match any character here.
                format!(
                    "CREATE DATABASE `{name}`; GRANT ALL ON `{}`.* TO '{name}'@'%';",
                    name.replace('_', "\\_")
                ),
            )
        };
        self.run(state, user).await?;
        let made = self.run(state, database).await;
        if made.is_err() {
            // Not the database, because one that was already there belongs to someone else.
            let _ = self.run(state, self.drop_user(name)).await;
        }
        made
    }

    fn drop_user(&self, name: &str) -> String {
        if self.template == "postgres" {
            format!("DROP ROLE IF EXISTS \"{name}\";")
        } else {
            format!("DROP USER IF EXISTS '{name}'@'%';")
        }
    }

    async fn drop(&self, state: &AppState, name: &str) -> Result<(), ApiError> {
        let database = if self.template == "postgres" {
            format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE);")
        } else {
            format!("DROP DATABASE IF EXISTS `{name}`;")
        };
        let sql = format!("{database} {}", self.drop_user(name));
        self.run(state, sql).await
    }
}

#[derive(Serialize)]
pub struct Database {
    id: i64,
    name: String,
    /// The name of the service it's on.
    host: String,
    /// Whether both are on the same node, so that the service can reach it.
    reachable: bool,
    connection: Vec<Detail>,
}

/// A service that can have databases for others.
#[derive(Serialize, sqlx::FromRow)]
pub struct Choice {
    id: i64,
    name: String,
}

#[derive(Serialize)]
pub struct Databases {
    databases: Vec<Database>,
    hosts: Vec<Choice>,
}

pub async fn list(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Databases>, ApiError> {
    let service = Host::find(&state, id).await?;
    let rows: Vec<(i64, String, Sealed, String, i32, String, i64)> = sqlx::query_as(
        "SELECT databases.id, databases.name, password, services.name, port, template, node_id
         FROM databases JOIN services ON services.id = host_id
         WHERE service_id = $1 ORDER BY databases.id",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let databases = rows
        .into_iter()
        .map(
            |(id, name, password, host, port, template, node)| Database {
                id,
                reachable: node == service.node_id,
                connection: templates::database(&template, &host, port, &name, &password),
                name,
                host,
            },
        )
        .collect();
    let hosts = sqlx::query_as(
        "SELECT id, name FROM services
         WHERE node_id = $1 AND id != $2 AND template IN ('postgres', 'mysql', 'mariadb')
         ORDER BY name",
    )
    .bind(service.node_id)
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Databases { databases, hosts }))
}

#[derive(Deserialize)]
pub struct New {
    host_id: i64,
    name: String,
}

pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<New>,
) -> Result<StatusCode, ApiError> {
    let name = new.name.trim();
    // MySQL allows 32 characters for a username, including what's put in front below.
    let name_ok = (1..=16).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !name_ok {
        return Err(ApiError::Invalid(
            "Use 1 to 16 lowercase letters, digits and underscores for the name.",
        ));
    }
    let service = Host::find(&state, id).await?;
    let host = Host::find(&state, new.host_id).await?;
    if new.host_id == id || host.node_id != service.node_id {
        return Err(ApiError::Invalid(
            "Choose a database service on the same node.",
        ));
    }
    let name = format!("s{id}_{name}");
    let password = random_hex(16)?;

    // Only saved if making it works.
    let mut transaction = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO databases (service_id, host_id, name, password) VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(new.host_id)
    .bind(&name)
    .bind(Sealed(password.clone()))
    .execute(&mut *transaction)
    .await
    .map_err(|error| {
        ApiError::unique(error, "This service already has a database with this name.")
    })?;
    host.create(&state, &name, &password).await?;
    transaction.commit().await?;
    log.write("Added database", &format!("{name} for {}", service.name))
        .await;
    Ok(StatusCode::CREATED)
}

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path((id, database)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    let service = Host::find(&state, id).await?;
    let found: Option<(i64, String)> =
        sqlx::query_as("SELECT host_id, name FROM databases WHERE id = $1 AND service_id = $2")
            .bind(database)
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (host, name) = found.ok_or(ApiError::NotFound("This database no longer exists."))?;
    delete(&state, database, host, &name).await?;
    log.write("Removed database", &format!("{name} of {}", service.name))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete(state: &AppState, id: i64, host: i64, name: &str) -> Result<(), ApiError> {
    Host::find(state, host).await?.drop(state, name).await?;
    sqlx::query("DELETE FROM databases WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Removes all databases of a service.
pub async fn remove_all(state: &AppState, service: i64) -> Result<(), ApiError> {
    let databases: Vec<(i64, i64, String)> =
        sqlx::query_as("SELECT id, host_id, name FROM databases WHERE service_id = $1")
            .bind(service)
            .fetch_all(&state.db)
            .await?;
    for (id, host, name) in databases {
        delete(state, id, host, &name).await?;
    }
    Ok(())
}

/// The names of the services that have databases on this one.
pub async fn used_by(state: &AppState, host: i64) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT services.name FROM databases
         JOIN services ON services.id = service_id WHERE host_id = $1 ORDER BY 1",
    )
    .bind(host)
    .fetch_all(&state.db)
    .await
}

/// Forgets the databases on a service whose data was deleted.
pub async fn forget(state: &AppState, host: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM databases WHERE host_id = $1")
        .bind(host)
        .execute(&state.db)
        .await?;
    Ok(())
}

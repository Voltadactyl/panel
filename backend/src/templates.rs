use std::collections::BTreeMap;

use axum::Json;
use serde::Serialize;

use crate::{auth::random_hex, error::ApiError};

#[derive(Serialize)]
pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// "database" or "app".
    pub kind: &'static str,
    pub image: &'static str,
    /// The port it listens on inside its container.
    pub port: u16,
    /// Where it keeps its data, if it has any.
    #[serde(skip)]
    pub data: Option<&'static str>,
}

pub const TEMPLATES: &[Template] = &[
    Template {
        id: "postgres",
        name: "PostgreSQL",
        description: "Relational database",
        kind: "database",
        image: "postgres:17-alpine",
        port: 5432,
        data: Some("/var/lib/postgresql/data"),
    },
    Template {
        id: "mysql",
        name: "MySQL",
        description: "Relational database",
        kind: "database",
        image: "mysql:8.4",
        port: 3306,
        data: Some("/var/lib/mysql"),
    },
    Template {
        id: "mariadb",
        name: "MariaDB",
        description: "Relational database that works with MySQL apps",
        kind: "database",
        image: "mariadb:11.8",
        port: 3306,
        data: Some("/var/lib/mysql"),
    },
    Template {
        id: "mongodb",
        name: "MongoDB",
        description: "Document database",
        kind: "database",
        image: "mongo:8.0",
        port: 27017,
        data: Some("/data/db"),
    },
    Template {
        id: "redis",
        name: "Redis",
        description: "In-memory cache and data store",
        kind: "database",
        image: "redis:8-alpine",
        port: 6379,
        data: Some("/data"),
    },
    Template {
        id: "valkey",
        name: "Valkey",
        description: "Open source alternative to Redis",
        kind: "database",
        image: "valkey/valkey:9-alpine",
        port: 6379,
        data: Some("/data"),
    },
    Template {
        id: "adminer",
        name: "Adminer",
        description: "Browse and edit SQL databases",
        kind: "app",
        image: "adminer:5",
        port: 8080,
        data: None,
    },
    Template {
        id: "uptime-kuma",
        name: "Uptime Kuma",
        description: "Watch whether your sites are up",
        kind: "app",
        image: "louislam/uptime-kuma:2",
        port: 3001,
        data: Some("/app/data"),
    },
    Template {
        id: "n8n",
        name: "n8n",
        description: "Automate work between apps",
        kind: "app",
        image: "n8nio/n8n:2",
        port: 5678,
        data: Some("/home/node/.n8n"),
    },
];

/// The username and database name that database templates start with.
const NAME: &str = "app";

pub type Env = BTreeMap<String, String>;

#[derive(Serialize)]
pub struct Detail {
    label: &'static str,
    value: String,
    secret: bool,
}

pub async fn list() -> Json<&'static [Template]> {
    Json(TEMPLATES)
}

pub fn find(id: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|template| template.id == id)
}

/// The environment a new service starts with, including fresh passwords.
pub fn new_env(template: &str) -> Result<Env, ApiError> {
    let password = random_hex(16)?;
    let pairs: Vec<(&str, String)> = match template {
        "postgres" => vec![
            ("POSTGRES_USER", NAME.into()),
            ("POSTGRES_PASSWORD", password),
            ("POSTGRES_DB", NAME.into()),
        ],
        "mysql" => vec![
            ("MYSQL_USER", NAME.into()),
            ("MYSQL_PASSWORD", password),
            ("MYSQL_DATABASE", NAME.into()),
            ("MYSQL_ROOT_PASSWORD", random_hex(16)?),
        ],
        "mariadb" => vec![
            ("MARIADB_USER", NAME.into()),
            ("MARIADB_PASSWORD", password),
            ("MARIADB_DATABASE", NAME.into()),
            ("MARIADB_ROOT_PASSWORD", random_hex(16)?),
        ],
        "mongodb" => vec![
            ("MONGO_INITDB_ROOT_USERNAME", NAME.into()),
            ("MONGO_INITDB_ROOT_PASSWORD", password),
        ],
        // redis-cli and valkey-cli log in with this, so they just work in the terminal.
        "redis" | "valkey" => vec![("REDISCLI_AUTH", password)],
        "n8n" => vec![
            // Without this, n8n refuses logins until it's behind HTTPS.
            ("N8N_SECURE_COOKIE", "false".into()),
            // Its default needs IPv6, which some servers have turned off.
            ("N8N_LISTEN_ADDRESS", "0.0.0.0".into()),
        ],
        _ => vec![],
    };
    Ok(pairs
        .into_iter()
        .map(|(key, value)| (key.into(), value))
        .collect())
}

/// What an app needs to know about the domain it's reached at.
pub fn domain_env(template: &str, domain: &str, public_port: Option<i32>) -> Env {
    if template != "n8n" {
        return Env::new();
    }
    let mut env = Env::from([
        ("WEBHOOK_URL".into(), format!("https://{domain}/")),
        ("N8N_PROXY_HOPS".into(), "1".into()),
    ]);
    // Its public port has no HTTPS, so logins there only work with the default from above.
    if public_port.is_none() {
        env.insert("N8N_SECURE_COOKIE".into(), "true".into());
    }
    env
}

/// The command to run instead of the image's own.
pub fn command(template: &str, env: &Env) -> Option<Vec<String>> {
    let server = match template {
        // The image's own command needs IPv6, which some servers have turned off.
        "adminer" => {
            let command = ["php", "-S", "0.0.0.0:8080", "-t", "/var/www/html"];
            return Some(command.map(String::from).into());
        }
        "redis" => "redis-server",
        "valkey" => "valkey-server",
        _ => return None,
    };
    let password = env.get("REDISCLI_AUTH")?;
    Some(
        [server, "--requirepass", password, "--appendonly", "yes"]
            .map(String::from)
            .into(),
    )
}

/// How other services connect to this one.
pub fn connection(template: &str, host: &str, port: i32, env: &Env) -> Vec<Detail> {
    let plain = |label, value: &str| Detail {
        label,
        value: value.into(),
        secret: false,
    };
    let secret = |label, value: String| Detail {
        label,
        value,
        secret: true,
    };
    let get = |key: &str| env.get(key).map_or("", String::as_str);

    let mut details = vec![plain("Host", host), plain("Port", &port.to_string())];
    let (scheme, user, password, database, root) = match template {
        "postgres" => (
            "postgresql",
            get("POSTGRES_USER"),
            get("POSTGRES_PASSWORD"),
            get("POSTGRES_DB"),
            None,
        ),
        "mysql" => (
            "mysql",
            get("MYSQL_USER"),
            get("MYSQL_PASSWORD"),
            get("MYSQL_DATABASE"),
            Some(get("MYSQL_ROOT_PASSWORD")),
        ),
        "mariadb" => (
            "mysql",
            get("MARIADB_USER"),
            get("MARIADB_PASSWORD"),
            get("MARIADB_DATABASE"),
            Some(get("MARIADB_ROOT_PASSWORD")),
        ),
        "mongodb" => (
            "mongodb",
            get("MONGO_INITDB_ROOT_USERNAME"),
            get("MONGO_INITDB_ROOT_PASSWORD"),
            "",
            None,
        ),
        "redis" | "valkey" => ("redis", "", get("REDISCLI_AUTH"), "", None),
        _ => return details,
    };
    if !user.is_empty() {
        details.push(plain("Username", user));
    }
    details.push(secret("Password", password.into()));
    if !database.is_empty() {
        details.push(plain("Database", database));
    }
    if let Some(root) = root {
        details.push(secret("Root password", root.into()));
    }
    details.push(secret(
        "Connection URL",
        format!("{scheme}://{user}:{password}@{host}:{port}/{database}"),
    ));
    details
}

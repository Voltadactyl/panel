use std::collections::BTreeMap;

use axum::{Json, extract::State};
use serde::Serialize;

use crate::{AppState, auth::random_hex, eggs, error::ApiError};

#[derive(Serialize)]
pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// "database", "app" or "game".
    pub kind: &'static str,
    pub image: &'static str,
    /// The port it listens on inside its container.
    pub port: u16,
    /// Where it keeps its data, if it has any.
    #[serde(skip)]
    pub data: Option<&'static str>,
    /// What only games need.
    #[serde(flatten)]
    pub game: Option<Game>,
}

#[derive(Serialize)]
pub struct Game {
    /// The ports that players use, which all get the service's public port.
    #[serde(skip)]
    pub ports: &'static [&'static str],
    /// The memory limit it starts with, in MB.
    memory_mb: i32,
    /// The license to agree to.
    pub eula: Option<&'static str>,
    pub settings: &'static [Setting],
    /// A script that gives $COMMAND to the game.
    #[serde(skip)]
    pub console: &'static str,
}

/// Something to choose about a game, which is passed on as an environment variable.
#[derive(Serialize)]
pub struct Setting {
    pub name: &'static str,
    label: &'static str,
    kind: Kind,
    default: &'static str,
    hint: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Text,
    Number,
    /// The names of services, with spaces or commas between them.
    Names,
    /// Values with their labels.
    Choice(&'static [(&'static str, &'static str)]),
}

impl Setting {
    fn accepts(&self, value: &str) -> bool {
        match self.kind {
            Kind::Text => {
                (1..=60).contains(&value.chars().count()) && !value.contains(char::is_control)
            }
            Kind::Names => {
                value.len() <= 500
                    && !value.starts_with(',')
                    && !value.ends_with(',')
                    && value.split([' ', ',']).all(|name| {
                        name.bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    })
            }
            Kind::Number => value.parse().is_ok_and(|n: u16| (1..=1000).contains(&n)),
            Kind::Choice(choices) => choices.iter().any(|(choice, _)| *choice == value),
        }
    }
}

const MINECRAFT_EULA: &str = "https://www.minecraft.net/eula";

const DIFFICULTY: Setting = Setting {
    name: "DIFFICULTY",
    label: "Difficulty",
    kind: Kind::Choice(&[
        ("peaceful", "Peaceful"),
        ("easy", "Easy"),
        ("normal", "Normal"),
        ("hard", "Hard"),
    ]),
    default: "normal",
    hint: None,
};

const fn max_players(default: &'static str) -> Setting {
    Setting {
        name: "MAX_PLAYERS",
        label: "Most players at once",
        kind: Kind::Number,
        default,
        hint: None,
    }
}

/// Set to FALSE on Minecraft servers that players join through a proxy.
const ONLINE_MODE: &str = "ONLINE_MODE";

/// For games that read commands from a pipe. Gives up if nothing is reading it.
const PIPE: &str = "timeout 5 sh -c 'printf \"%s\\n\" \"$COMMAND\" > /tmp/console' || { echo 'The game is not ready yet.'; false; }";

/// What Velocity, BungeeCord and Waterfall have in common.
const PROXY: Game = Game {
    ports: &["25565/tcp"],
    memory_mb: 1024,
    eula: None,
    settings: &[Setting {
        name: "SERVERS",
        label: "Servers",
        kind: Kind::Names,
        default: "minecraft",
        hint: Some(
            "The names of your Minecraft servers on the same node, such as lobby survival. Players start on the first one. On each of them, let players join through a proxy.",
        ),
    }],
    console: PIPE,
};

pub const TEMPLATES: &[Template] = &[
    Template {
        id: "postgres",
        name: "PostgreSQL",
        description: "Relational database",
        kind: "database",
        image: "postgres:17-alpine",
        port: 5432,
        data: Some("/var/lib/postgresql/data"),
        game: None,
    },
    Template {
        id: "mysql",
        name: "MySQL",
        description: "Relational database",
        kind: "database",
        image: "mysql:8.4",
        port: 3306,
        data: Some("/var/lib/mysql"),
        game: None,
    },
    Template {
        id: "mariadb",
        name: "MariaDB",
        description: "Relational database that works with MySQL apps",
        kind: "database",
        image: "mariadb:11.8",
        port: 3306,
        data: Some("/var/lib/mysql"),
        game: None,
    },
    Template {
        id: "mongodb",
        name: "MongoDB",
        description: "Document database",
        kind: "database",
        image: "mongo:8.0",
        port: 27017,
        data: Some("/data/db"),
        game: None,
    },
    Template {
        id: "redis",
        name: "Redis",
        description: "In-memory cache and data store",
        kind: "database",
        image: "redis:8-alpine",
        port: 6379,
        data: Some("/data"),
        game: None,
    },
    Template {
        id: "valkey",
        name: "Valkey",
        description: "Open source alternative to Redis",
        kind: "database",
        image: "valkey/valkey:9-alpine",
        port: 6379,
        data: Some("/data"),
        game: None,
    },
    Template {
        id: "adminer",
        name: "Adminer",
        description: "Browse and edit SQL databases",
        kind: "app",
        image: "adminer:5",
        port: 8080,
        data: None,
        game: None,
    },
    Template {
        id: "uptime-kuma",
        name: "Uptime Kuma",
        description: "Watch whether your sites are up",
        kind: "app",
        image: "louislam/uptime-kuma:2",
        port: 3001,
        data: Some("/app/data"),
        game: None,
    },
    Template {
        id: "n8n",
        name: "n8n",
        description: "Automate work between apps",
        kind: "app",
        image: "n8nio/n8n:2",
        port: 5678,
        data: Some("/home/node/.n8n"),
        game: None,
    },
    Template {
        id: "minecraft",
        name: "Minecraft: Java Edition",
        description: "For players on a computer",
        kind: "game",
        image: "itzg/minecraft-server:latest",
        port: 25565,
        data: Some("/data"),
        game: Some(Game {
            ports: &["25565/tcp"],
            memory_mb: 3072,
            eula: Some(MINECRAFT_EULA),
            settings: &[
                Setting {
                    name: "TYPE",
                    label: "Server type",
                    kind: Kind::Choice(&[
                        ("PAPER", "Paper, for plugins"),
                        ("FOLIA", "Folia, for many players spread out"),
                        ("PURPUR", "Purpur, for plugins"),
                        ("PUFFERFISH", "Pufferfish, for plugins"),
                        ("LEAF", "Leaf, for plugins"),
                        ("VANILLA", "Vanilla"),
                        ("FABRIC", "Fabric, for mods"),
                        ("QUILT", "Quilt, for mods"),
                        ("FORGE", "Forge, for mods"),
                        ("NEOFORGE", "NeoForge, for mods"),
                        ("MOHIST", "Mohist, for mods and plugins"),
                    ]),
                    default: "PAPER",
                    hint: None,
                },
                Setting {
                    name: "VERSION",
                    label: "Minecraft version",
                    kind: Kind::Text,
                    default: "LATEST",
                    hint: Some(
                        "LATEST, or a version such as 1.21.4. Some server types don't have the newest version yet.",
                    ),
                },
                DIFFICULTY,
                max_players("20"),
                Setting {
                    name: ONLINE_MODE,
                    label: "Players join",
                    kind: Kind::Choice(&[("TRUE", "Directly"), ("FALSE", "Through a proxy")]),
                    default: "TRUE",
                    hint: Some(
                        "Behind Velocity, BungeeCord or Waterfall, it has no public port. This works by itself with the server types for plugins. Others need a mod for it.",
                    ),
                },
            ],
            console: "rcon-cli \"$COMMAND\"",
        }),
    },
    Template {
        id: "velocity",
        name: "Velocity",
        description: "Connects several Minecraft servers",
        kind: "game",
        image: "itzg/mc-proxy:latest",
        port: 25565,
        data: Some("/server"),
        game: Some(PROXY),
    },
    Template {
        id: "bungeecord",
        name: "BungeeCord",
        description: "The original Minecraft proxy",
        kind: "game",
        image: "itzg/mc-proxy:latest",
        port: 25565,
        data: Some("/server"),
        game: Some(PROXY),
    },
    Template {
        id: "waterfall",
        name: "Waterfall",
        description: "BungeeCord fork, no longer developed",
        kind: "game",
        image: "itzg/mc-proxy:latest",
        port: 25565,
        data: Some("/server"),
        game: Some(PROXY),
    },
    Template {
        id: "minecraft-bedrock",
        name: "Minecraft: Bedrock Edition",
        description: "For players on phones and consoles",
        kind: "game",
        image: "itzg/minecraft-bedrock-server:latest",
        port: 19132,
        data: Some("/data"),
        game: Some(Game {
            // Players connect to the first one and then play over the second.
            ports: &["19132/tcp", "19140/udp"],
            memory_mb: 2048,
            eula: Some(MINECRAFT_EULA),
            settings: &[
                Setting {
                    name: "SERVER_NAME",
                    label: "Server name",
                    kind: Kind::Text,
                    default: "Voltadactyl",
                    hint: Some("Players see this in their server list."),
                },
                Setting {
                    name: "GAMEMODE",
                    label: "Game mode",
                    kind: Kind::Choice(&[
                        ("survival", "Survival"),
                        ("creative", "Creative"),
                        ("adventure", "Adventure"),
                    ]),
                    default: "survival",
                    hint: None,
                },
                DIFFICULTY,
                max_players("10"),
            ],
            console: "send-command \"$COMMAND\"",
        }),
    },
    Template {
        id: "terraria",
        name: "Terraria",
        description: "With TShock, for plugins and permissions",
        kind: "game",
        image: "ryshe/terraria:latest",
        port: 7777,
        data: Some("/root/.local/share/Terraria/Worlds"),
        game: Some(Game {
            ports: &["7777/tcp"],
            memory_mb: 2048,
            eula: None,
            settings: &[
                Setting {
                    name: "WORLD_SIZE",
                    label: "World size",
                    kind: Kind::Choice(&[("1", "Small"), ("2", "Medium"), ("3", "Large")]),
                    default: "2",
                    hint: Some("Only used to make the world, the first time it starts."),
                },
                max_players("8"),
            ],
            console: PIPE,
        }),
    },
    Template {
        id: "factorio",
        name: "Factorio",
        description: "Build and automate a factory together",
        kind: "game",
        image: "factoriotools/factorio:stable",
        port: 34197,
        data: Some("/factorio"),
        game: Some(Game {
            ports: &["34197/udp"],
            memory_mb: 2048,
            eula: None,
            settings: &[],
            console: "rcon \"$COMMAND\"",
        }),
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

#[derive(Serialize)]
#[serde(untagged)]
pub enum Listed {
    Fixed(&'static Template),
    Egg(eggs::Template),
}

/// Everything to choose from, with the imported eggs last.
pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Listed>>, ApiError> {
    let eggs = eggs::templates(&state).await?.into_iter().map(Listed::Egg);
    Ok(Json(
        TEMPLATES.iter().map(Listed::Fixed).chain(eggs).collect(),
    ))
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
        "minecraft" => vec![("EULA", "TRUE".into())],
        "velocity" | "bungeecord" | "waterfall" => vec![
            ("TYPE", template.to_uppercase()),
            // Where its health check looks.
            ("SERVER_PORT", "25565".into()),
        ],
        "minecraft-bedrock" => vec![
            ("EULA", "TRUE".into()),
            // Otherwise it refuses every player until they're on a list.
            ("ALLOW_LIST", "false".into()),
        ],
        _ => vec![],
    };
    Ok(pairs
        .into_iter()
        .map(|(key, value)| (key.into(), value))
        .collect())
}

/// What there is to choose for a setting of a game.
pub fn choices(template: &str, setting: &str) -> &'static [(&'static str, &'static str)] {
    let game = find(template).and_then(|template| template.game.as_ref());
    let settings = game.map_or(&[][..], |game| game.settings);
    match settings.iter().find(|one| one.name == setting) {
        Some(Setting {
            kind: Kind::Choice(choices),
            ..
        }) => choices,
        _ => &[],
    }
}

/// The settings to save for a game, using the defaults for what's left out.
pub fn read_settings(game: &Game, chosen: &Env) -> Result<Env, ApiError> {
    game.settings
        .iter()
        .map(|setting| {
            let value = chosen.get(setting.name).map_or("", |value| value.trim());
            let value = if value.is_empty() {
                setting.default
            } else {
                value
            };
            if setting.accepts(value) {
                Ok((setting.name.into(), value.into()))
            } else {
                Err(ApiError::Refused(format!(
                    "This value doesn't work for \"{}\".",
                    setting.label
                )))
            }
        })
        .collect()
}

/// Whether players join this server through a proxy. It then believes what the proxy says about
/// who they are, so it can't have a public port.
pub fn is_behind_proxy(env: &Env) -> bool {
    env.get(ONLINE_MODE).is_some_and(|mode| mode == "FALSE")
}

/// What a service needs to know about how it's reached and what it may use.
pub fn derived_env(
    template: &str,
    domain: Option<&str>,
    public_port: Option<i32>,
    memory_mb: Option<i32>,
) -> Env {
    let mut env = Env::new();
    match template {
        "n8n" => {
            let Some(domain) = domain else { return env };
            env.insert("WEBHOOK_URL".into(), format!("https://{domain}/"));
            env.insert("N8N_PROXY_HOPS".into(), "1".into());
            // Its public port has no HTTPS, so logins there only work with the default from above.
            if public_port.is_none() {
                env.insert("N8N_SECURE_COOKIE".into(), "true".into());
            }
        }
        // Java needs some memory besides this.
        "minecraft" | "velocity" | "bungeecord" | "waterfall" => {
            if let Some(limit) = memory_mb {
                env.insert("MEMORY".into(), format!("{}M", limit / 4 * 3));
            }
        }
        // It tells players where to continue, so it has to know its address and public port.
        "minecraft-bedrock" => {
            if let Some(port) = public_port {
                env.insert(
                    "SERVER_UDP_PORTS".into(),
                    format!("<public_ipv4>:{port}:19140"),
                );
            }
        }
        _ => {}
    }
    env
}

/// The program to run instead of the image's own, for images that need some preparation.
pub fn entrypoint(template: &str) -> Option<Vec<String>> {
    let script = match template {
        "minecraft" => include_str!("scripts/minecraft.sh"),
        "velocity" => include_str!("scripts/velocity.sh"),
        "bungeecord" | "waterfall" => include_str!("scripts/bungeecord.sh"),
        // It only saves the world when told to exit in its console, so do that when stopping.
        "terraria" => {
            "cp -n /plugins/* ServerPlugins/; \
             [ -p /tmp/console ] || mkfifo /tmp/console; \
             ./TShock.Server -configpath \"$CONFIGPATH\" -logpath \"$LOGPATH\" \
             -world \"$CONFIGPATH/world.wld\" -autocreate \"$WORLD_SIZE\" \
             -maxplayers \"$MAX_PLAYERS\" < /tmp/console & \
             server=$!; exec 3> /tmp/console; trap 'echo exit >&3' TERM; \
             while kill -0 $server 2> /dev/null; do wait $server; done"
        }
        // The example is for a server in the public list, which needs a Factorio account.
        "factorio" => {
            "mkdir -p \"$CONFIG\"; settings=\"$CONFIG/server-settings.json\"; \
             [ -f \"$settings\" ] || sed 's/\"public\": true/\"public\": false/' \
             /opt/factorio/data/server-settings.example.json > \"$settings\"; \
             exec /docker-entrypoint.sh"
        }
        _ => return None,
    };
    Some(["/bin/sh", "-c", script].map(String::from).into())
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
    if template == eggs::TEMPLATE {
        return Vec::new();
    }
    if find(template).is_some_and(|template| template.game.is_some()) {
        details.retain(|_| is_behind_proxy(env));
        return details;
    }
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

/// How to use a database that a service has on a database service.
pub fn database(template: &str, host: &str, port: i32, name: &str, password: &str) -> Vec<Detail> {
    let scheme = if template == "postgres" {
        "postgresql"
    } else {
        "mysql"
    };
    [
        ("Host", host.to_owned(), false),
        ("Port", port.to_string(), false),
        ("Database", name.to_owned(), false),
        ("Username", name.to_owned(), false),
        ("Password", password.to_owned(), true),
        (
            "Connection URL",
            format!("{scheme}://{name}:{password}@{host}:{port}/{name}"),
            true,
        ),
    ]
    .map(|(label, value, secret)| Detail {
        label,
        value,
        secret,
    })
    .into()
}

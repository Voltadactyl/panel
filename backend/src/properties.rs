//! Shows a Minecraft server's `server.properties` as normal settings.

use std::{collections::BTreeMap, fmt::Write};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Serialize;
use tokio::io::AsyncWriteExt;

use crate::{AppState, activity::Log, error::ApiError, files::Files, services};

/// The largest file to read, in bytes. A normal one has about 2,000.
const MOST_BYTES: u64 = 256 * 1024;
const MOST_CHARACTERS: usize = 2000;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Switch,
    /// From the lowest to the highest value.
    Number(i64, i64),
    /// Values with their labels.
    Choice(&'static [(&'static str, &'static str)]),
    Text,
}
use Kind::{Choice, Number, Switch, Text};

type Known = (&'static str, &'static str, Kind, &'static str);

const GAME_MODES: Kind = Choice(&[
    ("survival", "Survival"),
    ("creative", "Creative"),
    ("adventure", "Adventure"),
    ("spectator", "Spectator"),
]);

/// Names, labels, kinds and hints, with what people change the most first. The file of a server
/// only has some of these, because they differ between versions and editions.
const KNOWN: &[Known] = &[
    (
        "motd",
        "Message in the server list",
        Text,
        "Can have color codes, such as §a for green.",
    ),
    (
        "gamemode",
        "Game mode",
        GAME_MODES,
        "For players who join for the first time.",
    ),
    (
        "difficulty",
        "Difficulty",
        Choice(&[
            ("peaceful", "Peaceful"),
            ("easy", "Easy"),
            ("normal", "Normal"),
            ("hard", "Hard"),
        ]),
        "",
    ),
    (
        "max-players",
        "Most players at once",
        Number(1, 100_000),
        "",
    ),
    (
        "view-distance",
        "View distance",
        Number(2, 64),
        "How many chunks far players can see. Lower is faster.",
    ),
    (
        "simulation-distance",
        "Simulation distance",
        Number(2, 32),
        "How many chunks around players mobs and crops do something. Lower is faster.",
    ),
    (
        "tick-distance",
        "Simulation distance",
        Number(4, 12),
        "How many chunks around players mobs and crops do something. Lower is faster.",
    ),
    (
        "spawn-protection",
        "Spawn protection",
        Number(0, 10_000),
        "How many blocks around the spawn only operators can change. 0 turns it off.",
    ),
    (
        "player-idle-timeout",
        "Kick idle players after",
        Number(0, 100_000),
        "In minutes. 0 never kicks them.",
    ),
    (
        "pause-when-empty-seconds",
        "Pause when empty after",
        Number(-1, 1_000_000),
        "In seconds. 0 or -1 never pauses.",
    ),
    (
        "white-list",
        "Only let players on the whitelist join",
        Switch,
        "",
    ),
    (
        "enforce-whitelist",
        "Kick players who are taken off the whitelist",
        Switch,
        "",
    ),
    ("pvp", "Players can hurt each other", Switch, ""),
    (
        "hardcore",
        "Hardcore",
        Switch,
        "Players who die can only watch.",
    ),
    (
        "force-gamemode",
        "Always use the game mode above",
        Switch,
        "Otherwise players keep the one they had.",
    ),
    (
        "allow-flight",
        "Allow flying",
        Switch,
        "Doesn't kick players who fly in survival, such as with a mod.",
    ),
    (
        "allow-cheats",
        "Allow cheats",
        Switch,
        "Operators can use commands.",
    ),
    ("allow-nether", "The Nether", Switch, ""),
    ("enable-command-block", "Command blocks", Switch, ""),
    ("spawn-monsters", "Monsters", Switch, ""),
    ("spawn-animals", "Animals", Switch, ""),
    ("spawn-npcs", "Villagers", Switch, ""),
    (
        "hide-online-players",
        "Hide who's online in the server list",
        Switch,
        "",
    ),
    (
        "online-mode",
        "Only let players with a real account join",
        Switch,
        "Turn this off only behind a proxy that checks it.",
    ),
    (
        "level-seed",
        "World seed",
        Text,
        "Only used to make a new world.",
    ),
    (
        "level-type",
        "World type",
        Choice(&[
            ("minecraft:normal", "Normal"),
            ("minecraft:flat", "Flat"),
            ("minecraft:large_biomes", "Large biomes"),
            ("minecraft:amplified", "Amplified"),
        ]),
        "Only used to make a new world.",
    ),
    (
        "generate-structures",
        "Villages and other structures",
        Switch,
        "Only in parts of the world that nobody has been to.",
    ),
    (
        "level-name",
        "World folder",
        Text,
        "Another name starts with a new world, or one you uploaded.",
    ),
    (
        "max-world-size",
        "World border",
        Number(1, 29_999_984),
        "How many blocks from the middle players can go.",
    ),
    (
        "resource-pack",
        "Resource pack",
        Text,
        "A link that players download it from.",
    ),
    (
        "resource-pack-prompt",
        "Message about the resource pack",
        Text,
        "",
    ),
    (
        "require-resource-pack",
        "Kick players without the resource pack",
        Switch,
        "",
    ),
    (
        "texturepack-required",
        "Players have to use the texture pack",
        Switch,
        "",
    ),
    (
        "op-permission-level",
        "What operators can do",
        Choice(&[
            ("1", "Build at the spawn"),
            ("2", "Also change the game with commands"),
            ("3", "Also kick and ban players"),
            ("4", "Everything, such as stopping the server"),
        ]),
        "",
    ),
    (
        "default-player-permission-level",
        "New players are",
        Choice(&[
            ("visitor", "Visitors, who can only look"),
            ("member", "Members"),
            ("operator", "Operators"),
        ]),
        "",
    ),
];

/// What the panel or the other settings of a service take care of.
fn is_managed(template: &str, name: &str) -> bool {
    let everywhere = matches!(
        name,
        "server-ip" | "server-port" | "server-portv6" | "server-udp-ports" | "query.port"
    ) || name.starts_with("rcon.")
        || name.starts_with("management-server-")
        || name == "enable-rcon";
    // These come from the variables that the panel gives the image.
    let set = match template {
        "minecraft" => matches!(name, "difficulty" | "max-players" | "online-mode"),
        "minecraft-bedrock" => matches!(
            name,
            "server-name" | "difficulty" | "max-players" | "gamemode" | "allow-list"
        ),
        _ => false,
    };
    everywhere || set
}

/// Servers from eggs, by their edition of the game.
const EGG: &str = "egg-java";
const EGG_BEDROCK: &str = "egg-bedrock";

/// Where a template keeps the file.
pub fn path(template: &str) -> Option<&'static str> {
    match template {
        "minecraft" | "minecraft-bedrock" => Some("/data/server.properties"),
        EGG | EGG_BEDROCK => Some("/home/container/server.properties"),
        _ => None,
    }
}

/// Only the Java edition has special characters in the file.
fn has_escapes(template: &str) -> bool {
    !matches!(template, "minecraft-bedrock" | EGG_BEDROCK)
}

/// The name and value of a line, as written in the file.
pub fn split(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    if line.starts_with(['#', '!']) {
        return None;
    }
    let (name, value) = line.split_once('=')?;
    Some((name.trim_end(), value.trim_start()))
}

pub fn unescape(text: &str) -> String {
    let mut units: Vec<u16> = Vec::new();
    let mut rest = text.chars();
    while let Some(character) = rest.next() {
        let mut push = |character: char| units.extend(character.encode_utf16(&mut [0; 2]).iter());
        if character != '\\' {
            push(character);
            continue;
        }
        match rest.next() {
            Some('u') => {
                let digits: String = rest.by_ref().take(4).collect();
                units.extend(u16::from_str_radix(&digits, 16));
            }
            Some('n') => push('\n'),
            Some('r') => push('\r'),
            Some('t') => push('\t'),
            Some(other) => push(other),
            None => {}
        }
    }
    String::from_utf16_lossy(&units)
}

/// Older versions can't read other letters in the file, but every version reads their numbers.
pub fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for (i, character) in text.chars().enumerate() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            ' ' if i == 0 => escaped.push_str("\\ "),
            ' '..='~' => escaped.push(character),
            _ => {
                for unit in character.encode_utf16(&mut [0; 2]) {
                    let _ = write!(escaped, "\\u{unit:04x}");
                }
            }
        }
    }
    escaped
}

#[derive(Serialize)]
pub struct Property {
    name: String,
    /// Nothing for ones that the panel doesn't know.
    label: Option<&'static str>,
    hint: Option<&'static str>,
    kind: Kind,
    value: String,
}

/// The settings in a file, with the ones that the panel knows first.
fn read(template: &str, text: &str) -> Vec<Property> {
    // If one is there twice, the last one counts.
    let mut values: BTreeMap<&str, String> = text
        .lines()
        .filter_map(split)
        .filter(|(name, _)| !name.is_empty() && !is_managed(template, name))
        .map(|(name, value)| {
            let value = match has_escapes(template) {
                true => unescape(value),
                false => value.trim_end().into(),
            };
            (name, value)
        })
        .collect();
    let mut found = Vec::new();
    for &(name, label, kind, hint) in KNOWN {
        let Some(value) = values.remove(name) else {
            continue;
        };
        let fits = match kind {
            Switch => matches!(value.as_str(), "true" | "false"),
            Number(..) => value.parse::<i64>().is_ok(),
            // Old versions have other names or numbers for these.
            Choice(choices) => choices.iter().any(|(choice, _)| *choice == value),
            Text => true,
        };
        found.push(Property {
            name: name.into(),
            label: Some(label),
            hint: (!hint.is_empty()).then_some(hint),
            kind: if fits { kind } else { Text },
            value,
        });
    }
    found.extend(values.into_iter().map(|(name, value)| Property {
        name: name.into(),
        label: None,
        hint: None,
        kind: match value.as_str() {
            "true" | "false" => Switch,
            _ => Text,
        },
        value,
    }));
    found
}

/// Changes values in a file and keeps everything else. Returns nothing if nothing changes.
fn change(
    template: &str,
    text: &str,
    new: &BTreeMap<String, String>,
) -> Result<Option<String>, ApiError> {
    let now = read(template, text);
    let mut changed = BTreeMap::new();
    for (name, value) in new {
        let property = now
            .iter()
            .find(|property| property.name == *name)
            .ok_or_else(|| ApiError::Refused(format!("The file has no setting called {name}.")))?;
        // Browsers send line breaks like Windows does.
        let value = value.replace("\r\n", "\n");
        if property.value == value {
            continue;
        }
        let works = match property.kind {
            Switch => matches!(value.as_str(), "true" | "false"),
            Number(least, most) => value
                .parse()
                .is_ok_and(|number: i64| (least..=most).contains(&number)),
            Choice(choices) => choices.iter().any(|(choice, _)| *choice == value),
            Text => {
                value.chars().count() <= MOST_CHARACTERS
                    && !value.contains(|character: char| {
                        character.is_control() && !(character == '\n' && has_escapes(template))
                    })
            }
        };
        if !works {
            let label = property.label.unwrap_or(name);
            return Err(ApiError::Refused(format!(
                "This value doesn't work for \"{label}\"."
            )));
        }
        changed.insert(name.as_str(), value);
    }
    if changed.is_empty() {
        return Ok(None);
    }
    let mut file = String::new();
    for line in text.lines() {
        match split(line).and_then(|(name, _)| Some((name, changed.get(name)?))) {
            Some((name, value)) if has_escapes(template) => {
                let _ = writeln!(file, "{name}={}", escape(value));
            }
            Some((name, value)) => {
                let _ = writeln!(file, "{name}={value}");
            }
            None => {
                file.push_str(line);
                file.push('\n');
            }
        }
    }
    Ok(Some(file))
}

/// The files of a Minecraft server, with where its settings are and what they are now.
async fn open(
    state: &AppState,
    id: i64,
) -> Result<(Files, String, &'static str, String), ApiError> {
    let template = match services::egg(state, id).await? {
        Some(egg) if egg.has_properties() && egg.is_java() => EGG.into(),
        Some(egg) if egg.has_properties() => EGG_BEDROCK.into(),
        _ => services::software(state, id).await?.0,
    };
    let path = path(&template).ok_or(ApiError::Conflict("Only Minecraft servers have these."))?;
    let files = Files::open(state, id).await?;
    let text = files.start_of(path, MOST_BYTES + 1).await;
    let text = text
        .filter(|text| !text.is_empty())
        .ok_or(ApiError::NotFound(
            "The server makes its settings the first time it starts. Start it and try again in a minute.",
        ))?;
    if text.len() as u64 > MOST_BYTES {
        return Err(ApiError::Conflict(
            "The file server.properties is too large.",
        ));
    }
    Ok((files, template, path, text))
}

/// One value from the file, if it's there.
pub async fn value(files: &Files, template: &str, name: &str) -> Option<String> {
    let text = files.start_of(path(template)?, MOST_BYTES).await?;
    let properties = read(template, &text);
    let property = properties.into_iter().find(|one| one.name == name)?;
    Some(property.value)
}

pub async fn show(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Property>>, ApiError> {
    let (_, template, _, text) = open(&state, id).await?;
    let mut found = read(&template, &text);
    // It would only last until the next start.
    if let Some(egg) = services::egg(&state, id).await? {
        found.retain(|property| !egg.sets_property(&property.name));
    }
    Ok(Json(found))
}

/// Saves the values that are given. The server only reads them when it starts.
pub async fn save(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<BTreeMap<String, String>>,
) -> Result<StatusCode, ApiError> {
    let (files, template, path, text) = open(&state, id).await?;
    if let Some(text) = change(&template, &text, &new)? {
        files
            .save(path, async |file| {
                file.write_all(text.as_bytes())
                    .await
                    .map_err(ApiError::internal)
            })
            .await?;
        let name = services::name(&state, id).await?;
        log.write("Changed the Minecraft settings of", &name).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{change, read};

    const FILE: &str = "#Minecraft server properties\n\
        motd=A \\u00A7aserver\\: \\\\o/\n\
        difficulty=easy\npvp=true\nrcon.password=secret\nlevel-type=minecraft\\:flat\n\
        gamemode=0\nview-distance=10\nsome-mod.thing=a\\=b\n";

    fn new(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect()
    }

    #[test]
    fn values_are_read() {
        let found = read("minecraft", FILE);
        let value = |name: &str| {
            let property = found.iter().find(|property| property.name == name);
            property.map(|property| property.value.as_str())
        };
        assert_eq!(value("motd"), Some("A §aserver: \\o/"));
        assert_eq!(value("level-type"), Some("minecraft:flat"));
        assert_eq!(value("some-mod.thing"), Some("a=b"));
        assert_eq!(value("rcon.password"), None);
        assert_eq!(value("difficulty"), None);
    }

    #[test]
    fn only_what_changed_is_replaced() {
        let edit = |pairs: &[_]| change("minecraft", FILE, &new(pairs));
        let changed = edit(&[("motd", " Zoë\r\n😀\\"), ("pvp", "true"), ("gamemode", "0")]);
        let changed = changed.unwrap().unwrap();
        assert_eq!(
            changed,
            FILE.replace(
                "motd=A \\u00A7aserver\\: \\\\o/",
                "motd=\\ Zo\\u00eb\\n\\ud83d\\ude00\\\\"
            )
        );
        let motd = &read("minecraft", &changed)[0];
        assert_eq!(motd.value, " Zoë\n😀\\");
        assert!(edit(&[("pvp", "true")]).unwrap().is_none());
        for wrong in [
            ("pvp", "yes"),
            ("view-distance", "1000"),
            ("rcon.password", "x"),
            ("new", "x"),
            ("some-mod.thing", "a\u{0}"),
        ] {
            assert!(edit(&[wrong]).is_err(), "{wrong:?}");
        }
        // The other edition would take a line break as the next setting.
        let text = "level-seed=1\n";
        assert!(change("minecraft-bedrock", text, &new(&[("level-seed", "1\nx=2")])).is_err());
    }
}

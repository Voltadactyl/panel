//! Shows who plays on a Minecraft server, and who may.

use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    AppState, activity::Log, error::ApiError, files::Files, properties, services, templates::Env,
};

/// The largest list to read, in bytes.
const MOST_BYTES: u64 = 4 * 1024 * 1024;

/// Whether the panel can show the players of a service. It needs a console that answers.
pub fn is_for(template: &str) -> bool {
    template == "minecraft"
}

async fn software(state: &AppState, id: i64) -> Result<Env, ApiError> {
    let (template, env) = services::software(state, id).await?;
    if !is_for(&template) {
        return Err(ApiError::Conflict("Only Minecraft servers have this."));
    }
    Ok(env)
}

/// Plugins can replace commands, but servers with plugins also have the normal ones like this.
fn prefix(env: &Env) -> &'static str {
    match env.get("TYPE").map_or("", String::as_str) {
        "PAPER" | "FOLIA" | "PURPUR" | "PUFFERFISH" | "LEAF" | "MOHIST" => "minecraft:",
        _ => "",
    }
}

#[derive(Serialize)]
pub struct Players {
    /// Nothing if the server can't tell.
    online: Option<Online>,
    /// Why it can't.
    problem: Option<String>,
    /// Whether only players on the whitelist can join, if that's known.
    whitelist_on: Option<bool>,
    whitelist: Vec<Player>,
    operators: Vec<Player>,
    banned: Vec<Player>,
}

#[derive(Serialize, Debug, PartialEq)]
struct Online {
    most: u32,
    names: Vec<String>,
}

/// Someone on one of the lists that the server keeps in files.
#[derive(Serialize, Deserialize)]
struct Player {
    name: String,
    /// Why they were banned.
    reason: Option<String>,
}

/// Takes out colors, for terminals as well as Minecraft's own.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text.chars();
    while let Some(character) = rest.next() {
        match character {
            '\u{1b}' => {
                let _ = rest.by_ref().find(char::is_ascii_alphabetic);
            }
            '§' => {
                let _ = rest.next();
            }
            _ => plain.push(character),
        }
    }
    plain.trim().into()
}

/// Reads an answer such as "There are 2 of a max of 20 players online: Sam, Kim".
fn read_online(answer: &str) -> Option<Online> {
    let (before, after) = answer.split_once(':')?;
    let mut numbers = before
        .split(|character: char| !character.is_ascii_digit())
        .filter_map(|number| number.parse().ok());
    let (_, most) = (numbers.next()?, numbers.next()?);
    // A name can have something in front, such as the name of a team.
    let names = after
        .split([',', '\n'])
        .filter_map(|name| name.split_whitespace().next_back())
        .map(String::from)
        .collect();
    Some(Online { most, names })
}

async fn list<T: DeserializeOwned>(files: Option<&Files>, name: &str) -> Vec<T> {
    let Some(files) = files else {
        return Vec::new();
    };
    let path = format!("/data/{name}.json");
    let text = files.start_of(&path, MOST_BYTES).await.unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

pub async fn show(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Players>, ApiError> {
    let env = software(&state, id).await?;
    let command = format!("{}list", prefix(&env));
    let (answer, files) = tokio::join!(
        services::run_command(&state, id, &command),
        Files::open(&state, id)
    );
    let files = files.ok();
    let files = files.as_ref();
    let (online, problem) = match answer {
        Ok(answer) => match read_online(&plain(&answer)) {
            Some(online) => (Some(online), None),
            None => (
                None,
                Some("The server didn't say who's online. Try again in a minute.".into()),
            ),
        },
        Err(error) => (None, Some(error.to_string())),
    };
    let mut players = Players {
        online,
        problem,
        whitelist_on: match files {
            Some(files) => properties::value(files, "minecraft", "white-list")
                .await
                .map(|value| value == "true"),
            None => None,
        },
        whitelist: list(files, "whitelist").await,
        operators: list(files, "ops").await,
        banned: list(files, "banned-players").await,
    };
    for list in [
        &mut players.whitelist,
        &mut players.operators,
        &mut players.banned,
    ] {
        list.sort_by_key(|player| player.name.to_lowercase());
    }
    Ok(Json(players))
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Kick,
    Ban,
    Unban,
    MakeOperator,
    RemoveOperator,
    AddToWhitelist,
    RemoveFromWhitelist,
    TurnOnWhitelist,
    TurnOffWhitelist,
}

impl Action {
    /// The command, whether it's about a player, and how the activity log calls it.
    fn about(self) -> (&'static str, bool, &'static str) {
        match self {
            Self::Kick => ("kick", true, "Kicked"),
            Self::Ban => ("ban", true, "Banned"),
            Self::Unban => ("pardon", true, "Unbanned"),
            Self::MakeOperator => ("op", true, "Made operator:"),
            Self::RemoveOperator => ("deop", true, "Removed operator:"),
            Self::AddToWhitelist => ("whitelist add", true, "Added to the whitelist:"),
            Self::RemoveFromWhitelist => ("whitelist remove", true, "Removed from the whitelist:"),
            Self::TurnOnWhitelist => ("whitelist on", false, "Turned on the whitelist"),
            Self::TurnOffWhitelist => ("whitelist off", false, "Turned off the whitelist"),
        }
    }
}

#[derive(Deserialize)]
pub struct Change {
    action: Action,
    #[serde(default)]
    player: String,
    /// Shown to someone who's kicked or banned.
    #[serde(default)]
    reason: String,
}

#[derive(Serialize)]
pub struct Answer {
    /// What the server said.
    text: String,
}

/// Players from the Bedrock edition can have a dot in front.
fn is_name(name: &str) -> bool {
    let name = name.strip_prefix('.').unwrap_or(name);
    (1..=20).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

pub async fn change(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(change): Json<Change>,
) -> Result<Json<Answer>, ApiError> {
    let env = software(&state, id).await?;
    let (command, needs_player, done) = change.action.about();
    let mut command = format!("{}{command}", prefix(&env));
    let mut target = services::name(&state, id).await?;
    if needs_player {
        let player = change.player.trim();
        if !is_name(player) {
            return Err(ApiError::Invalid(
                "Player names only have letters, numbers and underscores.",
            ));
        }
        command.push(' ');
        command.push_str(player);
        target = format!("{player} on {target}");
        let reason = change.reason.trim();
        if matches!(change.action, Action::Kick | Action::Ban) && !reason.is_empty() {
            if reason.chars().count() > 200 {
                return Err(ApiError::Invalid(
                    "Use up to 200 characters for the reason.",
                ));
            }
            command.push(' ');
            command.push_str(reason);
        }
    }
    let answer = services::run_command(&state, id, &command).await?;
    log.write(done, &target).await;
    Ok(Json(Answer {
        text: plain(&answer),
    }))
}

#[cfg(test)]
mod tests {
    use super::{Online, is_name, plain, read_online};

    #[test]
    fn answers_are_read() {
        let online = |most, names: &[&str]| {
            Some(Online {
                most,
                names: names.iter().map(|name| (*name).into()).collect(),
            })
        };
        for (answer, expected) in [
            (
                "There are 2 of a max of 20 players online: Sam, [Red] .Kim_1\n",
                online(20, &["Sam", ".Kim_1"]),
            ),
            (
                "\u{1b}[0;33mThere are §a0§r of a max of 100 players online: \u{1b}[0m",
                online(100, &[]),
            ),
            ("There are 1/20 players online:\nSam", online(20, &["Sam"])),
            ("Unknown command", None),
        ] {
            assert_eq!(read_online(&plain(answer)), expected, "{answer}");
        }
    }

    #[test]
    fn names_cannot_add_to_a_command() {
        assert!(is_name("Sam_01") && is_name(".Sam"));
        for wrong in ["", ".", "@a", "Sam Kim", "Sam\nop", "a.b", "[x]"] {
            assert!(!is_name(wrong), "{wrong}");
        }
    }
}

//! Changes the config files of games the way their eggs describe it.

use std::fmt::Write;

use serde_json::{Map, Value, json};
use tokio::io::AsyncWriteExt;

use super::{ConfigFile, HOME, nested, text};
use crate::{error::ApiError, files::Files, properties, templates::Env};

const MOST_BYTES: u64 = 4 * 1024 * 1024;

/// What a placeholder such as `server.build.default.port` stands for, if the panel knows it.
fn lookup(name: &str, env: &Env) -> Option<String> {
    let variable = match name {
        "server.build.default.port" | "server.allocations.default.port" => "SERVER_PORT",
        "server.build.default.ip" | "server.allocations.default.ip" => "SERVER_IP",
        "server.build.memory" | "server.build.memory_limit" | "server.limits.memory" => {
            "SERVER_MEMORY"
        }
        _ => [
            "server.build.env.",
            "server.build.environment.",
            "server.environment.",
            "env.",
        ]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))?,
    };
    env.get(variable).cloned()
}

/// Fills in the placeholders that the panel knows, and keeps the others.
pub fn fill(text: &str, env: &Env) -> String {
    let mut filled = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        filled.push_str(before);
        let Some((name, after)) = after.split_once("}}") else {
            filled.push_str("{{");
            rest = after;
            continue;
        };
        match lookup(name.trim(), env) {
            Some(value) => filled.push_str(&value),
            None => {
                let _ = write!(filled, "{{{{{name}}}}}");
            }
        }
        rest = after;
    }
    filled + rest
}

/// Fills in a value. Returns nothing if it has a placeholder that the panel doesn't know.
fn fill_value(value: &Value, env: &Env) -> Option<Value> {
    let Value::String(text) = value else {
        return Some(value.clone());
    };
    let text = fill(text, env);
    (!text.contains("{{")).then_some(Value::String(text))
}

/// What to put in a place.
enum Change {
    Set(Value),
    /// Pairs of what has to be there now, and what replaces that.
    Swap(Vec<(String, Value)>),
}

impl Change {
    fn read(value: &Value, env: &Env) -> Option<Self> {
        if let Value::Object(pairs) = value {
            let pairs = pairs
                .iter()
                .filter_map(|(old, new)| Some((old.clone(), fill_value(new, env)?)));
            return Some(Self::Swap(pairs.collect()));
        }
        fill_value(value, env).map(Self::Set)
    }

    /// The new value for a place that has this one now.
    fn apply(&self, now: Option<&str>) -> Option<&Value> {
        match self {
            Self::Set(value) => Some(value),
            Self::Swap(pairs) => {
                let mut pairs = pairs.iter();
                pairs.find_map(|(old, new)| (Some(old.as_str()) == now).then_some(new))
            }
        }
    }
}

/// Writes a value for a file that only has text.
fn plain(value: &Value) -> String {
    match value {
        Value::Bool(yes) => yes.to_string(),
        other => text(other),
    }
}

/// Changes lines like `name=value`.
fn change_properties(file: &str, changes: &[(&str, Change)]) -> String {
    let mut missing: Vec<_> = changes.iter().collect();
    let mut result = String::new();
    for line in file.lines() {
        let found = properties::split(line).and_then(|(name, now)| {
            let (_, change) = changes.iter().find(|(changed, _)| *changed == name)?;
            missing.retain(|(changed, _)| *changed != name);
            Some((name, change.apply(Some(&properties::unescape(now)))?))
        });
        let _ = match found {
            Some((name, value)) => {
                writeln!(result, "{name}={}", properties::escape(&plain(value)))
            }
            None => writeln!(result, "{line}"),
        };
    }
    for (name, change) in missing {
        if let Some(value) = change.apply(None) {
            let _ = writeln!(result, "{name}={}", properties::escape(&plain(value)));
        }
    }
    result
}

/// Replaces every line that starts with a certain text.
fn change_lines(file: &str, changes: &[(&str, Change)]) -> String {
    let mut result = String::new();
    for line in file.lines() {
        let new = changes
            .iter()
            .filter(|(start, _)| line.starts_with(start))
            .find_map(|(_, change)| change.apply(Some(line)));
        let _ = match new {
            Some(new) => writeln!(result, "{}", plain(new)),
            None => writeln!(result, "{line}"),
        };
    }
    result
}

/// Splits `section.name` or `[some.section].name`.
fn ini_place(path: &str) -> (&str, &str) {
    let bracketed = path
        .strip_prefix('[')
        .and_then(|path| path.split_once("]."));
    bracketed.or(path.split_once('.')).unwrap_or(("", path))
}

/// Changes lines like `name=value` below a line like `[section]`.
fn change_ini(file: &str, changes: &[(&str, Change)]) -> String {
    let mut lines: Vec<String> = file.lines().map(Into::into).collect();
    for (path, change) in changes {
        let (section, name) = ini_place(path);
        let mut current = String::new();
        // Where a new line would go, if the section is there.
        let mut end = section.is_empty().then_some(0);
        let mut found = None;
        for (i, line) in lines.iter().enumerate() {
            let line = line.trim();
            if let Some(title) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
            {
                title.trim().clone_into(&mut current);
            }
            if current != section {
                continue;
            }
            if !line.is_empty() {
                end = Some(i + 1);
            }
            if let Some((key, value)) = line.split_once('=')
                && key.trim() == name
            {
                found = Some((i, value.trim().to_owned()));
                break;
            }
        }
        let now = found.as_ref().map(|(_, value)| value.as_str());
        let Some(value) = change.apply(now) else {
            continue;
        };
        let new = format!("{name}={}", plain(value));
        match (found, end) {
            (Some((i, _)), _) => lines[i] = new,
            (None, Some(end)) => lines.insert(end, new),
            (None, None) => lines.extend([format!("[{section}]"), new]),
        }
    }
    lines.iter().fold(String::new(), |mut text, line| {
        let _ = writeln!(text, "{line}");
        text
    })
}

/// Changes a value in a tree, by a path like `servers.*.list[0].port`.
fn change_tree(tree: &mut Value, path: &str, change: &Change) {
    let path = path.replace('[', ".").replace(']', "");
    let parts: Vec<&str> = path.split('.').filter(|part| !part.is_empty()).collect();
    change_part(tree, &parts, change);
}

fn change_part(tree: &mut Value, parts: &[&str], change: &Change) {
    let Some((part, rest)) = parts.split_first() else {
        let now = plain(tree);
        let now =
            matches!(tree, Value::String(_) | Value::Number(_) | Value::Bool(_)).then_some(&now);
        if let Some(value) = change.apply(now.map(String::as_str)) {
            // Games would not take a port that's written as a text.
            let number = value.as_str().and_then(|text| {
                let number: i64 = text.parse().ok()?;
                (number.to_string() == text).then_some(number)
            });
            *tree = number.map_or_else(|| value.clone(), Into::into);
        }
        return;
    };
    let creates = matches!(change, Change::Set(_));
    if tree.is_null() && creates && *part != "*" && part.parse::<usize>().is_err() {
        *tree = Value::Object(Map::new());
    }
    match tree {
        Value::Object(map) if *part == "*" => {
            map.values_mut()
                .for_each(|value| change_part(value, rest, change));
        }
        Value::Array(list) if *part == "*" => {
            list.iter_mut()
                .for_each(|value| change_part(value, rest, change));
        }
        Value::Object(map) => {
            if creates || map.contains_key(*part) {
                change_part(map.entry(*part).or_insert(Value::Null), rest, change);
            }
        }
        Value::Array(list) => {
            let value = part.parse().ok().and_then(|i: usize| list.get_mut(i));
            if let Some(value) = value {
                change_part(value, rest, change);
            }
        }
        _ => {}
    }
}

impl ConfigFile {
    pub fn read((path, value): (&String, &Value)) -> Option<Self> {
        let path = path.trim_start_matches("./").trim_start_matches('/');
        let is_inside = path.split('/').all(|part| !matches!(part, "" | "." | ".."));
        let find = nested(&value["find"]);
        let changes = match &find {
            Value::Object(find) => find.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            // How older eggs write it.
            Value::Array(find) => find
                .iter()
                .map(|one| (super::text(&one["match"]), one["replace_with"].clone()))
                .collect(),
            _ => Vec::new(),
        };
        is_inside.then(|| Self {
            path: path.into(),
            parser: super::text(&value["parser"]),
            changes,
        })
    }

    /// The same in the form that Wings takes. It fills in the placeholders that the panel doesn't
    /// know.
    pub fn for_wings(&self, env: &Env) -> Value {
        let filled = |value: &Value| match value {
            Value::String(text) => fill(text, env).into(),
            other => other.clone(),
        };
        let mut replace = Vec::new();
        for (place, value) in &self.changes {
            match value {
                Value::Object(pairs) => replace.extend(pairs.iter().map(|(old, new)| {
                    json!({ "match": place, "if_value": old, "replace_with": filled(new) })
                })),
                value => replace.push(json!({ "match": place, "replace_with": filled(value) })),
            }
        }
        let parser = if self.parser == "yml" {
            "yaml"
        } else {
            &self.parser
        };
        json!({ "file": self.path, "parser": parser, "replace": replace })
    }

    pub fn is_supported(&self) -> bool {
        matches!(
            self.parser.as_str(),
            "properties" | "file" | "ini" | "json" | "yaml" | "yml"
        )
    }

    /// The new contents of the file.
    fn change(&self, file: &str, env: &Env) -> Result<String, String> {
        let changes: Vec<(&str, Change)> = self
            .changes
            .iter()
            .filter_map(|(name, value)| Some((name.as_str(), Change::read(value, env)?)))
            .collect();
        let edit = |mut tree: Value| {
            for (path, change) in &changes {
                change_tree(&mut tree, path, change);
            }
            tree
        };
        let is_empty = file.trim().is_empty();
        Ok(match self.parser.as_str() {
            "properties" => change_properties(file, &changes),
            "ini" => change_ini(file, &changes),
            "file" => change_lines(file, &changes),
            "json" => {
                let tree = match is_empty {
                    true => Value::Null,
                    false => serde_json::from_str(file).map_err(|error| error.to_string())?,
                };
                let new = edit(tree.clone());
                if new == tree {
                    return Ok(file.into());
                }
                serde_json::to_string_pretty(&new).map_err(|error| error.to_string())? + "\n"
            }
            "yaml" | "yml" => {
                let tree: Value =
                    serde_yaml_ng::from_str(file).map_err(|error| error.to_string())?;
                let new = edit(tree.clone());
                // Writing it again would lose the comments.
                if new == tree {
                    return Ok(file.into());
                }
                serde_yaml_ng::to_string(&new).map_err(|error| error.to_string())?
            }
            _ => return Err("the panel can't change this kind of file".into()),
        })
    }

    /// Changes the file of a service, and makes it if it isn't there yet.
    pub async fn apply(&self, files: &Files, env: &Env) -> Result<(), String> {
        let path = format!("{HOME}/{}", self.path);
        let file = files.start_of(&path, MOST_BYTES + 1).await;
        if file
            .as_ref()
            .is_some_and(|file| file.len() as u64 > MOST_BYTES)
        {
            return Err("it's too large".into());
        }
        let file = file.unwrap_or_default();
        let new = self.change(&file, env)?;
        if new.trim().is_empty() || new.lines().eq(file.lines()) {
            return Ok(());
        }
        write(files, &self.path, &new)
            .await
            .map_err(|error| format!("{error:?}"))
    }
}

pub async fn write(files: &Files, path: &str, text: &str) -> Result<(), ApiError> {
    let mut folder = HOME.to_owned();
    let folders = path.rsplit_once('/').map_or("", |(folders, _)| folders);
    for name in folders.split('/').filter(|name| !name.is_empty()) {
        let _ = write!(folder, "/{name}");
        // Most of them are already there. If it fails otherwise, so does saving the file.
        let _ = files.sftp.create_dir(&folder).await;
    }
    files
        .save(&format!("{HOME}/{path}"), async |file| {
            file.write_all(text.as_bytes())
                .await
                .map_err(ApiError::internal)
        })
        .await
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{ConfigFile, fill};
    use crate::templates::Env;

    fn change(parser: &str, find: Value, file: &str) -> String {
        let env: Env = [("SERVER_PORT", "7000"), ("NAME", "My game")]
            .map(|(name, value)| (name.into(), value.into()))
            .into();
        let config = json!({ "parser": parser, "find": find });
        let config = ConfigFile::read((&"a/b.cfg".into(), &config)).unwrap();
        config.change(file, &env).unwrap()
    }

    #[test]
    fn placeholders_are_filled_in() {
        let env = Env::from([("A".into(), "1".into())]);
        let filled = fill(
            "{{server.build.env.A}} {{ env.A }} {{A}} {{env.B}} {{x",
            &env,
        );
        assert_eq!(filled, "1 1 {{A}} {{env.B}} {{x");
    }

    #[test]
    fn files_stay_inside_the_server() {
        for path in ["../a", "a/../../b", "a//b", ""] {
            assert!(
                ConfigFile::read((&path.into(), &json!({}))).is_none(),
                "{path}"
            );
        }
    }

    #[test]
    fn properties_and_lines_are_changed() {
        let find = json!({
            "server-port": "{{server.build.default.port}}",
            "motd": "{{server.build.env.NAME}}",
            "x": "{{config.docker.interface}}",
            "pvp": true,
        });
        let file = "#hi\nserver-port=1\nx=2\n";
        assert_eq!(
            change("properties", find, file),
            "#hi\nserver-port=7000\nx=2\nmotd=My game\npvp=true\n"
        );
        let find = json!({ "port ": "port {{server.build.default.port}}" });
        assert_eq!(
            change("file", find, "a\n port 1\nport 1\n"),
            "a\n port 1\nport 7000\n"
        );
    }

    #[test]
    fn ini_files_are_changed() {
        let find = json!({
            "Net.Port": "{{server.build.default.port}}",
            "[/Script/Game.Mode].Max": 5,
            "New.a": "b",
            "top": "1",
        });
        let file = "[Net]\nPort = 1\n\n[/Script/Game.Mode]\nMin=1\n\n[Other]\nPort=1\n";
        assert_eq!(
            change("ini", find, file),
            "top=1\n[Net]\nPort=7000\n\n[/Script/Game.Mode]\nMin=1\nMax=5\n\n[Other]\nPort=1\n[New]\na=b\n"
        );
    }

    #[test]
    fn trees_are_changed() {
        let find = json!({
            "listeners[0].host": "0.0.0.0:{{server.build.default.port}}",
            "listeners[1].host": "x",
            "servers.*.address": { "localhost": "10.0.0.1" },
            "port": "{{server.build.default.port}}",
            "new.name": "{{server.build.env.NAME}}",
        });
        let tree = json!({
            "z": 1, "port": 1, "listeners": [{ "host": "a", "max": 1 }],
            "servers": { "a": { "address": "localhost" }, "b": { "address": "other" }, "c": {} },
        });
        let expected = json!({
            "z": 1, "port": 7000, "listeners": [{ "host": "0.0.0.0:7000", "max": 1 }],
            "servers": { "a": { "address": "10.0.0.1" }, "b": { "address": "other" }, "c": {} },
            "new": { "name": "My game" },
        });
        let changed = change("json", find.clone(), &tree.to_string());
        assert_eq!(serde_json::from_str::<Value>(&changed).unwrap(), expected);
        // What's first stays first.
        assert!(changed.find("\"z\"") < changed.find("\"port\""));
        let yaml = change("yaml", find, &serde_yaml_ng::to_string(&tree).unwrap());
        assert_eq!(serde_yaml_ng::from_str::<Value>(&yaml).unwrap(), expected);
        let same = "a: 1 # why\n";
        assert_eq!(change("yaml", json!({ "a": "1" }), same), same);
        assert_eq!(
            change("json", json!({ "a.b": "1" }), ""),
            "{\n  \"a\": {\n    \"b\": 1\n  }\n}\n"
        );
    }
}

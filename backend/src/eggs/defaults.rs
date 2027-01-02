//! The eggs that come with the panel.

use std::collections::{HashMap, HashSet};

use sqlx::{PgPool, types::Json};

use super::Egg;

pub struct Default {
    id: &'static str,
    group: &'static str,
    /// Where newer versions of it are.
    url: &'static str,
    file: &'static str,
}

const MINECRAFT: &str = "Minecraft";
const SURVIVAL: &str = "Survival and building";
const SOURCE: &str = "Source Engine";
const VOICE: &str = "Voice servers";

macro_rules! game_egg {
    ($group:expr, $id:literal, $path:literal) => {
        Default {
            id: $id,
            group: $group,
            url: concat!("https://github.com/pterodactyl/game-eggs/blob/main/", $path),
            file: include_str!(concat!("../../eggs/", $id, ".json")),
        }
    };
}

macro_rules! panel_egg {
    ($group:expr, $id:literal, $path:literal) => {
        Default {
            id: $id,
            group: $group,
            url: concat!(
                "https://github.com/pterodactyl/panel/blob/2.0-develop/database/Seeders/eggs/",
                $path
            ),
            file: include_str!(concat!("../../eggs/", $id, ".json")),
        }
    };
}

pub const ALL: &[Default] = &[
    game_egg!(
        MINECRAFT,
        "minecraft/bedrock",
        "minecraft/bedrock/bedrock/egg-vanilla-bedrock.json"
    ),
    panel_egg!(
        MINECRAFT,
        "minecraft/bungeecord",
        "minecraft/egg-bungeecord.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/curseforge",
        "minecraft/java/curseforge/egg-curse-forge-generic.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/fabric",
        "minecraft/java/fabric/egg-fabric.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/folia",
        "minecraft/java/folia/egg-folia.json"
    ),
    panel_egg!(
        MINECRAFT,
        "minecraft/forge",
        "minecraft/egg-forge-minecraft.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/modrinth",
        "minecraft/java/modrinth/egg-modrinth-generic.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/neoforge",
        "minecraft/java/neoforge/egg-neoforge.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/paper",
        "minecraft/java/paper/egg-paper.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/pocketmine",
        "minecraft/bedrock/pocketmine_mp/egg-pocketmine-m-p.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/purpur",
        "minecraft/java/purpur/egg-purpur.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/quilt",
        "minecraft/java/quilt/egg-quilt.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/spigot",
        "minecraft/java/spigot/egg-spigot.json"
    ),
    panel_egg!(
        MINECRAFT,
        "minecraft/sponge",
        "minecraft/egg-sponge--sponge-vanilla.json"
    ),
    panel_egg!(
        MINECRAFT,
        "minecraft/vanilla",
        "minecraft/egg-vanilla-minecraft.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/velocity",
        "minecraft/proxy/java/velocity/egg-velocity.json"
    ),
    game_egg!(
        MINECRAFT,
        "minecraft/waterfall",
        "minecraft/proxy/java/waterfall/egg-waterfall.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/ark-ascended",
        "ark_survival_ascended/egg-ark-survival-ascended.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/ark-evolved",
        "ark_survival_evolved/egg-ark--survival-evolved.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/core-keeper",
        "core_keeper/egg-core-keeper.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/dont-starve",
        "dont_starve/egg-don-t-starve-together.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/enshrouded",
        "enshrouded/egg-enshrouded.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/factorio",
        "factorio/factorio/egg-factorio.json"
    ),
    game_egg!(SURVIVAL, "survival/hytale", "hytale/egg-hytale.json"),
    game_egg!(SURVIVAL, "survival/palworld", "palworld/egg-palworld.json"),
    game_egg!(
        SURVIVAL,
        "survival/project-zomboid",
        "project_zomboid/egg-project-zomboid.json"
    ),
    panel_egg!(SURVIVAL, "survival/rust", "rust/egg-rust.json"),
    game_egg!(
        SURVIVAL,
        "survival/satisfactory",
        "satisfactory/egg-satisfactory.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/sons-of-the-forest",
        "sonsoftheforest/egg-sons-of-the-forest.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/terraria",
        "terraria/vanilla/egg-terraria-vanilla.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/tmodloader",
        "terraria/tmodloader/egg-t-modloader.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/v-rising",
        "v_rising/v_rising_vanilla/egg-v-rising.json"
    ),
    game_egg!(
        SURVIVAL,
        "survival/valheim",
        "valheim/valheim_vanilla/egg-valheim.json"
    ),
    game_egg!(
        SOURCE,
        "source/counter-strike-2",
        "counter_strike/counter_strike_2/egg-counter--strike2.json"
    ),
    game_egg!(
        SOURCE,
        "source/counter-strike-source",
        "counter_strike/counter_strike_source/egg-counter--strike--source.json"
    ),
    panel_egg!(
        SOURCE,
        "source/custom",
        "source-engine/egg-custom-source-engine-game.json"
    ),
    game_egg!(SOURCE, "source/garrys-mod", "gmod/egg-garry-s-mod.json"),
    game_egg!(
        SOURCE,
        "source/left-4-dead-2",
        "left4dead_2/egg-left4dead_2.json"
    ),
    game_egg!(
        SOURCE,
        "source/team-fortress-2",
        "team_fortress_2/egg-team-fortress-2.json"
    ),
    panel_egg!(
        VOICE,
        "voice/mumble",
        "voice-servers/egg-mumble-server.json"
    ),
    panel_egg!(
        VOICE,
        "voice/teamspeak",
        "voice-servers/egg-teamspeak3-server.json"
    ),
];

/// Adds the eggs that weren't added before, and updates those that nobody replaced.
pub async fn add(db: &PgPool) -> Result<(), sqlx::Error> {
    let added: Vec<String> = sqlx::query_scalar("SELECT id FROM default_eggs")
        .fetch_all(db)
        .await?;
    let added: HashSet<String> = added.into_iter().collect();
    let current: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT default_egg, file FROM eggs WHERE default_egg IS NOT NULL")
            .fetch_all(db)
            .await?;
    let current: HashMap<String, Option<String>> = current.into_iter().collect();
    for default in ALL {
        let is_old = current
            .get(default.id)
            .is_some_and(|file| file.as_deref() != Some(default.file));
        if added.contains(default.id) && !is_old {
            continue;
        }
        let Ok(egg) = Egg::read(default.file) else {
            tracing::error!(default.id, "couldn't read one of the panel's own eggs");
            continue;
        };
        if is_old {
            // It keeps its name, because another egg could have the new one.
            sqlx::query("UPDATE eggs SET egg = $2, file = $3, url = $4 WHERE default_egg = $1")
                .bind(default.id)
                .bind(Json(egg))
                .bind(default.file)
                .bind(default.url)
                .execute(db)
                .await?;
            continue;
        }
        // Someone's own egg with this name stays as it is, and only gets the group.
        sqlx::query(
            "WITH added AS (INSERT INTO default_eggs (id) VALUES ($1) ON CONFLICT DO NOTHING RETURNING id)
             INSERT INTO eggs (name, egg, file, url, group_name, default_egg)
             SELECT $2, $3, $4, $5, $6, id FROM added
             ON CONFLICT (lower(name)) DO UPDATE
             SET group_name = coalesce(eggs.group_name, excluded.group_name)",
        )
        .bind(default.id)
        .bind(egg.name.clone())
        .bind(Json(egg))
        .bind(default.file)
        .bind(default.url)
        .bind(default.group)
        .execute(db)
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{ALL, Egg};

    #[test]
    fn the_panels_own_eggs_work() {
        let mut names = HashSet::new();
        for default in ALL {
            let egg = Egg::read(default.file).unwrap_or_else(|_| panic!("{}", default.id));
            assert!(names.insert(egg.name.to_lowercase()), "{}", default.id);
            assert!(egg.install.is_some(), "{}", default.id);
            for file in &egg.files {
                assert!(file.is_supported(), "{} {}", default.id, file.path);
            }
            // The defaults work, except for what someone has to fill in.
            for variable in &egg.variables {
                assert!(
                    variable.default.is_empty() || variable.accepts(&variable.default),
                    "{} {}",
                    default.id,
                    variable.name
                );
            }
        }
    }
}

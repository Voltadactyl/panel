//! Measures what services use, for their graphs.

use std::{collections::HashMap, time::Duration, time::Instant};

use axum::{
    Json,
    extract::{Path, Query, State},
};
use bollard::Docker;
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;

use crate::{
    AppState, compose,
    docker::{self, Counters},
    error::ApiError,
    services::{self, Measured, Running},
};

/// The counters of each container the last time, because Docker only counts up.
pub type Before = HashMap<String, (Instant, Counters)>;

/// Measures every service each minute.
pub async fn watch(state: AppState) {
    let mut before = Before::new();
    let mut every = tokio::time::interval(Duration::from_secs(60));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut round = 0u64;
    loop {
        every.tick().await;
        if let Err(error) = measure(&state, &mut before).await {
            tracing::error!(?error, "couldn't save what services use");
        }
        if round.is_multiple_of(60)
            && let Err(error) = tidy(&state).await
        {
            tracing::error!(?error, "couldn't tidy up what services used");
        }
        round += 1;
    }
}

pub async fn measure(state: &AppState, before: &mut Before) -> Result<(), ApiError> {
    let running = services::running(state).await?;
    before.retain(|name, _| running.iter().any(|one| one.container == *name));
    let measured: Vec<_> = stream::iter(running)
        .map(async |service| {
            // One that doesn't answer shouldn't hold up the rest.
            let docker = match &service.source {
                Measured::Docker(docker) => docker,
                Measured::Wings(usage) => {
                    let counters = Counters {
                        cpu_nanos: 0,
                        memory: usage.memory_bytes,
                        received: usage.network.rx_bytes,
                        sent: usage.network.tx_bytes,
                    };
                    let cpu = Some(usage.cpu_absolute);
                    return Some((service, Instant::now(), counters, cpu, None));
                }
            };
            let counters = docker::counters_of(
                docker,
                &service.container,
                service.template == compose::TEMPLATE,
            );
            let counters = timeout(Duration::from_secs(10), counters).await.ok()??;
            let at = Instant::now();
            let players = players(docker, &service).await;
            Some((service, at, counters, None, players))
        })
        .buffer_unordered(8)
        .filter_map(async |one| one)
        .collect()
        .await;

    for (service, at, counters, cpu, players) in measured {
        let last = before.insert(service.container, (at, counters));
        let Some((then, last)) = last else { continue };
        let seconds = at.duration_since(then).as_secs_f64();
        let rate = |now: u64, last: u64| {
            // It starts at zero again when a container restarts.
            let change = now.checked_sub(last).unwrap_or(now);
            change as f64 / seconds.max(0.001)
        };
        // Wings already knows this one.
        let cpu = cpu.unwrap_or_else(|| rate(counters.cpu_nanos, last.cpu_nanos) / 1e9 * 100.0);
        // Postgres rejects it if the service was just removed, which is fine.
        sqlx::query(
            "INSERT INTO usage (service_id, cpu, memory, received, sent, players)
             SELECT id, $2, $3, $4, $5, $6 FROM services WHERE id = $1",
        )
        .bind(service.id)
        .bind(cpu as f32)
        .bind(counters.memory as i64)
        .bind(rate(counters.received, last.received) as i64)
        .bind(rate(counters.sent, last.sent) as i64)
        .bind(players)
        .execute(&state.db)
        .await?;
    }
    Ok(())
}

/// Asks a game how many people play on it, in the same way as a player's server list.
async fn players(docker: &Docker, service: &Running) -> Option<i32> {
    let status = match service.template.as_str() {
        "minecraft" | "velocity" | "bungeecord" | "waterfall" => "status --show-player-count",
        "minecraft-bedrock" => "status-bedrock",
        _ => return None,
    };
    let script = format!(
        "mc-monitor {status} --host 127.0.0.1 --port {}",
        service.port
    );
    let answer = docker::run(docker, &service.container, &script, Vec::new());
    let answer = timeout(Duration::from_secs(10), answer).await.ok()?.ok()?;
    read_players(&answer)
}

/// Reads "3", or "127.0.0.1:19132 : version=1.21 online=3 max=20".
fn read_players(answer: &str) -> Option<i32> {
    let count = match answer.split_once("online=") {
        Some((_, rest)) => rest.split(|c: char| !c.is_ascii_digit()).next()?,
        None => answer.trim(),
    };
    count.parse().ok().filter(|count| *count >= 0)
}

/// Keeps every minute for two days, averages for a month, and nothing after that.
async fn tidy(state: &AppState) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM usage WHERE at < now() - interval '31 days'")
        .execute(&state.db)
        .await?;
    sqlx::query(
        "WITH old AS (
             DELETE FROM usage
             WHERE NOT is_average
               AND at < date_bin('15 minutes', now() - interval '2 days', 'epoch')
             RETURNING *
         )
         INSERT INTO usage (service_id, at, cpu, memory, received, sent, players, is_average)
         SELECT service_id, date_bin('15 minutes', at, 'epoch'), avg(cpu), avg(memory),
                avg(received), avg(sent), max(players), TRUE
         FROM old GROUP BY 1, 2",
    )
    .execute(&state.db)
    .await?;
    Ok(())
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Range {
    Hour,
    Day,
    Week,
    Month,
}

#[derive(Deserialize)]
pub struct Asked {
    range: Range,
}

#[derive(Serialize)]
pub struct Usage {
    /// When it begins, as a Unix timestamp in seconds.
    start: i64,
    /// How many seconds there are between two points.
    step: i64,
    /// How many points there are, with the ones that are missing.
    count: i64,
    /// Only the times when the service ran.
    points: Vec<Point>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Point {
    at: i64,
    cpu: f64,
    memory: i64,
    received: i64,
    sent: i64,
    players: Option<i32>,
}

pub async fn show(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(Asked { range }): Query<Asked>,
) -> Result<Json<Usage>, ApiError> {
    let (step, count) = match range {
        Range::Hour => (60, 60),
        Range::Day => (10 * 60, 144),
        Range::Week => (60 * 60, 168),
        Range::Month => (4 * 60 * 60, 180),
    };
    let now: i64 = sqlx::query_scalar("SELECT extract(epoch FROM now())::bigint")
        .fetch_one(&state.db)
        .await?;
    // The last one is still going on.
    let start = now - now % step - (count - 1) * step;
    let points = sqlx::query_as(
        "SELECT (floor(extract(epoch FROM at) / $3) * $3)::bigint AS at,
                avg(cpu)::float8 AS cpu, avg(memory)::bigint AS memory,
                avg(received)::bigint AS received, avg(sent)::bigint AS sent,
                max(players) AS players
         FROM usage WHERE service_id = $1 AND at >= to_timestamp($2)
         GROUP BY 1 ORDER BY 1",
    )
    .bind(id)
    .bind(start as f64)
    .bind(step)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Usage {
        start,
        step,
        count,
        points,
    }))
}

#[cfg(test)]
mod tests {
    use super::read_players;

    #[test]
    fn player_counts_are_read() {
        assert_eq!(read_players("3\n"), Some(3));
        let bedrock = "127.0.0.1:19132 : version=1.21.50 online=12 max=20\n";
        assert_eq!(read_players(bedrock), Some(12));
        assert_eq!(read_players(""), None);
        assert_eq!(read_players("failed to ping"), None);
    }
}

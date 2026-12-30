//! The ports on each node that its services can open to the internet.

use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};

use crate::{AppState, activity::Log, error::ApiError, nodes};

/// The most ports that can be added at once.
const MOST: usize = 1000;

#[derive(Serialize, sqlx::FromRow)]
pub struct Allocation {
    node_id: i64,
    port: i32,
    /// The service that uses it.
    service_id: Option<i64>,
    service_name: Option<String>,
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Vec<Allocation>>, ApiError> {
    let allocations = sqlx::query_as(
        "SELECT a.node_id, a.port, s.id AS service_id, s.name AS service_name
         FROM allocations a
         LEFT JOIN services s ON s.node_id = a.node_id
              AND (s.public_port = a.port OR a.port = ANY(s.extra_ports))
         ORDER BY a.node_id, a.port",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(allocations))
}

#[derive(Deserialize)]
pub struct NewAllocations {
    ports: String,
}

pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Path(node): Path<i64>,
    Json(new): Json<NewAllocations>,
) -> Result<StatusCode, ApiError> {
    let ports = read_ports(&new.ports)?;
    let added = sqlx::query(
        "INSERT INTO allocations (node_id, port) SELECT $1, unnest($2::INTEGER[])
         ON CONFLICT DO NOTHING",
    )
    .bind(node)
    .bind(ports)
    .execute(&state.db)
    .await
    .map_err(|error| match error.as_database_error() {
        Some(db) if db.is_foreign_key_violation() => {
            ApiError::NotFound("This node no longer exists.")
        }
        _ => error.into(),
    })?;
    if added.rows_affected() == 0 {
        return Err(ApiError::Conflict("This node already has these ports."));
    }
    let node = nodes::name(&state.db, node).await?;
    let target = format!("{} on {node}", new.ports.trim());
    log.write("Added ports", &target).await;
    Ok(StatusCode::CREATED)
}

pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path((node, port)): Path<(i64, i32)>,
) -> Result<StatusCode, ApiError> {
    let is_used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM services WHERE node_id = $1 AND $2 = ANY(extra_ports))",
    )
    .bind(node)
    .bind(port)
    .fetch_one(&state.db)
    .await?;
    if is_used {
        return Err(ApiError::Conflict(
            "A service uses this port as an extra port. Change that first.",
        ));
    }
    let removed = sqlx::query("DELETE FROM allocations WHERE node_id = $1 AND port = $2")
        .bind(node)
        .bind(port)
        .execute(&state.db)
        .await
        .map_err(|error| match error.as_database_error() {
            Some(db) if db.is_foreign_key_violation() => {
                ApiError::Conflict("A service uses this port. Change its public port first.")
            }
            _ => error.into(),
        })?;
    if removed.rows_affected() == 0 {
        return Err(ApiError::NotFound("This port was already removed."));
    }
    let node = nodes::name(&state.db, node).await?;
    log.write("Removed port", &format!("{port} on {node}"))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Reads ports and ranges, such as `80, 25565-25570`.
pub fn read_ports(text: &str) -> Result<Vec<i32>, ApiError> {
    let invalid =
        || ApiError::Invalid("Enter ports from 1 to 65535, such as 25565 or 25565-25570.");
    let mut ports = BTreeSet::new();
    for part in text
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        let first: u16 = first.trim().parse().map_err(|_| invalid())?;
        let last: u16 = last.trim().parse().map_err(|_| invalid())?;
        if first == 0 || last < first {
            return Err(invalid());
        }
        ports.extend(i32::from(first)..=i32::from(last));
        if ports.len() > MOST {
            return Err(ApiError::Invalid("Add at most 1000 ports at once."));
        }
    }
    if ports.is_empty() {
        return Err(invalid());
    }
    Ok(ports.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::read_ports;

    #[test]
    fn reads_ports_and_ranges() {
        assert_eq!(read_ports("80").unwrap(), [80]);
        assert_eq!(read_ports("82, 80-81,80,").unwrap(), [80, 81, 82]);
        assert_eq!(read_ports("65535").unwrap(), [65535]);
        assert_eq!(read_ports("1-1000").unwrap().len(), 1000);
        for bad in ["", ",", "0", "65536", "5-4", "-5", "a", "1-2-3", "1-1001"] {
            assert!(read_ports(bad).is_err(), "{bad}");
        }
    }
}

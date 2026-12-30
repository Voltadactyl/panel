//! Gives game servers a name to join with. On domains at Cloudflare the panel makes the DNS
//! records itself, and for other domains it says which ones to make.

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{sync::Mutex as AsyncMutex, time::timeout};

use crate::{
    AppState,
    activity::Log,
    error::ApiError,
    secrets::Sealed,
    services::{self, Addressed},
};

/// How the panel recognizes the records it made.
const COMMENT: &str = "Made by Voltadactyl";

/// How long to wait before trying the same thing again.
const PAUSE: Duration = Duration::from_secs(5 * 60);

type Failure = (Instant, Vec<Wanted>, String);

#[derive(Default)]
pub struct Dns {
    turn: AsyncMutex<()>,
    /// What didn't work: when, for which records, and why.
    failed: Mutex<HashMap<i64, Failure>>,
    /// The records that couldn't be deleted.
    stuck: Mutex<HashMap<i64, Instant>>,
    /// The panel's own address on the internet, if someone asked.
    own: Mutex<Option<(Instant, String)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[derive(sqlx::FromRow)]
struct Domain {
    id: i64,
    domain: String,
    zone: String,
    token: Sealed,
    server_ip: String,
}

async fn domains(state: &AppState) -> Result<Vec<Domain>, sqlx::Error> {
    sqlx::query_as("SELECT id, domain, zone, token, server_ip FROM domains ORDER BY id")
        .fetch_all(&state.db)
        .await
}

/// A DNS record that a service needs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Wanted {
    kind: &'static str,
    name: String,
    /// For an SRV record, this is its priority, weight, port and target.
    content: String,
}

/// The records for a service that runs on the server with this address.
fn wanted(service: &Addressed, server: &str) -> Vec<Wanted> {
    let kind = match server.parse() {
        Ok(IpAddr::V4(_)) => "A",
        Ok(IpAddr::V6(_)) => "AAAA",
        Err(_) => "CNAME",
    };
    let mut records = vec![Wanted {
        kind,
        name: service.address.clone(),
        content: server.into(),
    }];
    if service.finds_port {
        records.push(Wanted {
            kind: "SRV",
            name: format!("_minecraft._tcp.{}", service.address),
            content: format!("0 5 {} {}", service.port, service.address),
        });
    }
    records
}

/// One request to Cloudflare. Fails with a reason that an admin can act on.
async fn ask(
    state: &AppState,
    token: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let url = format!("{}{path}", state.sites.cloudflare);
    let mut request = state.http.request(method, url).bearer_auth(token);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let answer = async {
        let response = request.send().await?;
        let status = response.status();
        let answer: Value = response.json().await?;
        Ok::<_, reqwest::Error>((status, answer))
    };
    let answer = timeout(Duration::from_secs(20), answer).await;
    let (status, mut answer) = answer
        .map_err(|_| "Cloudflare took too long to answer.")?
        .map_err(|error| {
            tracing::warn!(%error, "couldn't ask Cloudflare");
            "The panel can't reach Cloudflare."
        })?;
    if status.is_success() && answer["success"] == true {
        return Ok(answer["result"].take());
    }
    if status == 404 {
        return Err(GONE.into());
    }
    let reason = answer["errors"][0]["message"].as_str();
    let reason: String = reason.unwrap_or("no reason").chars().take(300).collect();
    Err(format!("Cloudflare said: {reason}"))
}

const GONE: &str = "Cloudflare doesn't have this anymore.";

/// Cloudflare's own form of a record.
fn write(record: &Wanted) -> Value {
    let mut body = json!({
        "type": record.kind, "name": record.name, "ttl": 60, "comment": COMMENT,
    });
    let parts: Vec<&str> = record.content.split(' ').collect();
    if let ("SRV", [priority, weight, port, target]) = (record.kind, &parts[..]) {
        let number = |text: &str| text.parse::<u16>().unwrap_or(0);
        body["data"] = json!({
            "priority": number(priority), "weight": number(weight),
            "port": number(port), "target": target,
        });
    } else {
        body["content"] = json!(record.content);
        // Its proxy only passes on websites.
        body["proxied"] = json!(false);
    }
    body
}

/// Whether a record at Cloudflare is one that the panel made earlier, and the same as this one.
fn is_ours(found: &Value, record: &Wanted) -> bool {
    let new = write(record);
    let is_same = if record.kind == "SRV" {
        ["port", "target"]
            .iter()
            .all(|name| found["data"][name] == new["data"][name])
    } else {
        found["content"] == new["content"]
    };
    is_same && found["type"] == record.kind && found["comment"] == COMMENT
}

/// Makes a record and returns what Cloudflare calls it. Leaves records from someone else alone.
async fn make(state: &AppState, domain: &Domain, record: &Wanted) -> Result<String, String> {
    let path = format!("/zones/{}/dns_records", domain.zone);
    let query = format!("{path}?name.exact={}&per_page=100", record.name);
    let found = ask(state, &domain.token, Method::GET, &query, None).await?;
    let same_name = found.as_array().into_iter().flatten().filter(|found| {
        found["name"] == record.name.as_str()
            && matches!(found["type"].as_str(), Some("A" | "AAAA" | "CNAME" | "SRV"))
    });
    let mut made = None;
    for found in same_name {
        if !is_ours(found, record) {
            return Err(format!(
                "{} already has a DNS record that the panel didn't make. Choose another name, \
                 or delete that record at Cloudflare.",
                record.name
            ));
        }
        made = Some(found.clone());
    }
    let made = match made {
        Some(made) => made,
        None => {
            let body = Some(write(record));
            ask(state, &domain.token, Method::POST, &path, body).await?
        }
    };
    let id = made["id"].as_str().map(String::from);
    id.ok_or("Cloudflare gave an answer that the panel doesn't understand.".into())
}

async fn delete(state: &AppState, domain: &Domain, record: &str) -> Result<(), String> {
    let path = format!("/zones/{}/dns_records/{record}", domain.zone);
    match ask(state, &domain.token, Method::DELETE, &path, None).await {
        Err(reason) if reason != GONE => Err(reason),
        _ => Ok(()),
    }
}

#[derive(sqlx::FromRow)]
struct Made {
    id: i64,
    domain_id: i64,
    service_id: i64,
    kind: String,
    name: String,
    content: String,
    record: String,
}

impl Made {
    fn is(&self, domain: i64, service: i64, record: &Wanted) -> bool {
        (self.domain_id, self.service_id) == (domain, service)
            && (self.kind.as_str(), &self.name, &self.content)
                == (record.kind, &record.name, &record.content)
    }
}

async fn all_made(state: &AppState) -> Result<Vec<Made>, sqlx::Error> {
    sqlx::query_as("SELECT id, domain_id, service_id, kind, name, content, record FROM dns_records")
        .fetch_all(&state.db)
        .await
}

/// Keeps the records at Cloudflare the same as what the services need. This also notices when a
/// service moved, got another port or was removed.
pub async fn watch(state: AppState) {
    loop {
        if let Err(error) = sync(&state).await {
            tracing::error!(?error, "couldn't update DNS records");
        }
        tokio::time::sleep(Duration::from_secs(15)).await;
    }
}

/// Updates the records right away, without waiting for it.
fn sync_soon(state: &AppState) {
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(error) = sync(&state).await {
            tracing::error!(?error, "couldn't update DNS records");
        }
    });
}

async fn sync(state: &AppState) -> Result<(), ApiError> {
    let _turn = state.dns.turn.lock().await;
    let domains = domains(state).await?;
    let mut needed = Vec::new();
    for service in services::addressed(state, None).await? {
        let domain = domains
            .iter()
            .find(|domain| Some(domain.id) == service.domain_id);
        if let Some(domain) = domain {
            let server = service.host.as_ref().unwrap_or(&domain.server_ip);
            needed.push((domain, service.id, wanted(&service, server)));
        }
    }
    lock(&state.dns.failed).retain(|id, _| needed.iter().any(|(_, service, _)| service == id));

    // Old ones go first, because they can have the same name as new ones.
    let made = all_made(state).await?;
    let (current, old): (Vec<_>, Vec<_>) = made.into_iter().partition(|made| {
        needed.iter().any(|(domain, service, records)| {
            records
                .iter()
                .any(|record| made.is(domain.id, *service, record))
        })
    });
    lock(&state.dns.stuck).retain(|id, _| old.iter().any(|made| made.id == *id));
    for made in old {
        let is_stuck = lock(&state.dns.stuck)
            .get(&made.id)
            .is_some_and(|since| since.elapsed() < PAUSE);
        let Some(domain) = domains.iter().find(|domain| domain.id == made.domain_id) else {
            continue;
        };
        if is_stuck {
            continue;
        }
        if let Err(reason) = delete(state, domain, &made.record).await {
            tracing::warn!(reason, name = made.name, "couldn't delete a DNS record");
            lock(&state.dns.stuck).insert(made.id, Instant::now());
            continue;
        }
        sqlx::query("DELETE FROM dns_records WHERE id = $1")
            .bind(made.id)
            .execute(&state.db)
            .await?;
    }

    for (domain, service, records) in needed {
        let missing: Vec<_> = records
            .into_iter()
            .filter(|record| {
                !current
                    .iter()
                    .any(|made| made.is(domain.id, service, record))
            })
            .collect();
        let has_failed = lock(&state.dns.failed)
            .get(&service)
            .is_some_and(|(since, records, _)| *records == missing && since.elapsed() < PAUSE);
        if has_failed {
            continue;
        }
        let mut problem = None;
        for record in &missing {
            match make(state, domain, record).await {
                Ok(id) => {
                    sqlx::query(
                        "INSERT INTO dns_records
                             (domain_id, service_id, kind, name, content, record)
                         VALUES ($1, $2, $3, $4, $5, $6)",
                    )
                    .bind(domain.id)
                    .bind(service)
                    .bind(record.kind)
                    .bind(&record.name)
                    .bind(&record.content)
                    .bind(id)
                    .execute(&state.db)
                    .await?;
                }
                Err(reason) => {
                    problem = Some(reason);
                    break;
                }
            }
        }
        let mut failed = lock(&state.dns.failed);
        match problem {
            Some(reason) => failed.insert(service, (Instant::now(), missing, reason)),
            None => failed.remove(&service),
        };
    }
    Ok(())
}

/// Gives a new game server a name on the first domain, if there is one.
pub async fn give(state: &AppState, id: i64, name: &str) -> Result<(), ApiError> {
    let first: Option<(i64, String)> =
        sqlx::query_as("SELECT id, domain FROM domains ORDER BY id LIMIT 1")
            .fetch_optional(&state.db)
            .await?;
    let Some((domain_id, domain)) = first else {
        return Ok(());
    };
    for number in 1..=20 {
        let label = match number {
            1 => name.to_owned(),
            _ => format!("{name}-{number}"),
        };
        let address = format!("{label}.{domain}");
        let given = sqlx::query(
            "UPDATE services SET address = $2, domain_id = $3
             WHERE id = $1 AND NOT EXISTS (SELECT 1 FROM services WHERE address = $2)",
        )
        .bind(id)
        .bind(address)
        .bind(domain_id)
        .execute(&state.db)
        .await?;
        if given.rows_affected() > 0 {
            sync_soon(state);
            break;
        }
    }
    Ok(())
}

/// A domain without its token, which never leaves the backend.
#[derive(Serialize, sqlx::FromRow)]
pub struct View {
    id: i64,
    domain: String,
    server_ip: String,
    services: i64,
}

#[derive(Serialize)]
pub struct Overview {
    domains: Vec<View>,
    /// The address that the panel's server seems to have.
    own_address: Option<String>,
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Overview>, ApiError> {
    let domains = sqlx::query_as(
        "SELECT id, domain, server_ip,
                (SELECT count(*) FROM services WHERE domain_id = domains.id) AS services
         FROM domains ORDER BY id",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Overview {
        domains,
        own_address: own_address(&state).await,
    }))
}

/// Finds out which address the panel's own server uses on the internet.
async fn own_address(state: &AppState) -> Option<String> {
    let known = lock(&state.dns.own).clone();
    if let Some((since, address)) = known
        && since.elapsed() < Duration::from_secs(60 * 60)
    {
        return Some(address);
    }
    let ask = async {
        let response = state.http.get(&state.sites.trace).send().await.ok()?;
        response.text().await.ok()
    };
    let text = timeout(Duration::from_secs(4), ask).await.ok()??;
    let address = text.lines().find_map(|line| line.strip_prefix("ip="))?;
    let address = address.trim().parse::<IpAddr>().ok()?.to_string();
    *lock(&state.dns.own) = Some((Instant::now(), address.clone()));
    Some(address)
}

#[derive(Deserialize)]
pub struct NewDomain {
    domain: String,
    token: String,
    server_ip: String,
    /// Whether game servers that are already there also get a name.
    #[serde(default)]
    for_existing: bool,
}

/// Adds a domain once its token works, or changes one that's already there.
pub async fn create(
    State(state): State<AppState>,
    log: Log,
    Json(new): Json<NewDomain>,
) -> Result<StatusCode, ApiError> {
    let domain = services::read_domain(&new.domain)?;
    let domain = domain.ok_or(ApiError::Invalid("Enter a domain such as example.com."))?;
    let token = new.token.trim();
    if !(1..=500).contains(&token.len()) || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(ApiError::Invalid("Enter a Cloudflare API token."));
    }
    let server_ip: IpAddr = new.server_ip.trim().parse().map_err(|_| {
        ApiError::Invalid("Enter the IP address of this server, such as 203.0.113.10.")
    })?;

    let zone = find_zone(&state, token, &domain)
        .await
        .map_err(ApiError::Refused)?;
    let test = Domain {
        id: 0,
        domain,
        zone,
        token: Sealed(token.into()),
        server_ip: server_ip.to_string(),
    };
    try_token(&state, &test).await.map_err(|reason| {
        ApiError::Refused(format!(
            "The panel can't change DNS records with this token. {reason}"
        ))
    })?;
    sqlx::query(
        "INSERT INTO domains (domain, zone, token, server_ip) VALUES ($1, $2, $3, $4)
         ON CONFLICT (domain) DO UPDATE SET zone = $2, token = $3, server_ip = $4",
    )
    .bind(&test.domain)
    .bind(test.zone)
    .bind(test.token)
    .bind(test.server_ip)
    .execute(&state.db)
    .await?;
    log.write("Added domain", &test.domain).await;
    if new.for_existing {
        for (id, name) in services::without_address(&state).await? {
            give(&state, id, &name).await?;
        }
    }
    // What failed before may work now.
    lock(&state.dns.failed).clear();
    lock(&state.dns.stuck).clear();
    sync_soon(&state);
    Ok(StatusCode::CREATED)
}

/// Finds a domain at Cloudflare, or the one that it's a part of.
async fn find_zone(state: &AppState, token: &str, domain: &str) -> Result<String, String> {
    let mut name = domain;
    while name.contains('.') {
        let path = format!("/zones?name={name}");
        let found = ask(state, token, Method::GET, &path, None).await?;
        if let Some(id) = found[0]["id"].as_str() {
            return Ok(id.into());
        }
        name = name.split_once('.').map_or("", |(_, rest)| rest);
    }
    Err(format!(
        "This token can't see {domain} at Cloudflare. Check that the domain is in that account \
         and that the token is for it."
    ))
}

async fn try_token(state: &AppState, domain: &Domain) -> Result<(), String> {
    let path = format!("/zones/{}/dns_records", domain.zone);
    let body = json!({
        "type": "TXT", "name": format!("_voltadactyl-test.{}", domain.domain),
        "content": "\"test\"", "ttl": 60, "comment": COMMENT,
    });
    let made = ask(state, &domain.token, Method::POST, &path, Some(body)).await?;
    delete(state, domain, made["id"].as_str().unwrap_or_default()).await
}

/// Forgets a domain, and deletes the records that the panel made on it.
pub async fn remove(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let _turn = state.dns.turn.lock().await;
    let domain = domains(&state)
        .await?
        .into_iter()
        .find(|domain| domain.id == id)
        .ok_or(ApiError::NotFound("This domain no longer exists."))?;
    for made in all_made(&state).await? {
        if made.domain_id != id {
            continue;
        }
        // The token may not work anymore, which can be why it's removed.
        if let Err(reason) = delete(&state, &domain, &made.record).await {
            tracing::warn!(reason, name = made.name, "couldn't delete a DNS record");
            break;
        }
    }
    let mut transaction = state.db.begin().await?;
    sqlx::query("UPDATE services SET address = NULL, domain_id = NULL WHERE domain_id = $1")
        .bind(id)
        .execute(&mut *transaction)
        .await?;
    sqlx::query("DELETE FROM domains WHERE id = $1")
        .bind(id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    log.write("Removed domain", &domain.domain).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct NewAddress {
    /// Empty to only use the IP address.
    address: String,
}

pub async fn set_address(
    State(state): State<AppState>,
    log: Log,
    Path(id): Path<i64>,
    Json(new): Json<NewAddress>,
) -> Result<StatusCode, ApiError> {
    let address = services::read_domain(&new.address)?;
    let mut domain_id = None;
    if let Some(address) = &address {
        // The longest one, in case one is a part of another.
        let domain = domains(&state)
            .await?
            .into_iter()
            .filter(|one| {
                let before = address.strip_suffix(one.domain.as_str());
                before.is_some_and(|before| before.is_empty() || before.ends_with('.'))
            })
            .max_by_key(|one| one.domain.len());
        if domain.as_ref().is_some_and(|one| one.domain == *address) {
            return Err(ApiError::Invalid("Enter a name in front of the domain."));
        }
        domain_id = domain.map(|one| one.id);
    }
    let name = services::set_address(&state, id, address, domain_id).await?;
    log.write("Changed the address of", &name).await;
    sync_soon(&state);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct Record {
    #[serde(rename = "type")]
    kind: &'static str,
    name: String,
    value: String,
    is_right: bool,
    /// What's there instead.
    found: Option<String>,
}

#[derive(Serialize)]
pub struct Address {
    /// Whether the panel makes the records itself.
    is_automatic: bool,
    is_ready: bool,
    records: Vec<Record>,
    /// Why the panel couldn't make them.
    problem: Option<String>,
}

/// The DNS records of a service, and whether they're there.
pub async fn show_address(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Option<Address>>, ApiError> {
    let Some(service) = services::addressed(&state, Some(id)).await?.pop() else {
        return Ok(Json(None));
    };
    let domains = domains(&state).await?;
    let domain = domains
        .iter()
        .find(|domain| Some(domain.id) == service.domain_id);
    let server = match (&service.host, domain.or(domains.first())) {
        (Some(host), _) => Some(host.clone()),
        (None, Some(domain)) => Some(domain.server_ip.clone()),
        (None, None) => own_address(&state).await,
    };
    let Some(server) = server else {
        return Ok(Json(Some(Address {
            is_automatic: false,
            is_ready: false,
            records: Vec::new(),
            problem: Some("The panel doesn't know the IP address of its own server.".into()),
        })));
    };
    let wanted = wanted(&service, &server);
    let records: Vec<Record> = if let Some(domain) = domain {
        let made = all_made(&state).await?;
        let view = |record: Wanted| Record {
            is_right: made.iter().any(|made| made.is(domain.id, id, &record)),
            kind: record.kind,
            name: record.name,
            value: record.content,
            found: None,
        };
        wanted.into_iter().map(view).collect()
    } else {
        let checks = wanted.into_iter().map(|record| check(&state, record));
        futures_util::future::join_all(checks).await
    };
    let problem = lock(&state.dns.failed)
        .get(&id)
        .map(|(_, _, reason)| reason.clone())
        .filter(|_| domain.is_some());
    Ok(Json(Some(Address {
        is_automatic: domain.is_some(),
        is_ready: records.iter().all(|record| record.is_right),
        records,
        problem,
    })))
}

/// Looks up a name in the same way as players would, but without what this server remembers.
async fn look_up(state: &AppState, name: &str, kind: &str, number: u64) -> Vec<String> {
    let url = format!("{}?name={name}&type={kind}", state.sites.dns);
    let request = state.http.get(url).header("accept", "application/dns-json");
    let ask = async { request.send().await?.json::<Value>().await };
    let answer = match timeout(Duration::from_secs(8), ask).await {
        Ok(Ok(answer)) => answer,
        _ => return Vec::new(),
    };
    // There are other kinds in between if the name leads to another name.
    let answers = answer["Answer"].as_array().into_iter().flatten();
    answers
        .filter(|one| one["type"] == number)
        .filter_map(|one| one["data"].as_str())
        .map(|data| data.trim_end_matches('.').to_lowercase())
        .collect()
}

async fn check(state: &AppState, record: Wanted) -> Record {
    let (found, right) = match record.kind {
        "SRV" => {
            let found = look_up(state, &record.name, "SRV", 33).await;
            // The first two numbers only matter if there's more than one record.
            let end = |text: &str| text.splitn(3, ' ').nth(2).map(String::from);
            let right = found.len() == 1 && end(&found[0]) == end(&record.content);
            (found, right)
        }
        "AAAA" => {
            let found = look_up(state, &record.name, "AAAA", 28).await;
            let right: Option<IpAddr> = record.content.parse().ok();
            let is_right = found.iter().any(|one| one.parse().ok() == right);
            (found, is_right)
        }
        "A" => {
            let found = look_up(state, &record.name, "A", 1).await;
            let is_right = found.contains(&record.content);
            (found, is_right)
        }
        // Another record is just as good if it leads to the same server.
        _ => {
            let (found, server) = tokio::join!(
                look_up(state, &record.name, "A", 1),
                look_up(state, &record.content, "A", 1)
            );
            let is_right = found.iter().any(|one| server.contains(one));
            (found, is_right)
        }
    };
    Record {
        found: (!right && !found.is_empty()).then(|| found.join(", ")),
        is_right: right,
        kind: record.kind,
        name: record.name,
        value: record.content,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{COMMENT, is_ours, wanted, write};
    use crate::services::Addressed;

    #[test]
    fn records_lead_to_the_server_and_its_port() {
        let mut service = Addressed {
            id: 1,
            address: "smp.example.com".into(),
            domain_id: None,
            host: None,
            port: 25570,
            finds_port: true,
        };
        let records = wanted(&service, "203.0.113.10");
        assert_eq!(records.len(), 2);
        assert_eq!(
            (records[0].kind, records[0].content.as_str()),
            ("A", "203.0.113.10")
        );
        assert_eq!(records[1].name, "_minecraft._tcp.smp.example.com");
        let body = write(&records[1]);
        assert_eq!(
            body["data"],
            json!({ "priority": 0, "weight": 5, "port": 25570, "target": "smp.example.com" })
        );
        let mut found = body.clone();
        assert!(is_ours(&found, &records[1]));
        found["data"]["port"] = json!(1);
        assert!(!is_ours(&found, &records[1]));
        let theirs = json!({ "type": "A", "content": "203.0.113.10", "comment": null });
        assert!(!is_ours(&theirs, &records[0]));
        assert_eq!(write(&records[0])["comment"], COMMENT);

        service.finds_port = false;
        assert_eq!(wanted(&service, "2001:db8::1")[0].kind, "AAAA");
        let records = wanted(&service, "node.example.net");
        assert_eq!((records.len(), records[0].kind), (1, "CNAME"));
    }
}

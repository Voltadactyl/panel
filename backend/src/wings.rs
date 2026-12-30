//! Talks to Wings, the program from Pterodactyl that runs game servers on a node. Calagopus has
//! its own Wings, which works the same way.
//!
//! The panel tells Wings what to do here, and Wings asks the panel for the rest in
//! [`crate::remote`].

use std::{
    collections::HashMap,
    fmt::Write,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{SinkExt, StreamExt};
use reqwest::{Method, RequestBuilder, Response, StatusCode, header};
use ring::hmac;
use russh::{client, keys::PublicKeyOrCertificate};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::{
    sync::{Semaphore, oneshot},
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::Role},
};

use crate::{
    auth::{random_hex, token_hash},
    error::ApiError,
    secrets::Sealed,
};

/// How long Wings may take to answer something that isn't about many files.
const PATIENCE: Duration = Duration::from_secs(20);
/// How long work on many files may take.
const LONG: Duration = Duration::from_secs(60 * 60);

/// How to reach the Wings of a node.
#[derive(Clone, sqlx::FromRow)]
pub struct Address {
    pub node_id: i64,
    pub url: String,
    pub panel_url: String,
    pub behind_proxy: bool,
    pub sftp_port: i32,
    pub token_id: String,
    pub token: Sealed,
}

pub const COLUMNS: &str = "node_id, url, panel_url, behind_proxy, sftp_port, token_id, token";

/// The Wings of one node.
#[derive(Clone)]
pub struct Wings {
    address: Arc<Address>,
    client: reqwest::Client,
    desk: Arc<Desk>,
    db: PgPool,
}

/// What Wings says about itself and its server.
#[derive(Clone, Default)]
pub struct About {
    /// Such as "Calagopus Wings 1.0.0".
    pub name: String,
    pub cpus: Option<i64>,
    pub memory: Option<i64>,
    pub docker_version: Option<String>,
}

/// A server that Wings knows.
#[derive(Deserialize)]
pub struct Server {
    /// Starting, running, stopping or offline.
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub utilization: Usage,
    configuration: Configuration,
}

#[derive(Deserialize)]
struct Configuration {
    uuid: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub memory_bytes: u64,
    /// In percent of one core.
    pub cpu_absolute: f64,
    pub network: Network,
    pub disk_bytes: u64,
    /// In milliseconds. Zero until its container runs.
    pub uptime: u64,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Network {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

impl Server {
    pub fn uuid(&self) -> &str {
        &self.configuration.uuid
    }

    pub fn is_offline(&self) -> bool {
        self.state == "offline"
    }
}

/// Why Wings didn't do something.
#[derive(Debug)]
pub struct Problem {
    status: Option<StatusCode>,
    text: String,
}

impl Problem {
    pub fn is_missing(&self) -> bool {
        self.status == Some(StatusCode::NOT_FOUND)
    }

    fn odd(error: impl std::fmt::Display) -> Self {
        tracing::warn!(%error, "Wings gave an answer that the panel doesn't know");
        Self {
            status: None,
            text: "Wings gave an answer that the panel doesn't know. It may be too old or too new."
                .into(),
        }
    }
}

impl From<reqwest::Error> for Problem {
    fn from(error: reqwest::Error) -> Self {
        tracing::warn!(%error, "couldn't reach Wings");
        Self {
            status: None,
            text: if error.is_timeout() {
                "Wings took too long to answer.".into()
            } else {
                "The panel can't connect to Wings. Check that it runs, and that its address and port are open for the panel.".into()
            },
        }
    }
}

impl From<Problem> for String {
    fn from(problem: Problem) -> Self {
        problem.text
    }
}

impl From<Problem> for ApiError {
    fn from(problem: Problem) -> Self {
        Self::Docker(problem.text)
    }
}

/// What the panel waits for, and the passwords it gave to itself for SFTP.
pub struct Desk {
    waiting: Mutex<HashMap<String, Waiter>>,
    passes: Mutex<HashMap<Vec<u8>, Pass>>,
    /// Calagopus Wings refuses more than three logins from one address at a time.
    logins: Semaphore,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            waiting: Mutex::default(),
            passes: Mutex::default(),
            logins: Semaphore::new(2),
        }
    }
}

struct Waiter {
    node: i64,
    answer: oneshot::Sender<Answer>,
}

/// The size of a backup, or nothing for other things.
type Answer = Result<Option<i64>, String>;

struct Pass {
    server: String,
    expires: Instant,
}

impl Desk {
    fn waiting(&self) -> MutexGuard<'_, HashMap<String, Waiter>> {
        self.waiting
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn passes(&self) -> MutexGuard<'_, HashMap<Vec<u8>, Pass>> {
        self.passes
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Passes on what Wings said about something, if the panel waits for that.
    pub fn answer(&self, node: i64, about: &str, answer: Answer) {
        let mut waiting = self.waiting();
        if waiting.get(about).is_some_and(|waiter| waiter.node == node)
            && let Some(waiter) = waiting.remove(about)
        {
            let _ = waiter.answer.send(answer);
        }
    }

    /// Stops waiting for a node whose Wings restarted, because that forgets what it was doing.
    pub fn give_up(&self, node: i64) {
        let waiting = &mut *self.waiting();
        for (_, waiter) in waiting.extract_if(|_, waiter| waiter.node == node) {
            let _ = waiter
                .answer
                .send(Err("Wings restarted before it was done.".into()));
        }
    }

    fn issue(&self, server: &str) -> Result<String, ApiError> {
        let password = random_hex(24)?;
        let now = Instant::now();
        let mut passes = self.passes();
        passes.retain(|_, pass| pass.expires > now);
        let pass = Pass {
            server: server.into(),
            expires: now + Duration::from_secs(60),
        };
        passes.insert(token_hash(&password), pass);
        Ok(password)
    }

    /// The server that a password of the panel itself is for. Each one only works once.
    pub fn redeem(&self, password: &str) -> Option<String> {
        let pass = self.passes().remove(&token_hash(password))?;
        (pass.expires > Instant::now()).then_some(pass.server)
    }
}

/// Something that Wings tells the panel once it's done.
pub struct Wait {
    desk: Arc<Desk>,
    about: String,
    answer: oneshot::Receiver<Answer>,
}

impl Wait {
    pub async fn done(mut self, most: Duration) -> Answer {
        match timeout(most, &mut self.answer).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err("The panel stopped waiting for Wings.".into()),
            Err(_) => Err("Wings took too long.".into()),
        }
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        self.desk.waiting().remove(&self.about);
    }
}

/// Wings wants to know accounts by an id in this form.
fn uuid_of(kind: u16, id: i64) -> String {
    format!("00000000-0000-4000-{kind:04x}-{id:012x}")
}

pub fn user_uuid(user: i64) -> String {
    uuid_of(0x8000, user)
}

/// The panel itself, when it follows a console or downloads a backup. It has another id than for
/// files, because Wings keeps the permissions of an account for all of its connections.
fn panel_uuid() -> String {
    uuid_of(0x9000, 1)
}

pub fn node_uuid(node: i64) -> String {
    uuid_of(0xa000, node)
}

/// A random id, in the only form that Wings takes.
pub fn new_uuid() -> Result<String, ApiError> {
    let hex = random_hex(16)?;
    Ok(format!(
        "{}-{}-4{}-8{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..]
    ))
}

/// What people put after their username for SFTP.
pub fn short(server: &str) -> &str {
    server.get(..8).unwrap_or(server)
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs()
}

fn sign(key: &str, claims: &Value) -> String {
    let encode = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let head = encode(&json!({ "alg": "HS256", "typ": "JWT" }));
    let text = format!("{head}.{}", encode(claims));
    let key = hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes());
    let signature = URL_SAFE_NO_PAD.encode(hmac::sign(&key, text.as_bytes()));
    format!("{text}.{signature}")
}

impl Address {
    /// The contents of `config.yml` on the node, which both kinds of Wings can read. The usual
    /// network of Wings is one that Docker itself often gave to something else already, and then
    /// Wings doesn't start.
    pub fn config(&self) -> String {
        let is_https = self.url.starts_with("https://");
        let host = host(&self.url).unwrap_or_default();
        let port = if self.behind_proxy {
            8080
        } else {
            port(&self.url).unwrap_or(8080)
        };
        let mut config = String::new();
        let _ = write!(
            config,
            "debug: false\n\
             uuid: {uuid}\n\
             token_id: {id}\n\
             token: {token}\n\
             api:\n  \
               host: 0.0.0.0\n  \
               port: {port}\n  \
               ssl:\n    \
                 enabled: {tls}\n    \
                 cert: /etc/letsencrypt/live/{host}/fullchain.pem\n    \
                 key: /etc/letsencrypt/live/{host}/privkey.pem\n\
             system:\n  \
               sftp:\n    \
                 bind_port: {sftp}\n\
             docker:\n  \
               network:\n    \
                 interface: 10.213.0.1\n    \
                 interfaces:\n      \
                   v4:\n        \
                     subnet: 10.213.0.0/16\n        \
                     gateway: 10.213.0.1\n\
             remote: {remote}\n",
            uuid = node_uuid(self.node_id),
            id = self.token_id,
            token = *self.token,
            tls = is_https && !self.behind_proxy,
            sftp = self.sftp_port,
            remote = self.panel_url,
        );
        config
    }
}

/// The hostname in an address.
pub fn host(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url).ok()?;
    Some(url.host_str()?.trim_matches(['[', ']']).into())
}

fn port(url: &str) -> Option<u16> {
    reqwest::Url::parse(url).ok()?.port_or_known_default()
}

impl Wings {
    pub fn new(address: Address, client: reqwest::Client, desk: Arc<Desk>, db: PgPool) -> Self {
        Self {
            address: Arc::new(address),
            client,
            desk,
            db,
        }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}/api/{path}", self.address.url))
            .bearer_auth(&*self.address.token)
            .header(header::ACCEPT, "application/json")
            .timeout(PATIENCE)
    }

    async fn send(request: RequestBuilder) -> Result<Response, Problem> {
        let response = request.send().await?;
        let status = response.status();
        if status.is_success() || status == StatusCode::SWITCHING_PROTOCOLS {
            return Ok(response);
        }
        let answer = response.text().await.unwrap_or_default();
        let answer: Value = serde_json::from_str(&answer).unwrap_or_default();
        let text = match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                "Wings doesn't accept the panel's token. Put the config.yml from the node's page on the node again, and restart Wings.".into()
            }
            _ => match answer["error"].as_str() {
                Some(error) => format!("Wings said: {error}"),
                None => format!("Wings answered with an error ({status})."),
            },
        };
        Err(Problem {
            status: Some(status),
            text,
        })
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Response, Problem> {
        Self::send(self.request(Method::POST, path).json(body)).await
    }

    /// Like [`Self::post`], for work on many files.
    async fn post_long(&self, path: &str, body: &Value) -> Result<Response, Problem> {
        let request = self.request(Method::POST, path).json(body);
        Self::send(request.timeout(LONG)).await
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, Problem> {
        let response = Self::send(self.request(Method::GET, path)).await?;
        let text = response.text().await?;
        serde_json::from_str(&text).map_err(Problem::odd)
    }

    pub async fn about(&self) -> Result<About, Problem> {
        let answer: Value = self.get("system?v=2").await?;
        let version = answer["version"].as_str().unwrap_or("?");
        if let Some(system) = answer.get("system") {
            return Ok(About {
                name: format!("Wings {version}"),
                cpus: system["cpu_threads"].as_i64(),
                memory: system["memory_bytes"].as_i64(),
                docker_version: answer["docker"]["version"].as_str().map(Into::into),
            });
        }
        let overview: Value = self.get("system/overview").await.unwrap_or_default();
        // It can have the commit it was built from behind it.
        let version = version.split([':', '+']).next().unwrap_or(version);
        Ok(About {
            name: format!("Calagopus Wings {version}"),
            cpus: answer["cpu_count"].as_i64(),
            memory: overview["memory"]["total_bytes"].as_i64(),
            docker_version: None,
        })
    }

    pub async fn servers(&self) -> Result<Vec<Server>, Problem> {
        self.get("servers").await
    }

    /// One server, or nothing if Wings doesn't have it.
    pub async fn server(&self, uuid: &str) -> Result<Option<Server>, Problem> {
        match self.get(&format!("servers/{uuid}")).await {
            Ok(server) => Ok(Some(server)),
            Err(problem) if problem.is_missing() => Ok(None),
            Err(problem) => Err(problem),
        }
    }

    pub async fn is_running(&self, uuid: &str) -> Result<bool, Problem> {
        let server = self.server(uuid).await?;
        Ok(server.is_some_and(|server| !server.is_offline()))
    }

    /// Lets Wings read the settings of a server again. Fine if it doesn't have the server.
    pub async fn sync(&self, uuid: &str) -> Result<(), Problem> {
        let path = format!("servers/{uuid}/sync");
        ignore_missing(self.post(&path, &json!({})).await)
    }

    async fn power(&self, uuid: &str, action: &str) -> Result<(), Problem> {
        let action = json!({ "action": action });
        let sent = self.post(&format!("servers/{uuid}/power"), &action).await;
        sent.map(drop)
    }

    fn wait(&self, about: String) -> Wait {
        let (answer, receiver) = oneshot::channel();
        let waiter = Waiter {
            node: self.address.node_id,
            answer,
        };
        self.desk.waiting().insert(about.clone(), waiter);
        Wait {
            desk: self.desk.clone(),
            about,
            answer: receiver,
        }
    }

    /// Runs the script of an egg, and hands over what it prints.
    pub async fn install(
        &self,
        uuid: &str,
        most: Duration,
        mut show: impl FnMut(&str),
    ) -> Result<(), String> {
        let wait = self.wait(format!("install {uuid}"));
        let is_new = self.server(uuid).await?.is_none();
        // Before it begins, so that nothing is missed.
        let mut socket = match is_new {
            true => None,
            false => self.console(uuid).await.ok(),
        };
        if is_new {
            let new = json!({ "uuid": uuid, "start_on_completion": false });
            self.post("servers", &new).await?;
            socket = self.console(uuid).await.ok();
        } else {
            let path = format!("servers/{uuid}/reinstall");
            self.post(&path, &json!({})).await?;
        }
        let follow = async {
            while let Some(event) = next_event(&mut socket).await {
                if event.name == "install output" {
                    event.args.iter().for_each(|line| show(line));
                }
            }
            std::future::pending().await
        };
        let answer = tokio::select! {
            answer = wait.done(most) => answer,
            () = follow => unreachable!("it never ends by itself"),
        };
        answer.map(drop)
    }

    /// Starts a server, and returns once its container runs.
    pub async fn start(&self, uuid: &str) -> Result<(), String> {
        const SILENT: &str = "It didn't start. Its console may say why. Also check that nothing else on that server uses its ports.";
        let began = Instant::now();
        let mut asked = None;
        let mut has_begun = false;
        let mut quiet = 0;
        loop {
            // Wings says nothing if it can't start one, for example because it's still busy with
            // a backup, so this asks again.
            if !has_begun && asked.is_none_or(|at: Instant| at.elapsed() > Duration::from_secs(6)) {
                self.power(uuid, "start").await?;
                asked = Some(Instant::now());
            }
            sleep(Duration::from_millis(500)).await;
            let server = self.server(uuid).await?;
            let server = server.ok_or("Wings doesn't have this server anymore.")?;
            if server.is_offline() {
                quiet += 1;
                // It could be between two states.
                if has_begun && quiet > 3 {
                    return Err(SILENT.into());
                }
                if !has_begun && began.elapsed() > Duration::from_secs(25) {
                    return Err(SILENT.into());
                }
                continue;
            }
            quiet = 0;
            has_begun = true;
            // While its image is downloaded, it's already starting.
            if server.state == "running" || server.utilization.uptime > 1500 {
                return Ok(());
            }
            if began.elapsed() > LONG {
                return Err("Starting it took more than an hour.".into());
            }
        }
    }

    /// Stops a server, and returns once it did. Fine if it didn't run.
    pub async fn stop(&self, uuid: &str) -> Result<(), Problem> {
        for (action, seconds) in [("stop", 60), ("kill", 20)] {
            if !self.is_running(uuid).await? {
                return Ok(());
            }
            self.power(uuid, action).await?;
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(seconds) {
                sleep(Duration::from_millis(300)).await;
                if !self.is_running(uuid).await? {
                    return Ok(());
                }
            }
        }
        Err(Problem {
            status: None,
            text: "Wings couldn't stop it.".into(),
        })
    }

    /// Deletes a server with its files. Fine if it's gone already.
    pub async fn delete(&self, uuid: &str) -> Result<(), Problem> {
        let request = self.request(Method::DELETE, &format!("servers/{uuid}"));
        ignore_missing(Self::send(request).await)
    }

    pub async fn command(&self, uuid: &str, command: &str) -> Result<(), Problem> {
        let commands = json!({ "commands": [command] });
        let path = format!("servers/{uuid}/commands");
        self.post(&path, &commands).await.map(drop)
    }

    pub async fn logs(&self, uuid: &str) -> Result<String, Problem> {
        #[derive(Deserialize)]
        struct Lines {
            data: Vec<String>,
        }
        // The two kinds of Wings have other names for the number of lines, and other answers.
        let path = format!("servers/{uuid}/logs?size=100&lines=100");
        let response = Self::send(self.request(Method::GET, &path)).await?;
        let text = response.text().await?;
        let lines: Result<Lines, _> = serde_json::from_str(&text);
        Ok(match lines {
            Ok(lines) => lines.data.join("\n"),
            Err(_) => text,
        })
    }

    /// Writes a small text file.
    pub async fn write(&self, uuid: &str, file: &str, text: &str) -> Result<(), Problem> {
        let request = self
            .request(Method::POST, &format!("servers/{uuid}/files/write"))
            .query(&[("file", file)])
            .body(text.to_owned());
        Self::send(request).await.map(drop)
    }

    /// Deletes everything that a server has.
    pub async fn empty(&self, uuid: &str) -> Result<(), Problem> {
        #[derive(Deserialize)]
        struct Entry {
            name: String,
        }
        let path = format!("servers/{uuid}/files/list-directory?directory=/");
        let found: Vec<Entry> = match self.get(&path).await {
            Err(problem) if problem.is_missing() => return Ok(()),
            found => found?,
        };
        if found.is_empty() {
            return Ok(());
        }
        let names: Vec<_> = found.into_iter().map(|entry| entry.name).collect();
        let files = json!({ "root": "/", "files": names });
        let path = format!("servers/{uuid}/files/delete");
        self.post_long(&path, &files).await.map(drop)
    }

    /// Packs files into a new archive next to them, and returns what it's called.
    pub async fn compress(
        &self,
        uuid: &str,
        folder: &str,
        names: &[String],
    ) -> Result<String, Problem> {
        let files = json!({ "root": folder, "files": names });
        let path = format!("servers/{uuid}/files/compress");
        let response = self.post_long(&path, &files).await?;
        let made: Value = serde_json::from_str(&response.text().await?).map_err(Problem::odd)?;
        let name = made["name"].as_str().map(Into::into);
        name.ok_or_else(|| Problem::odd("an archive without a name"))
    }

    /// Unpacks an archive into a folder. The path is seen from that folder.
    pub async fn decompress(&self, uuid: &str, folder: &str, file: &str) -> Result<(), Problem> {
        let archive = json!({ "root": folder, "file": file });
        let path = format!("servers/{uuid}/files/decompress");
        self.post_long(&path, &archive).await.map(drop)
    }

    /// Makes a backup, and returns its size.
    pub async fn back_up(&self, uuid: &str, backup: &str) -> Answer {
        let wait = self.wait(format!("backup {backup}"));
        let new = json!({ "adapter": "wings", "uuid": backup, "ignore": "" });
        self.post(&format!("servers/{uuid}/backup"), &new).await?;
        wait.done(LONG * 6).await
    }

    /// Replaces the files of a server with those in a backup, and starts it if it ran.
    pub async fn restore(&self, uuid: &str, backup: &str) -> Result<(), String> {
        let was_running = self.is_running(uuid).await?;
        self.stop(uuid).await?;
        let wait = self.wait(format!("restore {backup}"));
        let how = json!({ "adapter": "wings", "truncate_directory": true });
        let path = format!("servers/{uuid}/backup/{backup}/restore");
        self.post(&path, &how).await?;
        wait.done(LONG * 6).await?;
        if was_running {
            self.start(uuid).await?;
        }
        Ok(())
    }

    /// Deletes a backup. Fine if it's gone already.
    pub async fn delete_backup(&self, uuid: &str, backup: &str) -> Result<(), Problem> {
        let path = format!("servers/{uuid}/backup/{backup}");
        ignore_missing(Self::send(self.request(Method::DELETE, &path)).await)
    }

    /// The contents of a backup. Wings only gives these away with a token of their own.
    pub async fn read_backup(&self, uuid: &str, backup: &str) -> Result<Response, ApiError> {
        let mut claims = self.claims("backup-download", uuid, &panel_uuid())?;
        claims["backup_uuid"] = backup.into();
        let token = sign(&self.address.token, &claims);
        let request = self
            .client
            .get(format!("{}/download/backup", self.address.url))
            .query(&[("token", token)])
            .timeout(LONG * 6);
        Ok(Self::send(request).await?)
    }

    fn claims(&self, scope: &str, server: &str, user: &str) -> Result<Value, ApiError> {
        let now = now();
        Ok(json!({
            "iss": self.address.panel_url,
            "aud": [self.address.url],
            "jti": random_hex(16)?,
            "iat": now,
            "nbf": now.saturating_sub(300),
            "exp": now + 24 * 60 * 60,
            "scope": scope,
            "server_uuid": server,
            "user_uuid": user,
            "unique_id": random_hex(16)?,
        }))
    }

    /// Closes the connections that someone has to a server.
    pub async fn shut_out(&self, server: &str, user: i64) -> Result<(), Problem> {
        let who = json!({ "user": user_uuid(user), "servers": [server] });
        self.post("deauthorize-user", &who).await.map(drop)
    }

    /// Follows what a server does.
    pub async fn console(&self, uuid: &str) -> Result<Socket, String> {
        let mut key = [0; 16];
        getrandom::fill(&mut key).map_err(|error| error.to_string())?;
        let key = base64::engine::general_purpose::STANDARD.encode(key);
        let request = self
            .client
            .get(format!("{}/api/servers/{uuid}/ws", self.address.url))
            // Wings only takes these from websites it knows.
            .header(header::ORIGIN, &self.address.panel_url)
            .header(header::CONNECTION, "Upgrade")
            .header(header::UPGRADE, "websocket")
            .header(header::SEC_WEBSOCKET_VERSION, "13")
            .header(header::SEC_WEBSOCKET_KEY, key);
        let response = timeout(PATIENCE, Self::send(request))
            .await
            .map_err(|_| "Wings took too long to answer.")??;
        if response.status() != StatusCode::SWITCHING_PROTOCOLS {
            return Err(
                "Something between the panel and Wings doesn't let WebSockets through.".into(),
            );
        }
        let stream = response
            .upgrade()
            .await
            .map_err(|error| error.to_string())?;
        let stream = WebSocketStream::from_raw_socket(stream, Role::Client, None).await;
        let mut socket = Socket(stream);

        let user = panel_uuid();
        let mut claims = self
            .claims("websocket", uuid, &user)
            .map_err(|error| error.to_string())?;
        claims["permissions"] = json!([
            "websocket.connect",
            "control.read-console",
            "control.console",
            "admin.websocket.install"
        ]);
        socket
            .say("auth", &[&sign(&self.address.token, &claims)])
            .await?;
        loop {
            let event = timeout(PATIENCE, socket.next()).await.ok().flatten();
            match event.as_ref().map(|event| event.name.as_str()) {
                Some("auth success") => return Ok(socket),
                Some("jwt error" | "token expired") | None => {
                    return Err("Wings doesn't accept the panel. Check that the clocks of both servers are right.".into());
                }
                Some(_) => {}
            }
        }
    }

    /// Opens a connection to the files of a server, as the panel itself.
    pub async fn files(&self, uuid: &str) -> Result<Connection, ApiError> {
        let problem = |error: russh::Error| {
            tracing::warn!(%error, node = self.address.node_id, "couldn't open SFTP on Wings");
            ApiError::Docker(format!(
                "The panel can't reach the files, which needs Wings' SFTP port ({}).",
                self.address.sftp_port
            ))
        };
        let node = self.address.node_id;
        let known: Option<String> =
            sqlx::query_scalar("SELECT sftp_key FROM wings WHERE node_id = $1")
                .bind(node)
                .fetch_one(&self.db)
                .await?;
        let seen = Arc::new(Mutex::new(None));
        let visitor = Visitor {
            known: known.clone(),
            seen: seen.clone(),
        };
        let host = host(&self.address.url).unwrap_or_default();
        let port = u16::try_from(self.address.sftp_port).unwrap_or(2022);
        let connect = client::connect(Arc::default(), (host, port), visitor);
        let connected = timeout(PATIENCE, connect)
            .await
            .map_err(|_| ApiError::Unavailable("The node took too long to answer."))?;
        let mut session = match connected {
            Err(russh::Error::UnknownKey) => {
                return Err(ApiError::Conflict(
                    "The SFTP server of this node has another identity than before, so the panel doesn't trust it. Restart Wings on the node if you changed it.",
                ));
            }
            other => other.map_err(problem)?,
        };
        let password = self.desk.issue(uuid)?;
        let user = format!("panel.{}", short(uuid));
        let turn = self.desk.logins.acquire().await;
        let login = session.authenticate_password(user, password);
        let login = timeout(PATIENCE, login).await;
        drop(turn);
        let login = login
            .map_err(|_| ApiError::Unavailable("The node took too long to answer."))?
            .map_err(problem)?;
        if !login.success() {
            return Err(ApiError::Conflict(
                "Wings doesn't let the panel in to the files. It may still be busy with this server, or can't reach the panel.",
            ));
        }
        let seen = seen.lock().map_err(ApiError::internal)?.take();
        if known.is_none() {
            // Only trusted now, because this server knew who to ask for the password.
            sqlx::query("UPDATE wings SET sftp_key = $2 WHERE node_id = $1 AND sftp_key IS NULL")
                .bind(node)
                .bind(seen)
                .execute(&self.db)
                .await?;
        }
        let channel = session.channel_open_session().await.map_err(problem)?;
        let started = channel.request_subsystem(true, "sftp").await;
        started.map_err(problem)?;
        Ok(Connection {
            stream: channel.into_stream(),
            session,
        })
    }
}

/// A connection to the files of a server. It ends when the session is dropped.
pub struct Connection {
    pub stream: russh::ChannelStream<client::Msg>,
    pub session: client::Handle<Visitor>,
}

/// Checks that an SFTP server is the same one as before.
pub struct Visitor {
    known: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Visitor {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            return Ok(false);
        };
        let key = key.to_openssh().map_err(|_| russh::Error::UnknownKey)?;
        // What comes behind the key is only a comment.
        let key = key.split(' ').take(2).collect::<Vec<_>>().join(" ");
        let is_same = self.known.as_ref().is_none_or(|known| *known == key);
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(key);
        }
        Ok(is_same)
    }
}

/// Something that Wings says about a server while it happens.
pub struct Event {
    pub name: String,
    pub args: Vec<String>,
}

#[derive(Deserialize)]
struct RawEvent {
    event: String,
    #[serde(default)]
    args: Option<Vec<Value>>,
}

/// An open connection to a server's console.
pub struct Socket(WebSocketStream<reqwest::Upgraded>);

impl Socket {
    pub async fn say(&mut self, event: &str, args: &[&str]) -> Result<(), String> {
        let text = json!({ "event": event, "args": args }).to_string();
        let sent = self.0.send(Message::Text(text.into())).await;
        sent.map_err(|error| error.to_string())
    }

    /// The next event, or nothing once Wings closed the connection.
    pub async fn next(&mut self) -> Option<Event> {
        loop {
            let text = match self.0.next().await? {
                Ok(Message::Text(text)) => text,
                Ok(Message::Close(_)) | Err(_) => return None,
                Ok(_) => continue,
            };
            let Ok(event) = serde_json::from_str::<RawEvent>(&text) else {
                continue;
            };
            let args = event.args.unwrap_or_default().into_iter();
            return Some(Event {
                name: event.event,
                args: args
                    .map(|arg| match arg {
                        Value::String(text) => text,
                        other => other.to_string(),
                    })
                    .collect(),
            });
        }
    }
}

pub async fn next_event(socket: &mut Option<Socket>) -> Option<Event> {
    socket.as_mut()?.next().await
}

fn ignore_missing(result: Result<Response, Problem>) -> Result<(), Problem> {
    match result {
        Err(problem) if !problem.is_missing() => Err(problem),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Address, Desk, new_uuid, short, sign, user_uuid};
    use crate::secrets::Sealed;

    #[test]
    fn tokens_are_signed_like_everyone_does() {
        // From https://jwt.io, with the same key and claims.
        let claims = json!({ "sub": "1234567890", "name": "John Doe", "iat": 1_516_239_022 });
        assert_eq!(
            sign("your-256-bit-secret", &claims),
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyfQ.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c"
        );
    }

    #[test]
    fn ids_have_the_right_form() {
        let id = new_uuid().unwrap();
        let lengths: Vec<_> = id.split('-').map(str::len).collect();
        assert_eq!(lengths, [8, 4, 4, 4, 12]);
        assert_eq!(short(&id).len(), 8);
        assert_eq!(user_uuid(26), "00000000-0000-4000-8000-00000000001a");
    }

    #[test]
    fn a_password_only_works_once() {
        let desk = Desk::default();
        let password = desk.issue("a").unwrap();
        assert_eq!(desk.redeem("other"), None);
        assert_eq!(desk.redeem(&password).as_deref(), Some("a"));
        assert_eq!(desk.redeem(&password), None);
    }

    #[test]
    fn the_config_fits_the_address() {
        let config = |url: &str, behind_proxy| {
            let address = Address {
                node_id: 3,
                url: url.into(),
                panel_url: "https://panel.example.com".into(),
                behind_proxy,
                sftp_port: 2022,
                token_id: "id".into(),
                token: Sealed("secret".into()),
            };
            serde_yaml_ng::from_str::<serde_json::Value>(&address.config()).unwrap()
        };
        let direct = config("https://node.example.com:8443", false);
        assert_eq!(direct["api"]["port"], 8443);
        assert_eq!(direct["api"]["ssl"]["enabled"], true);
        assert_eq!(
            direct["api"]["ssl"]["key"],
            "/etc/letsencrypt/live/node.example.com/privkey.pem"
        );
        let network = &direct["docker"]["network"]["interfaces"]["v4"];
        assert_eq!(network["gateway"], "10.213.0.1");
        assert_eq!(direct["system"]["sftp"]["bind_port"], 2022);
        assert_eq!(direct["remote"], "https://panel.example.com");
        let proxied = config("https://node.example.com", true);
        assert_eq!(proxied["api"]["port"], 8080);
        assert_eq!(proxied["api"]["ssl"]["enabled"], false);
    }
}

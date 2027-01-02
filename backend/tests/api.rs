use std::{mem::take, process::Command, sync::Arc, time::Duration};

use axum::{
    Form, Json, Router,
    body::Body,
    extract::{Path, Query},
    http::{HeaderMap, Method, Request, StatusCode, header},
    routing::{get, post},
};
use futures_util::{SinkExt, StreamExt};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha512};
use sqlx::PgPool;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::mpsc::{UnboundedReceiver, unbounded_channel},
    time::{sleep, timeout},
};
use tokio_tungstenite::connect_async;
use tower::ServiceExt;
use voltadactyl::{
    AppState, Before, Sites, measure_usage, recover_backups, router, serve_sftp_on, watch_disks,
    watch_dns, watch_nodes, watch_schedules, watch_usage,
};

const PASSWORD: &str = "correct horse battery";

/// The API with an optional session token.
struct Client {
    api: Router,
    token: Option<String>,
}

impl Client {
    async fn new(db: PgPool) -> Self {
        Self::with(&AppState::new(db).await.unwrap())
    }

    fn with(state: &AppState) -> Self {
        Self {
            api: router(state.clone()),
            token: None,
        }
    }

    /// A client logged in as the first account, "admin".
    async fn admin(db: PgPool) -> Self {
        Self::new(db).await.set_up().await
    }

    async fn set_up(self) -> Self {
        let mut client = self;
        let (status, body) = client.post("/api/setup", account("admin")).await;
        assert_eq!(status, StatusCode::CREATED);
        client.token = Some(body["token"].as_str().unwrap().into());
        client
    }

    async fn login(&self, username: &str) -> Self {
        let (status, body) = self.post("/api/login", account(username)).await;
        assert_eq!(status, StatusCode::OK);
        Self {
            api: self.api.clone(),
            token: Some(body["token"].as_str().unwrap().into()),
        }
    }

    async fn send(&self, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(token) = &self.token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let request = request
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        let response = self.api.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn get(&self, uri: &str) -> (StatusCode, Value) {
        self.send(Method::GET, uri, None).await
    }

    async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        self.send(Method::POST, uri, Some(body)).await
    }

    async fn put(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        self.send(Method::PUT, uri, Some(body)).await
    }

    async fn sign_up(&self, username: &str) -> Self {
        let (status, body) = self.post("/api/signup", account(username)).await;
        assert_eq!(status, StatusCode::CREATED);
        Self {
            api: self.api.clone(),
            token: Some(body["token"].as_str().unwrap().into()),
        }
    }

    async fn delete(&self, uri: &str) -> StatusCode {
        self.send(Method::DELETE, uri, None).await.0
    }
}

fn account(username: &str) -> Value {
    json!({
        "first_name": "Test",
        "last_name": "Person",
        "email": format!("{username}@example.com"),
        "username": username,
        "password": PASSWORD,
    })
}

/// A mail server that accepts everything and hands over each message.
async fn mail_server() -> (u16, UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sender, receiver) = unbounded_channel();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let mut stream = BufReader::new(stream);
            stream.write_all(b"220 test\r\n").await.unwrap();
            let (mut line, mut message, mut in_data) = (String::new(), String::new(), false);
            while stream.read_line(&mut line).await.unwrap_or(0) > 0 {
                let reply = match line.trim_end() {
                    "." if in_data => {
                        in_data = false;
                        sender.send(take(&mut message)).unwrap();
                        "250 ok"
                    }
                    _ if in_data => {
                        message.push_str(&line);
                        ""
                    }
                    "DATA" => {
                        in_data = true;
                        "354 go"
                    }
                    "QUIT" => "221 bye",
                    _ => "250 ok",
                };
                if !reply.is_empty() {
                    let reply = format!("{reply}\r\n");
                    stream.write_all(reply.as_bytes()).await.unwrap();
                }
                line.clear();
            }
        }
    });
    (port, receiver)
}

fn smtp(port: u16) -> Value {
    json!({
        "host": "127.0.0.1",
        "port": port,
        "security": "none",
        "username": "",
        "password": "",
        "from": "panel@example.com",
    })
}

/// Sets up email and opens sign-up.
async fn open_signup(admin: &Client) -> UnboundedReceiver<String> {
    let (port, mail) = mail_server().await;
    let (status, _) = admin.put("/api/settings/smtp", smtp(port)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = admin
        .put("/api/settings/signup", json!({ "enabled": true }))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    mail
}

fn code_in(message: &str) -> Value {
    let (_, rest) = message.split_once("code is ").unwrap();
    json!({ "code": rest[..8] })
}

#[sqlx::test]
async fn health_is_public(db: PgPool) {
    let (status, body) = Client::new(db).await.get("/api/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "status": "ok" }));
}

#[sqlx::test]
async fn everything_else_needs_a_login(db: PgPool) {
    let mut client = Client::new(db).await;
    for token in [None, Some("wrong".into()), Some("volta_wrong".into())] {
        client.token = token;
        for (method, uri) in [
            (Method::GET, "/api/server"),
            (Method::GET, "/api/services"),
            (Method::GET, "/api/activity"),
            (Method::GET, "/api/keys"),
            (Method::POST, "/api/keys"),
            (Method::POST, "/api/services"),
            (Method::DELETE, "/api/services/1"),
            (Method::GET, "/api/users"),
            (Method::POST, "/api/users"),
            (Method::PATCH, "/api/users/1"),
            (Method::DELETE, "/api/users/1"),
            (Method::GET, "/api/settings"),
            (Method::PUT, "/api/settings/signup"),
            (Method::PUT, "/api/settings/smtp"),
            (Method::POST, "/api/settings/smtp/test"),
            (Method::PUT, "/api/account/profile"),
            (Method::PUT, "/api/account/password"),
            (Method::PUT, "/api/account/email"),
            (Method::GET, "/api/account/confirmation"),
            (Method::POST, "/api/account/confirmation"),
            (Method::POST, "/api/account/confirmation/send"),
        ] {
            let (status, _) = client.send(method.clone(), uri, None).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
        }
    }
}

#[sqlx::test]
async fn setup_only_works_once(db: PgPool) {
    let client = Client::new(db).await;
    let (_, body) = client.get("/api/session").await;
    assert_eq!(body["setup_required"], true);
    assert_eq!(body["user"], Value::Null);

    // Even when several requests arrive together, only one creates an account.
    let (a, b, c) = tokio::join!(
        client.post("/api/setup", account("first")),
        client.post("/api/setup", account("second")),
        client.post("/api/setup", account("third")),
    );
    let created = [a, b, c]
        .iter()
        .filter(|(status, _)| *status == StatusCode::CREATED)
        .count();
    assert_eq!(created, 1);

    let (_, body) = client.get("/api/session").await;
    assert_eq!(body["setup_required"], false);
    let (status, _) = client.post("/api/setup", account("late")).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[sqlx::test]
async fn login_checks_the_password(db: PgPool) {
    let admin = Client::admin(db).await;
    let (_, body) = admin.get("/api/session").await;
    assert_eq!(body["user"]["username"], "admin");
    assert_eq!(body["user"]["is_admin"], true);

    for wrong in [
        json!({ "username": "admin", "password": "not the password" }),
        json!({ "username": "nobody", "password": PASSWORD }),
        json!({ "username": "nobody", "password": "decoy" }),
    ] {
        let (status, body) = admin.post("/api/login", wrong).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["error"], "Wrong username, email or password.");
    }
    // An email address works too, in any case.
    let by_email = json!({ "username": "Admin@Example.com", "password": PASSWORD });
    assert_eq!(admin.post("/api/login", by_email).await.0, StatusCode::OK);
    let (status, _) = admin.login("admin").await.get("/api/services").await;
    assert_eq!(status, StatusCode::OK);
}

#[sqlx::test]
async fn sessions_end_on_logout_and_expiry(db: PgPool) {
    let first = Client::admin(db.clone()).await;
    let second = first.login("admin").await;

    first.post("/api/logout", json!({})).await;
    assert_eq!(first.get("/api/services").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(second.get("/api/services").await.0, StatusCode::OK);

    sqlx::query("UPDATE sessions SET expires_at = now()")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        second.get("/api/services").await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn secrets_are_only_stored_as_hashes(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(hash.starts_with("$argon2id$"));
    let token_hash: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM sessions")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_ne!(token_hash, admin.token.unwrap().into_bytes());
}

#[sqlx::test]
async fn accounts_can_be_added_and_removed(db: PgPool) {
    let admin = Client::admin(db).await;
    let (status, user) = admin.post("/api/users", account("sam")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(user.get("password_hash").is_none());
    let (status, _) = admin.post("/api/users", account("sam")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let sam = admin.login("sam").await;

    let (_, users) = admin.get("/api/users").await;
    assert_eq!(users.as_array().unwrap().len(), 2);
    let admin_id = &users[0]["id"];
    assert_eq!(
        admin.delete(&format!("/api/users/{admin_id}")).await,
        StatusCode::CONFLICT
    );

    // Removing an account also ends its sessions.
    let uri = format!("/api/users/{}", user["id"]);
    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);
    assert_eq!(admin.delete(&uri).await, StatusCode::NOT_FOUND);
    assert_eq!(sam.get("/api/services").await.0, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn invalid_accounts_are_rejected(db: PgPool) {
    let admin = Client::admin(db).await;
    let long_password = "x".repeat(513);
    for (field, value) in [
        ("username", "ab"),
        ("username", "Sam Smith"),
        ("username", "sam@example.com"),
        ("password", "too short"),
        ("password", &long_password),
        ("first_name", " "),
        ("last_name", ""),
        ("email", ""),
        ("email", "sam"),
        ("email", "sam@example.com\r\nBcc: eve@example.com"),
    ] {
        let mut body = account("sam");
        body[field] = json!(value);
        let (status, _) = admin.post("/api/users", body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field} {value}");
    }
}

#[sqlx::test]
async fn server_reports_memory(db: PgPool) {
    let (status, body) = Client::admin(db).await.get("/api/server").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["memory"]["total"].as_u64().unwrap() > 0);
}

#[sqlx::test]
async fn invalid_services_are_rejected(db: PgPool) {
    let admin = Client::admin(db).await;
    let custom = |name: &str, image: &str, port: u32, variables: &str| {
        json!({ "name": name, "template": "custom", "image": image, "port": port,
                "variables": variables })
    };
    for new in [
        custom("", "nginx", 80, ""),
        custom("My App", "nginx", 80, ""),
        custom("-web", "nginx", 80, ""),
        custom("web", "ng inx", 80, ""),
        custom("web", "nginx", 0, ""),
        custom("web", "nginx", 70000, ""),
        custom("web", "nginx", 80, "no equals sign"),
        json!({ "name": "db", "template": "nonsense" }),
        json!({ "name": "db", "template": "postgres", "public_port": 0 }),
        json!({ "name": "db", "template": "postgres", "domain": "db.example.com" }),
        json!({ "name": "kuma", "template": "uptime-kuma", "domain": "not a domain" }),
        // Games need a port, their license accepted and settings that exist.
        json!({ "name": "mine", "template": "minecraft", "accept_eula": true }),
        json!({ "name": "mine", "template": "minecraft", "public_port": 25565 }),
        json!({ "name": "mine", "template": "minecraft", "public_port": 25565, "accept_eula": true,
                "settings": { "TYPE": "nonsense" } }),
        json!({ "name": "mine", "template": "minecraft", "public_port": 25565, "accept_eula": true,
                "settings": { "MAX_PLAYERS": "-1" } }),
        json!({ "name": "game", "template": "factorio", "public_port": 34197,
                "domain": "game.example.com" }),
    ] {
        let (status, _) = admin.post("/api/services", new.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{new}");
    }
}

#[sqlx::test]
async fn only_admins_manage_services(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    admin.post("/api/users", account("sam")).await;
    let sam = admin.login("sam").await;
    sqlx::query(
        "INSERT INTO services (name, image, port, container, node_id)
         SELECT 'web', 'nginx', 80, 'none', id FROM nodes",
    )
    .execute(&db)
    .await
    .unwrap();

    let (status, services) = sam.get("/api/services").await;
    assert_eq!((status, services), (StatusCode::OK, json!([])));

    let new = json!({ "name": "db", "template": "postgres" });
    assert_eq!(
        sam.post("/api/services", new).await.0,
        StatusCode::FORBIDDEN
    );
    for path in ["", "/logs"] {
        let (status, _) = sam.get(&format!("/api/services/1{path}")).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
    for path in ["start", "stop", "restart", "terminal"] {
        let (status, _) = sam
            .post(&format!("/api/services/1/{path}"), json!({}))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
    let (status, _) = sam.put("/api/services/1/access", json!({})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(sam.delete("/api/services/1").await, StatusCode::FORBIDDEN);
}

#[sqlx::test]
async fn nodes_are_managed_by_admins(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    admin.post("/api/users", account("sam")).await;
    let sam = admin.login("sam").await;

    let (_, nodes) = admin.get("/api/nodes").await;
    assert_eq!(nodes[0]["name"], "This server");
    assert_eq!(nodes[0]["local"], true);
    assert_eq!(nodes[0]["online"], true);
    let local = format!("/api/nodes/{}", nodes[0]["id"]);
    assert_eq!(admin.delete(&local).await, StatusCode::CONFLICT);

    // Another node that's in use, and offline because nothing has connected to it.
    sqlx::query("INSERT INTO nodes (name, host) VALUES ('Berlin', '203.0.113.10')")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO services (name, image, port, container, node_id)
         SELECT 'web', 'nginx', 80, 'none', id FROM nodes WHERE name = 'Berlin'",
    )
    .execute(&db)
    .await
    .unwrap();
    let (_, nodes) = admin.get("/api/nodes").await;
    assert_eq!(nodes[1]["online"], false);
    assert_eq!(nodes[1]["services"], 1);
    assert_eq!(nodes[1]["address"], "root@203.0.113.10:22");
    let berlin = format!("/api/nodes/{}", nodes[1]["id"]);
    assert_eq!(admin.delete(&berlin).await, StatusCode::CONFLICT);
    let (_, services) = admin.get("/api/services").await;
    assert_eq!(services[0]["status"], "unknown");
    let start = format!("/api/services/{}/start", services[0]["id"]);
    let (status, _) = admin.post(&start, json!({})).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

    // Regular accounts only see which nodes there are.
    let (_, nodes) = sam.get("/api/nodes").await;
    assert_eq!(nodes[1]["name"], "Berlin");
    assert_eq!(nodes[1]["address"], Value::Null);
    assert_eq!(nodes[1]["error"], Value::Null);
    assert_eq!(sam.delete(&berlin).await, StatusCode::FORBIDDEN);
    let new = json!({ "name": "x", "url": "https://x.test", "panel_url": "https://y.test" });
    let (status, _) = sam.post("/api/nodes/wings", new).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Other nodes than those with Wings can't be added anymore.
    let new = json!({ "name": "x", "host": "203.0.113.11", "port": 22, "username": "root" });
    let (status, _) = admin.post("/api/nodes", new).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
}

#[sqlx::test]
async fn ports_are_allocated_per_node(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    admin.post("/api/users", account("sam")).await;
    let sam = admin.login("sam").await;
    let (_, nodes) = admin.get("/api/nodes").await;
    let node = &nodes[0]["id"];
    let uri = format!("/api/nodes/{node}/allocations");
    let ports = |text: &str| json!({ "ports": text });

    assert_eq!(
        admin.post(&uri, ports("7000-7002")).await.0,
        StatusCode::CREATED
    );
    // Ports it already has are skipped, unless there's nothing left to add.
    assert_eq!(
        admin.post(&uri, ports("7002, 7003")).await.0,
        StatusCode::CREATED
    );
    assert_eq!(
        admin.post(&uri, ports("7003")).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        admin.post(&uri, ports("70000")).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let missing = "/api/nodes/999/allocations";
    assert_eq!(
        admin.post(missing, ports("80")).await.0,
        StatusCode::NOT_FOUND
    );

    let insert = "INSERT INTO services (name, image, port, public_port, container, node_id)
                  SELECT $1, 'nginx', 80, $2, $1, id FROM nodes";
    let add =
        |name: &'static str, port: i32| sqlx::query(insert).bind(name).bind(port).execute(&db);
    add("web", 7001).await.unwrap();
    add("same-port", 7001).await.unwrap_err();
    add("not-allocated", 7100).await.unwrap_err();

    let (_, list) = admin.get("/api/allocations").await;
    assert_eq!(list.as_array().unwrap().len(), 4);
    assert_eq!(list[0]["service_name"], Value::Null);
    assert_eq!(list[1]["port"], 7001);
    assert_eq!(list[1]["service_name"], "web");

    assert_eq!(
        admin.delete(&format!("{uri}/7001")).await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        admin.delete(&format!("{uri}/7000")).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        admin.delete(&format!("{uri}/7000")).await,
        StatusCode::NOT_FOUND
    );

    assert_eq!(sam.get("/api/allocations").await.0, StatusCode::FORBIDDEN);
    assert_eq!(sam.post(&uri, ports("80")).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        sam.delete(&format!("{uri}/7001")).await,
        StatusCode::FORBIDDEN
    );
}

/// Commits files to the repository that `.cargo/config.toml` uses in place of one on GitHub.
fn push(repo: &str, files: &[(&str, &str)]) {
    let folder = std::path::Path::new("/tmp/voltadactyl-test").join(repo);
    std::fs::create_dir_all(&folder).unwrap();
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .current_dir(&folder)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    git(&["init", "--quiet", "--initial-branch=main"]);
    for (name, text) in files {
        std::fs::write(folder.join(name), text).unwrap();
    }
    git(&["add", "."]);
    git(&[
        "commit",
        "--quiet",
        "--allow-empty",
        "--message=Update the app",
    ]);
}

/// Waits until a deploy is over.
async fn deployed(client: &Client, uri: &str) -> Value {
    for _ in 0..300 {
        let (_, service) = client.get(uri).await;
        if service["status"] != "building" {
            return service;
        }
        sleep(Duration::from_millis(200)).await;
    }
    panic!("the build takes too long");
}

#[sqlx::test]
async fn services_are_built_from_a_repository(db: PgPool) {
    let repo = format!("app-{}", std::process::id());
    let dockerfile = "FROM valkey/valkey:9-alpine\n\
        COPY . /code\n\
        RUN --mount=type=cache,target=/cache cat /code/version && ls /code\n\
        CMD echo \"$(cat /code/version) on $PORT with $COLOR\"; exec sleep 1000\n";
    push(
        &repo,
        &[
            ("Dockerfile", dockerfile),
            ("version", "one"),
            ("secret", "x"),
            (".dockerignore", "secret"),
        ],
    );

    let admin = Client::admin(db).await;
    let new = |repo: &str, branch: &str| {
        json!({ "name": "app", "template": "github", "port": 3000, "variables": "COLOR=blue",
                "source": { "repo": format!("voltadactyl-test/{repo}"), "branch": branch,
                            "auto_deploy": true } })
    };
    for bad in [new("missing", ""), new(&repo, "missing"), new("a b", "")] {
        let (status, _) = admin.post("/api/services", bad).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let (status, body) = admin.post("/api/services", new(&repo, "")).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let uri = format!("/api/services/{}", body["id"]);
    let service = deployed(&admin, &uri).await;
    assert_eq!(service["status"], "running", "{service}");
    assert_eq!(service["source"]["branch"], "main");
    assert_eq!(service["source"]["message"], "Update the app");
    let log = service["source"]["log"].as_str().unwrap();
    assert!(log.contains("version") && !log.contains("secret"), "{log}");
    let logs = async || {
        sleep(Duration::from_millis(500)).await;
        admin.get(&format!("{uri}/logs")).await.1["text"].to_string()
    };
    assert!(logs().await.contains("one on 3000 with blue"));

    push(&repo, &[("version", "two")]);
    let deploy = format!("{uri}/deploy");
    assert_eq!(admin.post(&deploy, json!({})).await.0, StatusCode::ACCEPTED);
    let updated = deployed(&admin, &uri).await;
    assert_ne!(updated["source"]["commit"], service["source"]["commit"]);
    assert!(logs().await.contains("two on 3000 with blue"));

    // A version that stops right away is replaced by the one from before.
    let crash = "FROM valkey/valkey:9-alpine\nCMD echo no luck; exit 1\n";
    push(&repo, &[("Dockerfile", crash)]);
    admin.post(&deploy, json!({})).await;
    let failed = deployed(&admin, &uri).await;
    let error = failed["source"]["error"].to_string();
    assert!(
        error.contains("stopped right after") && error.contains("no luck"),
        "{failed}"
    );
    assert_eq!(failed["status"], "running");
    assert!(logs().await.contains("two on 3000"));

    // One that can't be built never replaces it.
    push(
        &repo,
        &[("Dockerfile", "FROM valkey/valkey:9-alpine\nRUN false\n")],
    );
    admin.post(&deploy, json!({})).await;
    let failed = deployed(&admin, &uri).await;
    assert_eq!(failed["status"], "running");
    assert_ne!(failed["source"]["error"], Value::Null);
    assert_eq!(failed["source"]["commit"], updated["source"]["commit"]);
    assert!(logs().await.contains("two on 3000"));

    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);
}

/// Waits until a service has this status.
async fn wait_for(admin: &Client, uri: &str, status: &str) -> Value {
    for _ in 0..300 {
        let (_, service) = admin.get(uri).await;
        if service["status"] == status {
            return service;
        }
        sleep(Duration::from_millis(200)).await;
    }
    panic!("{uri} never became {status}: {}", admin.get(uri).await.1);
}

/// Waits until a Valkey service accepts connections, which is a moment after it's running.
async fn wait_until_ready(admin: &Client, uri: &str) -> Value {
    let service = wait_for(admin, uri, "running").await;
    for _ in 0..100 {
        let (_, logs) = admin.get(&format!("{uri}/logs")).await;
        if logs["text"].as_str().unwrap().contains("Ready to accept") {
            return service;
        }
        sleep(Duration::from_millis(100)).await;
    }
    panic!("{uri} never got ready");
}

/// Sends the hello, and optionally some input, then collects output until this text appears
/// or the terminal closes.
async fn terminal(address: &str, ticket: &Value, input: &str, until: &str) -> String {
    let (mut socket, _) = connect_async(format!("ws://{address}/api/terminal"))
        .await
        .unwrap();
    let hello = json!({ "ticket": ticket, "cols": 80, "rows": 24 });
    socket.send(hello.to_string().into()).await.unwrap();
    socket.send(input.as_bytes().to_vec().into()).await.unwrap();
    let mut output = String::new();
    while let Ok(Some(Ok(message))) = timeout(Duration::from_secs(20), socket.next()).await {
        if message.is_binary() {
            output.push_str(&String::from_utf8_lossy(&message.into_data()));
        }
        if output.contains(until) {
            break;
        }
    }
    let _ = socket.close(None).await;
    output
}

/// Needs Docker, like the panel itself.
#[sqlx::test]
async fn a_service_runs_from_start_to_removal(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let new = json!({ "name": "cache", "template": "valkey" });
    let (status, created) = admin.post("/api/services", new.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    let uri = format!("/api/services/{}", created["id"]);
    let service = wait_until_ready(&admin, &uri).await;
    assert_eq!(service["connection"][0]["value"], "cache");
    assert_eq!(
        admin.post("/api/services", new).await.0,
        StatusCode::CONFLICT
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let api = admin.api.clone();
    tokio::spawn(async move { axum::serve(listener, api).await });

    // The shell works, and valkey-cli is already logged in.
    let (_, body) = admin.post(&format!("{uri}/terminal"), json!({})).await;
    let input = "valkey-cli ping; echo $((40+2))end\n";
    let output = terminal(&address, &body["ticket"], input, "42end").await;
    assert!(output.contains("PONG"), "{output}");
    // A ticket only works once.
    let again = terminal(&address, &body["ticket"], input, "42end").await;
    assert_eq!(again, "");

    // The earlier shell is gone, so only this one is left.
    sleep(Duration::from_secs(1)).await;
    let (_, body) = admin.post(&format!("{uri}/terminal"), json!({})).await;
    let input = "cat /proc/[0-9]*/environ | tr '\\0' '\\n' | grep ^VOLTADACTYL_TERMINAL \
                 | sort -u | sed 's/=.*/ left/'; echo do''ne\n";
    let output = terminal(&address, &body["ticket"], input, "done").await;
    let left = output.matches("VOLTADACTYL_TERMINAL left").count();
    assert_eq!(left, 1, "{output}");

    // A public port that's taken changes nothing, and the service keeps running.
    let access = format!("{uri}/access");
    let taken = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let (status, _) = admin.put(&access, json!({ "public_port": port })).await;
    assert_eq!(status, StatusCode::CONFLICT, "the port isn't allocated yet");
    let node = admin.get("/api/nodes").await.1[0]["id"].clone();
    let ports = json!({ "ports": port.to_string() });
    let allocations = format!("/api/nodes/{node}/allocations");
    assert_eq!(admin.post(&allocations, ports).await.0, StatusCode::CREATED);
    let (status, body) = admin.put(&access, json!({ "public_port": port })).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(
        body["error"].as_str().unwrap().contains("already in use"),
        "{body}"
    );
    let service = wait_for(&admin, &uri, "running").await;
    assert_eq!(service["public_port"], Value::Null);

    // A free one replaces the container but keeps the data.
    let run = async |input: &str| {
        let (_, body) = admin.post(&format!("{uri}/terminal"), json!({})).await;
        terminal(
            &address,
            &body["ticket"],
            &format!("{input}; echo do''ne\n"),
            "done",
        )
        .await
    };
    assert!(run("valkey-cli set fruit mango").await.contains("OK"));
    drop(taken);
    let (status, _) = admin.put(&access, json!({ "public_port": port })).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let service = wait_until_ready(&admin, &uri).await;
    assert_eq!(service["public_port"], port);
    TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    assert!(run("valkey-cli get fruit").await.contains("mango"));

    // Limits apply to the running container, and bad ones change nothing.
    let settings = format!("{uri}/settings");
    let limits = json!({ "memory_mb": 128, "cpus": 0.5 });
    let (status, _) = admin.put(&settings, limits).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let service = wait_until_ready(&admin, &uri).await;
    assert_eq!(service["memory_mb"], 128);
    assert_eq!(service["cpus"], 0.5);
    // The first of each pair is where newer kernels keep it.
    let output = run(
        "cd /sys/fs/cgroup; cat memory.max || cat memory/memory.limit_in_bytes; \
         cat cpu.max || cat cpu/cpu.cfs_quota_us",
    )
    .await;
    assert!(output.contains("134217728"), "{output}");
    assert!(output.contains("\n50000"), "{output}");
    assert!(run("valkey-cli get fruit").await.contains("mango"));
    for (limits, expected) in [
        (json!({ "memory_mb": 1 }), StatusCode::UNPROCESSABLE_ENTITY),
        (json!({ "cpus": 0.0 }), StatusCode::UNPROCESSABLE_ENTITY),
        // More than the server has.
        (json!({ "cpus": 1000 }), StatusCode::BAD_GATEWAY),
    ] {
        assert_eq!(admin.put(&settings, limits).await.0, expected);
    }
    let service = wait_until_ready(&admin, &uri).await;
    assert_eq!(service["cpus"], 0.5);

    let (status, _) = admin.post(&format!("{uri}/stop"), json!({})).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    wait_for(&admin, &uri, "stopped").await;
    let (status, _) = admin.post(&format!("{uri}/start"), json!({})).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    wait_for(&admin, &uri, "running").await;

    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);
    assert_eq!(admin.get(&uri).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn servers_behind_a_proxy_have_no_public_port(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let node = admin.get("/api/nodes").await.1[0]["id"].clone();
    let ports = json!({ "ports": "31401-31402" });
    admin
        .post(&format!("/api/nodes/{node}/allocations"), ports)
        .await;
    let new = |name: &str, template: &str, settings: Value| {
        json!({ "name": name, "template": template, "public_port": 31401, "accept_eula": true,
                "settings": settings })
    };
    let proxied = json!({ "ONLINE_MODE": "FALSE", "TYPE": "FOLIA" });
    let (status, body) = admin
        .post("/api/services", new("lobby", "minecraft", proxied))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let lobby = format!("/api/services/{}", body["id"]);
    let service = admin.get(&lobby).await.1;
    assert_eq!(service["public_port"], Value::Null);
    assert_eq!(service["connection"][0]["value"], "lobby");

    let bad = json!({ "SERVERS": "lobby; Survival" });
    let (status, _) = admin.post("/api/services", new("p", "velocity", bad)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    for (template, file) in [("velocity", "velocity.toml"), ("bungeecord", "config.yml")] {
        // The port is free, because the server behind the proxy didn't take it.
        let servers = json!({ "SERVERS": "lobby, survival" });
        let (status, body) = admin
            .post("/api/services", new("proxy", template, servers))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let config = format!("cat /server/{file}");
        let mut text = String::new();
        for _ in 0..150 {
            text = run_in(&db, &body["id"], &config).await;
            if text.contains("survival:25565") {
                break;
            }
            sleep(Duration::from_millis(200)).await;
        }
        assert!(
            text.contains("lobby:25565") && text.contains("survival:25565"),
            "{text}"
        );
        assert!(!text.contains("minecraft:25565"), "{text}");
        remove(&admin, &format!("/api/services/{}", body["id"])).await;
    }
    remove(&admin, &lobby).await;
}

/// Removes a service, which only works once it's done starting.
async fn remove(admin: &Client, uri: &str) {
    for _ in 0..200 {
        if admin.delete(uri).await == StatusCode::NO_CONTENT {
            return;
        }
        sleep(Duration::from_millis(200)).await;
    }
    panic!("{uri} couldn't be removed");
}

#[sqlx::test]
async fn services_can_be_suspended_and_reinstalled(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let new = json!({ "name": "wipe", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let id = &created["id"];
    let uri = format!("/api/services/{id}");
    let act = async |action: &str| admin.post(&format!("{uri}/{action}"), json!({})).await.0;
    let service = wait_until_ready(&admin, &uri).await;
    let password = &service["connection"][2]["value"];
    run_in(&db, id, "valkey-cli set fruit mango; valkey-cli save").await;

    // It's already on the only node.
    for (node, expected) in [
        (service["node_id"].clone(), StatusCode::CONFLICT),
        (json!(99), StatusCode::SERVICE_UNAVAILABLE),
    ] {
        let to = json!({ "node_id": node });
        let (status, _) = admin.post(&format!("{uri}/move"), to).await;
        assert_eq!(status, expected);
    }

    assert_eq!(act("suspend").await, StatusCode::NO_CONTENT);
    assert_eq!(admin.get(&uri).await.1["status"], "suspended");
    for action in ["start", "restart", "reinstall"] {
        assert_eq!(act(action).await, StatusCode::CONFLICT, "{action}");
    }
    // Changing its settings, even twice, doesn't start it.
    for memory in [100, 200] {
        let limits = json!({ "memory_mb": memory });
        let (status, _) = admin.put(&format!("{uri}/settings"), limits).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    assert_eq!(act("unsuspend").await, StatusCode::NO_CONTENT);
    assert_eq!(admin.get(&uri).await.1["status"], "stopped");
    assert_eq!(act("start").await, StatusCode::ACCEPTED);
    wait_until_ready(&admin, &uri).await;
    let get = "valkey-cli get fruit";
    assert_eq!(run_in(&db, id, get).await.trim(), "mango");

    assert_eq!(act("reinstall").await, StatusCode::ACCEPTED);
    let fresh = wait_until_ready(&admin, &uri).await;
    assert_eq!(fresh["memory_mb"], 200);
    assert_eq!(&fresh["connection"][2]["value"], password);
    assert_eq!(run_in(&db, id, get).await.trim(), "");
    remove(&admin, &uri).await;
}

#[sqlx::test]
async fn services_get_their_own_databases(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let add = async |name: &str, template: &str| {
        let new = json!({ "name": name, "template": template });
        let (status, body) = admin.post("/api/services", new).await;
        assert_eq!(status, StatusCode::CREATED);
        body["id"].clone()
    };
    let game = add("game", "valkey").await;
    let game_uri = format!("/api/services/{game}");
    let uri = format!("{game_uri}/databases");
    let hosts = [
        ("postgres", add("pg", "postgres").await),
        ("mariadb", add("maria", "mariadb").await),
    ];
    let (_, before) = admin.get(&uri).await;
    assert_eq!(before["databases"], json!([]));
    assert_eq!(before["hosts"].as_array().unwrap().len(), 2);

    for (name, host) in [("Upper", &hosts[0].1), ("a'b", &hosts[0].1), ("ok", &game)] {
        let new = json!({ "host_id": host, "name": name });
        let (status, _) = admin.post(&uri, new).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}");
    }

    for (kind, host) in &hosts {
        let new = json!({ "host_id": host, "name": "data_1" });
        let mut last = Default::default();
        // It takes a while before a new database service accepts connections.
        for _ in 0..120 {
            last = admin.post(&uri, new.clone()).await;
            if last.0 == StatusCode::CREATED {
                break;
            }
            sleep(Duration::from_millis(500)).await;
        }
        assert_eq!(last.0, StatusCode::CREATED, "{kind}: {}", last.1);
        let (status, _) = admin.post(&uri, new).await;
        assert_eq!(status, StatusCode::CONFLICT);

        let (_, list) = admin.get(&uri).await;
        let database = list["databases"].as_array().unwrap().last().unwrap();
        assert_eq!(database["reachable"], true);
        let url = database["connection"][5]["value"].as_str().unwrap();
        let name = database["name"].as_str().unwrap();
        let password = database["connection"][4]["value"].as_str().unwrap();
        // Its user can use its own database, but not the others.
        let sql = "CREATE TABLE t (n INT); INSERT INTO t VALUES (42); SELECT n FROM t";
        let client = |database: &str| match *kind {
            "postgres" => {
                let own = url.rsplit_once('/').unwrap().0;
                format!("psql -At {own}/{database} -c")
            }
            _ => format!("mariadb -N -h maria -u {name} -p{password} {database} -e"),
        };
        let printed = run_in(&db, host, &format!("{} '{sql}'", client(name))).await;
        assert!(printed.trim().ends_with("42"), "{kind}: {printed}");
        let other = format!("{} 'CREATE TABLE t (n INT)' && echo made", client("app"));
        assert_eq!(run_in(&db, host, &other).await, "", "{kind}");

        let (_, details) = admin.get(&format!("/api/services/{host}")).await;
        assert_eq!(details["used_by"], json!(["game"]));
        let again = format!("{} 'SELECT 1'", client(name));
        assert_eq!(run_in(&db, host, &again).await.trim(), "1");

        if *kind == "postgres" {
            let one = format!("{uri}/{}", database["id"]);
            assert_eq!(admin.delete(&one).await, StatusCode::NO_CONTENT);
            assert_eq!(run_in(&db, host, &again).await, "");
        } else {
            // Without the database service, its databases can't be removed.
            let stop = format!("/api/services/{host}/stop");
            admin.post(&stop, json!({})).await;
            assert_eq!(admin.delete(&game_uri).await, StatusCode::BAD_GATEWAY);
            let start = format!("/api/services/{host}/start");
            admin.post(&start, json!({})).await;
            remove(&admin, &game_uri).await;
            assert_eq!(run_in(&db, host, &again).await, "");
        }
    }
    for (_, host) in &hosts {
        remove(&admin, &format!("/api/services/{host}")).await;
    }
}

#[sqlx::test]
async fn output_can_be_followed_across_a_restart(db: PgPool) {
    let admin = Client::admin(db).await;
    let new = json!({ "name": "follow", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let uri = format!("/api/services/{}", created["id"]);
    wait_until_ready(&admin, &uri).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(axum::serve(listener, admin.api.clone()).into_future());

    let ticket = admin.post(&format!("{uri}/terminal"), json!({})).await.1["ticket"].clone();
    let (mut socket, _) = connect_async(format!("ws://{address}/api/terminal"))
        .await
        .unwrap();
    let hello = json!({ "ticket": ticket }).to_string();
    socket.send(hello.into()).await.unwrap();
    let mut output = String::new();
    let mut restarted = false;
    while output.matches("Ready to accept").count() < 2 {
        let message = timeout(Duration::from_secs(20), socket.next()).await;
        let message = message.expect(&output).unwrap().unwrap();
        if message.is_binary() {
            output.push_str(&String::from_utf8_lossy(&message.into_data()));
        }
        if !restarted && output.contains("Ready to accept") {
            restarted = true;
            let (status, _) = admin.post(&format!("{uri}/restart"), json!({})).await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
    }

    let command = json!({ "command": "list" });
    let (status, _) = admin.post(&format!("{uri}/command"), command).await;
    assert_eq!(status, StatusCode::CONFLICT, "only games take commands");
    remove(&admin, &uri).await;
}

/// Sends or gets the raw content of a file.
async fn content(
    client: &Client,
    method: Method,
    uri: &str,
    body: Vec<u8>,
) -> (StatusCode, Vec<u8>) {
    let token = client.token.as_ref().unwrap();
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(body))
        .unwrap();
    let response = client.api.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, bytes.to_vec())
}

#[sqlx::test]
async fn files_can_be_managed(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let new = json!({ "name": "files", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let id = &created["id"];
    let uri = format!("/api/services/{id}");
    let files = format!("{uri}/files");
    wait_until_ready(&admin, &uri).await;

    let folder = json!({ "path": "/data/My plugins" });
    let (status, body) = admin.post(&format!("{files}/folder"), folder.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, _) = admin.post(&format!("{files}/folder"), folder).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let text = format!("{files}/text");
    let new = json!({ "path": "/data/My plugins/config.yml", "text": "motd: Héllo\n" });
    assert_eq!(admin.put(&text, new).await.0, StatusCode::NO_CONTENT);
    // The service can use it, because it has the same owner as its other files.
    let seen =
        "cat '/data/My plugins/config.yml'; stat -c '%u' /data '/data/My plugins/config.yml'";
    assert_eq!(run_in(&db, id, seen).await, "motd: Héllo\n999\n999\n");

    // More than the usual limit for a request, and not text.
    let large: Vec<u8> = (0..5_000_000u32).map(|n| (n % 251) as u8).collect();
    let at = format!("{files}/content?path=/data/world.zip");
    let (status, _) = content(&admin, Method::POST, &at, large.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = admin.get(&format!("{text}?path=/data/world.zip")).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Everything also works while the service is stopped.
    admin.post(&format!("{uri}/stop"), json!({})).await;
    let (status, back) = content(&admin, Method::GET, &at, Vec::new()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(back == large, "the file changed on the way");
    let (_, read) = admin
        .get(&format!("{text}?path=/data/My%20plugins/config.yml"))
        .await;
    assert_eq!(read["text"], "motd: Héllo\n");
    let names = async || {
        let (status, list) = admin.get(&files).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list["path"], "/data");
        let entries = list["entries"].as_array().unwrap().iter();
        entries
            .map(|entry| entry["name"].as_str().unwrap().to_owned())
            .filter(|name| !name.contains("append") && !name.contains("rdb"))
            .collect::<Vec<_>>()
    };
    assert_eq!(names().await, ["My plugins", "world.zip"]);
    let move_it = json!({ "from": "/data/world.zip", "to": "/data/My plugins/world.zip" });
    let (status, _) = admin
        .post(&format!("{files}/rename"), move_it.clone())
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = admin.post(&format!("{files}/rename"), move_it).await;
    assert_eq!(status, StatusCode::CONFLICT);
    for (path, expected) in [
        ("/etc/passwd", StatusCode::UNPROCESSABLE_ENTITY),
        ("/data/../etc", StatusCode::UNPROCESSABLE_ENTITY),
        ("/data", StatusCode::UNPROCESSABLE_ENTITY),
        ("/data/nothing", StatusCode::NOT_FOUND),
        ("/data/My%20plugins", StatusCode::NO_CONTENT),
    ] {
        let status = admin.delete(&format!("{files}?path={path}")).await;
        assert_eq!(status, expected, "{path}");
    }
    assert!(names().await.is_empty());
    // Removing it also removes the helper, which would keep the volume in use.
    remove(&admin, &uri).await;
}

/// A folder to use [`sftp`] in, with a program that enters the password.
fn sftp_folder(port: u16) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("voltadactyl-sftp-{port}"));
    std::fs::create_dir(&folder).unwrap();
    let ask = folder.join("ask");
    std::fs::write(&ask, "#!/bin/sh\necho \"$PASSWORD\"\n").unwrap();
    std::fs::set_permissions(&ask, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    folder
}

/// Runs the program that people use, with a batch of commands. Returns what it said, and its
/// errors.
async fn sftp(
    folder: &std::path::Path,
    port: u16,
    user: &str,
    password: &str,
    batch: &str,
) -> (String, String) {
    let file = folder.join("batch");
    std::fs::write(&file, batch).unwrap();
    // Asking for a password doesn't work with -b, so the batch comes in like typed commands.
    let done = tokio::process::Command::new("sftp")
        .args(["-F", "/dev/null", "-P", &port.to_string()])
        .args(["-o", "StrictHostKeyChecking=no"])
        .args(["-o", "UserKnownHostsFile=/dev/null"])
        .args(["-o", "NumberOfPasswordPrompts=1"])
        .arg(format!("{user}@127.0.0.1"))
        .current_dir(folder)
        .env("SSH_ASKPASS", folder.join("ask"))
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env("PASSWORD", password)
        .stdin(std::fs::File::open(&file).unwrap())
        .output();
    let done = timeout(Duration::from_secs(40), done)
        .await
        .unwrap()
        .unwrap();
    (
        String::from_utf8_lossy(&done.stdout).into_owned(),
        String::from_utf8_lossy(&done.stderr).into_owned(),
    )
}

#[sqlx::test]
async fn files_are_served_over_sftp(db: PgPool) {
    let state = AppState::new(db.clone()).await.unwrap();
    let admin = Client::with(&state).set_up().await;
    let new = json!({ "name": "sftp", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let id = &created["id"];
    let uri = format!("/api/services/{id}");
    wait_until_ready(&admin, &uri).await;
    admin.post("/api/users", account("member")).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(serve_sftp_on(state, listener));

    let folder = sftp_folder(port);
    let ask = folder.join("ask");
    std::fs::write(folder.join("large"), vec![7u8; 3_000_000]).unwrap();
    let run = async |user: &str, password: &str, batch: &str| {
        sftp(&folder, port, user, password, batch).await
    };
    let user = format!("admin.{id}");
    let (out, err) = run(&user, PASSWORD, "pwd\nput large\nls -l\nget large back\n").await;
    assert!(
        out.contains("/data") && out.contains("3000000"),
        "{out}\n{err}"
    );
    let back = std::fs::read(folder.join("back")).unwrap();
    assert_eq!(back, vec![7u8; 3_000_000]);
    let owner = run_in(&db, id, "stat -c '%u %s' /data/large").await;
    assert_eq!(owner, "999 3000000\n");

    for (user, password) in [
        (user.as_str(), "wrong password"),
        (&format!("member.{id}"), PASSWORD),
        ("admin", PASSWORD),
        ("nobody.1", PASSWORD),
    ] {
        let (out, err) = run(user, password, "ls\n").await;
        assert!(err.contains("Permission denied"), "{user}: {out}\n{err}");
    }
    let (out, err) = run("admin.999", PASSWORD, "ls\n").await;
    assert!(
        !out.contains("large") && err.contains("no longer exists"),
        "{out}\n{err}"
    );

    // With two-factor login it also asks for a code, but only once for the same person.
    let two_factor = "/api/account/two-factor";
    let current = json!({ "current_password": PASSWORD });
    let (_, setup) = admin.post(two_factor, current).await;
    let url = setup["url"].as_str().unwrap();
    let code = json!({ "code": app_code(url, -1) });
    assert_eq!(admin.put(two_factor, code).await.0, StatusCode::OK);
    let (_, err) = run(&user, PASSWORD, "ls\n").await;
    assert!(err.contains("Permission denied"), "{err}");
    let answers =
        "#!/bin/sh\ncase \"$1\" in *code*) echo \"$CODE\";; *) echo \"$PASSWORD\";; esac\n";
    std::fs::write(&ask, answers.replace("$CODE", &app_code(url, 0))).unwrap();
    let (out, err) = run(&user, PASSWORD, "ls\n").await;
    assert!(out.contains("large"), "{out}\n{err}");
    std::fs::write(&ask, answers.replace("$CODE", "none")).unwrap();
    let (out, err) = run(&user, PASSWORD, "ls\n").await;
    assert!(out.contains("large"), "{out}\n{err}");
    remove(&admin, &uri).await;
    std::fs::remove_dir_all(folder).unwrap();
}

#[sqlx::test]
async fn schedules_run_by_themselves(db: PgPool) {
    let state = AppState::new(db.clone()).await.unwrap();
    let admin = Client::with(&state).set_up().await;
    let new = json!({ "name": "timed", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let uri = format!("/api/services/{}", created["id"]);
    let schedules = format!("{uri}/schedules");
    wait_until_ready(&admin, &uri).await;

    for (wrong, expected) in [
        (
            json!({ "cron": "61 * * * *", "action": "stop" }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({ "cron": "* * * * *", "action": "stop", "timezone": "Mars/Base" }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        // Only game servers take commands.
        (
            json!({ "cron": "* * * * *", "action": "command", "command": "list" }),
            StatusCode::CONFLICT,
        ),
    ] {
        let (status, body) = admin.post(&schedules, wrong).await;
        assert_eq!(status, expected, "{body}");
    }
    let stop = json!({ "cron": "* * * * *", "action": "stop", "timezone": "Asia/Kolkata" });
    assert_eq!(admin.post(&schedules, stop).await.0, StatusCode::CREATED);
    // Only matches if the time zone is ignored, so it shouldn't run.
    let hour: i32 = sqlx::query_scalar("SELECT extract(hour FROM now() AT TIME ZONE 'UTC')::int")
        .fetch_one(&db)
        .await
        .unwrap();
    let cron = format!("* {hour} * * *");
    let start = json!({ "cron": cron, "action": "start", "timezone": "Asia/Tokyo" });
    let (_, idle) = admin.post(&schedules, start).await;

    let watcher = tokio::spawn(watch_schedules(state));
    let stopped = async {
        while admin.get(&uri).await.1["status"] != "stopped" {
            sleep(Duration::from_millis(200)).await;
        }
    };
    timeout(Duration::from_secs(30), stopped).await.unwrap();
    let (_, list) = admin.get(&schedules).await;
    assert!(list[0]["last_run_at"].is_i64(), "{list}");
    assert_eq!(list[0]["last_error"], Value::Null);
    assert_eq!(list[1]["last_run_at"], Value::Null, "{list}");
    let (_, activity) = admin.get("/api/activity").await;
    let entry = &activity["entries"][0];
    assert_eq!(
        (&entry["action"], &entry["username"]),
        (&json!("Stopped service"), &Value::Null)
    );
    watcher.abort();

    let one = format!("{schedules}/{}", idle["id"]);
    assert_eq!(admin.delete(&one).await, StatusCode::NO_CONTENT);
    assert_eq!(admin.delete(&one).await, StatusCode::NOT_FOUND);
    remove(&admin, &uri).await;
}

#[sqlx::test]
async fn schedules_do_several_steps(db: PgPool) {
    build_game_images();
    let state = AppState::new(db.clone()).await.unwrap();
    let admin = Client::with(&state).set_up().await;
    let ports = json!({ "ports": "24586" });
    let (_, nodes) = admin.get("/api/nodes").await;
    let node = format!("/api/nodes/{}/allocations", nodes[0]["id"]);
    admin.post(&node, ports).await;
    let import = json!({ "egg": game_egg().to_string() });
    let (_, egg) = admin.post("/api/eggs", import).await;
    let new = json!({
        "name": "steps", "template": format!("egg-{}", egg["id"]), "public_port": 24586,
        "memory_mb": 128, "accept_eula": true, "settings": { "NAME": "Steps" },
    });
    let (status, created) = admin.post("/api/services", new).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let uri = format!("/api/services/{}", created["id"]);
    let schedules = format!("{uri}/schedules");
    wait_for(&admin, &uri, "running").await;

    let say = |text: &str| json!({ "action": "command", "command": text });
    let wait = |seconds: u32| json!({ "action": "wait", "seconds": seconds });
    let stop = json!({ "action": "stop" });
    let steps = |steps: Value| json!({ "cron": "* * * * *", "steps": steps });
    for wrong in [
        json!([]),
        json!([stop, wait(5)]),
        json!([wait(0), stop]),
        json!([wait(90_000), stop]),
        json!([{ "action": "wait" }, stop]),
        json!(vec![stop.clone(); 21]),
    ] {
        let (status, body) = admin.post(&schedules, steps(wrong)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    let all =
        json!([say(" Restarting soon "), wait(2), { "action": "backup" }, { "action": "restart" }]);
    let (status, body) = admin.post(&schedules, steps(all)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let one = format!("{schedules}/{}", body["id"]);

    let watcher = tokio::spawn(watch_schedules(state.clone()));
    let mut seen = Vec::new();
    let ended = async |seen: &mut Vec<i64>| {
        loop {
            let (_, list) = admin.get(&schedules).await;
            match list[0]["step"].as_i64() {
                Some(step) if seen.last() != Some(&step) => seen.push(step),
                None if list[0]["last_run_at"].is_i64() => return list[0].clone(),
                _ => {}
            }
            sleep(Duration::from_millis(20)).await;
        }
    };
    let done = timeout(Duration::from_secs(60), ended(&mut seen))
        .await
        .unwrap();
    watcher.abort();
    assert_eq!(done["last_error"], Value::Null);
    assert_eq!(done["steps"][0], say("Restarting soon"));
    assert!(seen.contains(&1) && seen.contains(&3), "{seen:?}");
    let (_, activity) = admin.get("/api/activity").await;
    let did: Vec<_> = activity["entries"]
        .as_array()
        .unwrap()
        .iter()
        .take(3)
        .collect();
    let did: Vec<_> = did.iter().map(|entry| entry["action"].clone()).collect();
    assert_eq!(did, ["Restarted service", "Backed up", "Ran command"]);
    let (_, details) = admin.get(&uri).await;
    assert_eq!(details["status"], "running");

    // It goes on where it was when the panel stopped, and after steps that fail if it should.
    let mut next = steps(json!([stop, wait(3600), say("anyone?"), { "action": "start" }]));
    next["keep_going"] = true.into();
    assert_eq!(admin.put(&one, next).await.0, StatusCode::NO_CONTENT);
    let cut = |step: i32, ago: i32| {
        let db = db.clone();
        async move {
            sqlx::query("UPDATE schedules SET step = $1, step_at = now() - make_interval(secs => $2), cron = '0 0 30 2 *'")
                .bind(step).bind(f64::from(ago)).execute(&db).await.unwrap();
        }
    };
    let run = async || {
        let watcher = tokio::spawn(watch_schedules(state.clone()));
        let done = timeout(Duration::from_secs(30), ended(&mut Vec::new()))
            .await
            .unwrap();
        watcher.abort();
        done["last_error"].clone()
    };
    admin.post(&format!("{uri}/stop"), json!({})).await;
    cut(1, 5).await;
    assert_eq!(run().await, "Step 3: It isn't running. Start it first.");
    assert_eq!(admin.get(&uri).await.1["status"], "running");
    // But not hours later.
    cut(0, 7200).await;
    assert_eq!(run().await, "The panel was off for too long while it ran.");
    assert_eq!(admin.get(&uri).await.1["status"], "running");

    // Without that, the rest is skipped.
    let next =
        steps(json!([{ "action": "start" }, say("one"), stop, say("two"), { "action": "start" }]));
    assert_eq!(
        admin.put(&one, next.clone()).await.0,
        StatusCode::NO_CONTENT
    );
    cut(0, 0).await;
    assert_eq!(run().await, "Step 4: It isn't running. Start it first.");
    assert_eq!(admin.get(&uri).await.1["status"], "stopped");

    assert_eq!(admin.delete(&one).await, StatusCode::NO_CONTENT);
    assert_eq!(admin.put(&one, next).await.0, StatusCode::NOT_FOUND);
    remove(&admin, &uri).await;
}

#[sqlx::test(migrations = false)]
async fn schedules_from_before_steps_keep_working(db: PgPool) {
    sqlx::migrate!().run_to(27, &db).await.unwrap();
    sqlx::query(
        "WITH node AS (SELECT id FROM nodes LIMIT 1), service AS (
             INSERT INTO services (name, image, port, container, node_id)
             SELECT 'web', 'nginx', 80, 'web', id FROM node RETURNING id
         )
         INSERT INTO schedules (service_id, cron, timezone, action, command)
         SELECT id, '0 4 * * *', 'UTC', action, command FROM service,
             (VALUES ('stop', NULL), ('command', 'say hi')) AS old (action, command)",
    )
    .execute(&db)
    .await
    .unwrap();
    let admin = Client::admin(db).await;
    let (_, list) = admin.get("/api/services/1/schedules").await;
    assert_eq!(list[0]["steps"], json!([{ "action": "stop" }]));
    let command = json!([{ "action": "command", "command": "say hi" }]);
    assert_eq!(list[1]["steps"], command);
}

#[sqlx::test]
async fn assistants_manage_services_over_mcp(db: PgPool) {
    let admin = Client::admin(db).await;
    let key = async |read_only: bool| {
        let new = json!({ "name": "assistant", "read_only": read_only });
        let (_, body) = admin.post("/api/keys", new).await;
        let token = Some(body["key"].as_str().unwrap().to_owned());
        Client {
            api: admin.api.clone(),
            token,
        }
    };
    let (writer, reader) = (key(false).await, key(true).await);
    let ask = async |client: &Client, method: &str, params: Value| {
        let message = json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params });
        let (status, body) = client.post("/api/mcp", message).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["id"], 7);
        body
    };
    // Returns the text, and whether it's an error.
    let call = async |client: &Client, name: &str, arguments: Value| {
        let params = json!({ "name": name, "arguments": arguments });
        let body = ask(client, "tools/call", params).await;
        let text = body["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned();
        (text, body["result"]["isError"].as_bool().unwrap())
    };

    let hello = json!({ "protocolVersion": "2025-06-18", "capabilities": {} });
    let started = ask(&writer, "initialize", hello).await;
    assert_eq!(started["result"]["protocolVersion"], "2025-06-18");
    let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    assert_eq!(
        writer.post("/api/mcp", ready.clone()).await.0,
        StatusCode::ACCEPTED
    );
    // Someone's login doesn't work here, only a key.
    assert_eq!(
        admin.post("/api/mcp", ready.clone()).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        writer.get("/api/mcp").await.0,
        StatusCode::METHOD_NOT_ALLOWED
    );
    let unknown = ask(&writer, "resources/list", json!({})).await;
    assert_eq!(unknown["error"]["code"], -32601);
    let all = ask(&writer, "tools/list", json!({})).await;
    let some = ask(&reader, "tools/list", json!({})).await;
    let count = |body: &Value| body["result"]["tools"].as_array().unwrap().len();
    assert!(count(&some) > 5 && count(&all) > count(&some));

    let new = json!({ "name": "cache", "template": "valkey" });
    let (text, is_error) = call(&reader, "add_service", new.clone()).await;
    assert!(is_error && text.contains("can't change"), "{text}");
    let (text, is_error) = call(&writer, "add_service", new).await;
    assert!(!is_error, "{text}");
    let (_, list) = admin.get("/api/services").await;
    let id = list[0]["id"].clone();
    let uri = format!("/api/services/{id}");
    wait_until_ready(&admin, &uri).await;

    // The password never reaches the assistant.
    let (_, full) = admin.get(&uri).await;
    let details = full["connection"].as_array().unwrap().iter();
    let secrets = details.filter(|detail| detail["secret"] == true);
    let secrets: Vec<_> = secrets
        .map(|detail| detail["value"].as_str().unwrap())
        .collect();
    assert!(!secrets.is_empty());
    let (shown, _) = call(&reader, "get_service", json!({ "service_id": id })).await;
    assert!(shown.contains("cache") && secrets.iter().all(|&secret| !shown.contains(secret)));

    let (logs, _) = call(&reader, "get_logs", json!({ "service_id": id, "lines": 2 })).await;
    assert!((1..=2).contains(&logs.lines().count()), "{logs}");
    let file = json!({ "service_id": id, "path": "/data/a & b.txt", "text": "hello" });
    let (text, is_error) = call(&writer, "write_file", file.clone()).await;
    assert!(!is_error, "{text}");
    assert_eq!(
        call(&reader, "read_file", file).await,
        ("hello".into(), false)
    );
    let missing = call(&writer, "get_service", json!({ "service_id": 999 })).await;
    assert_eq!(missing, ("This service no longer exists.".into(), true));
    let (_, is_error) = call(&writer, "get_service", json!({ "service_id": "1/../2" })).await;
    assert!(is_error);
    // The log says it was done with the key.
    let (_, activity) = admin.get("/api/activity").await;
    assert_eq!(
        activity["entries"][0]["username"],
        "admin (API key assistant)"
    );
    remove(&admin, &uri).await;
}

/// Runs a command in a service's container and returns what it printed.
async fn run_in(db: &PgPool, id: &Value, command: &str) -> String {
    let container: String = sqlx::query_scalar("SELECT container FROM services WHERE id = $1")
        .bind(id.as_i64())
        .fetch_one(db)
        .await
        .unwrap();
    let done = std::process::Command::new("docker")
        .args(["exec", &container, "sh", "-c", command])
        .output()
        .unwrap();
    String::from_utf8_lossy(&done.stdout).into_owned()
}

#[sqlx::test]
async fn a_service_with_a_full_disk_is_stopped(db: PgPool) {
    let state = AppState::new(db.clone()).await.unwrap();
    let admin = Client::with(&state).set_up().await;
    let new = |mb: i32| json!({ "name": "full", "template": "valkey", "disk_mb": mb });
    let (status, _) = admin.post("/api/services", new(1)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, created) = admin.post("/api/services", new(64)).await;
    let uri = format!("/api/services/{}", created["id"]);
    wait_until_ready(&admin, &uri).await;
    let watch = tokio::spawn(watch_disks(state.clone()));
    // Docker goes over every file, which is slow while other tests run.
    for _ in 0..600 {
        if admin.get(&uri).await.1["disk_used"] != Value::Null {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    watch.abort();
    let service = wait_for(&admin, &uri, "running").await;
    assert!(
        service["disk_used"].as_u64().unwrap() < 64 << 20,
        "{service}"
    );

    run_in(
        &db,
        &created["id"],
        "dd if=/dev/zero of=/data/big bs=1M count=70",
    )
    .await;
    let watch = tokio::spawn(watch_disks(state));
    let service = wait_for(&admin, &uri, "failed").await;
    watch.abort();
    assert!(
        service["error"]
            .as_str()
            .unwrap()
            .contains("limit is 64 MB")
    );

    // A higher limit is saved without a restart, and then it can run again.
    let limits = json!({ "disk_mb": 500 });
    let (status, _) = admin.put(&format!("{uri}/settings"), limits).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    admin.post(&format!("{uri}/start"), json!({})).await;
    let service = wait_for(&admin, &uri, "running").await;
    assert_eq!(service["disk_mb"], 500);
    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn a_missing_image_is_explained(db: PgPool) {
    let admin = Client::admin(db).await;
    let new = json!({ "name": "web", "template": "custom", "port": 80,
                      "image": "voltadactyl.invalid/none" });
    let (_, created) = admin.post("/api/services", new).await;
    let uri = format!("/api/services/{}", created["id"]);
    let service = wait_for(&admin, &uri, "failed").await;
    assert!(!service["error"].as_str().unwrap().is_empty());
    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn only_admins_manage_accounts(db: PgPool) {
    let admin = Client::admin(db).await;
    let (_, user) = admin.post("/api/users", account("sam")).await;
    assert_eq!(user["is_admin"], false);
    let uri = format!("/api/users/{}", user["id"]);
    let sam = admin.login("sam").await;

    // Regular accounts can use the panel but not manage accounts, including their own role.
    assert_eq!(sam.get("/api/services").await.0, StatusCode::OK);
    let promote = json!({ "is_admin": true });
    assert_eq!(sam.get("/api/users").await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        sam.post("/api/users", account("eve")).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        sam.send(Method::PATCH, &uri, Some(promote.clone())).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(sam.delete("/api/users/1").await, StatusCode::FORBIDDEN);

    // A new role applies to sessions that are already open.
    let (status, _) = admin.send(Method::PATCH, &uri, Some(promote)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(sam.get("/api/users").await.0, StatusCode::OK);
}

#[sqlx::test]
async fn activity_is_logged(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let (_, member) = admin.post("/api/users", account("member")).await;
    let uri = format!("/api/users/{}", member["id"]);
    // What fails isn't logged.
    admin.post("/api/users", account("member")).await;
    admin
        .send(Method::PATCH, &uri, Some(json!({ "is_admin": true })))
        .await;
    let node = admin.get("/api/nodes").await.1[0]["id"].clone();
    let ports = json!({ "ports": "80" });
    admin
        .post(&format!("/api/nodes/{node}/allocations"), ports)
        .await;
    let member = admin.login("member").await;
    assert_eq!(
        member
            .delete(&format!("/api/nodes/{node}/allocations/80"))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);

    let (_, page) = admin.get("/api/activity").await;
    let entries: Vec<_> = page["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let text = |name: &str| entry[name].as_str().unwrap().to_owned();
            format!("{} {} {}", text("username"), text("action"), text("target"))
        })
        .collect();
    assert_eq!(
        entries,
        [
            "admin Removed account member",
            "member Removed port 80 on This server",
            "member Logged in ",
            "admin Added ports 80 on This server",
            "admin Made admin member",
            "admin Added account member",
            "admin Set up the panel ",
        ]
    );
    assert_eq!(page["has_more"], false);

    // Long lists come in pages, and old entries disappear.
    sqlx::query(
        "INSERT INTO activity (at, action, target)
         SELECT now() - interval '89 days', 'Test', n::text FROM generate_series(1, 60) n
         UNION ALL SELECT now() - interval '91 days', 'Old', ''",
    )
    .execute(&db)
    .await
    .unwrap();
    admin.login("admin").await;
    let (_, first) = admin.get("/api/activity").await;
    assert_eq!(first["has_more"], true);
    let last = &first["entries"][49]["id"];
    let (_, second) = admin.get(&format!("/api/activity?before={last}")).await;
    assert_eq!(second["entries"].as_array().unwrap().len(), 18);
    assert!(!second.to_string().contains("Old"));
}

#[sqlx::test]
async fn api_keys_manage_services_but_not_accounts(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let make = async |name: &str, read_only: bool| {
        let new = json!({ "name": name, "read_only": read_only });
        let (status, body) = admin.post("/api/keys", new).await;
        assert_eq!(status, StatusCode::CREATED);
        Client {
            api: admin.api.clone(),
            token: Some(body["key"].as_str().unwrap().into()),
        }
    };
    let (billing, monitor) = (make("Billing", false).await, make("Monitor", true).await);

    let ports = json!({ "ports": "80" });
    let uri = format!(
        "/api/nodes/{}/allocations",
        monitor.get("/api/nodes").await.1[0]["id"]
    );
    let (status, _) = monitor.post(&uri, ports.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(billing.post(&uri, ports).await.0, StatusCode::CREATED);
    let (_, page) = monitor.get("/api/activity").await;
    assert_eq!(page["entries"][0]["username"], "admin (API key Billing)");

    for (method, uri) in [
        (Method::GET, "/api/users"),
        (Method::POST, "/api/users"),
        (Method::PATCH, "/api/users/1"),
        (Method::DELETE, "/api/users/1"),
        (Method::GET, "/api/settings"),
        (Method::PUT, "/api/settings/smtp"),
        (Method::GET, "/api/keys"),
        (Method::POST, "/api/keys"),
        (Method::DELETE, "/api/keys/1"),
        (Method::PUT, "/api/account/password"),
        (Method::PUT, "/api/account/email"),
        (Method::POST, "/api/services/1/terminal"),
    ] {
        let (status, _) = billing.send(method.clone(), uri, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
    }

    // The key itself isn't stored, and it stops working once it's removed.
    let (_, keys) = admin.get("/api/keys").await;
    assert_ne!(keys[0]["last_used_at"], Value::Null);
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM api_keys LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(stored.len(), 32);
    let uri = format!("/api/keys/{}", keys[0]["id"]);
    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);
    assert_eq!(
        billing.get("/api/services").await.0,
        StatusCode::UNAUTHORIZED
    );

    // A key can't do more than its account.
    admin.post("/api/users", account("other")).await;
    sqlx::query("UPDATE api_keys SET user_id = (SELECT id FROM users WHERE username = 'other')")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(monitor.get("/api/services").await.0, StatusCode::OK);
    assert_eq!(monitor.get("/api/activity").await.0, StatusCode::FORBIDDEN);
    let other = admin.login("other").await;
    assert_eq!(other.get("/api/keys").await.0, StatusCode::FORBIDDEN);
}

#[sqlx::test]
async fn an_admin_always_remains(db: PgPool) {
    let first = Client::admin(db.clone()).await;
    let mut other = account("other");
    other["is_admin"] = json!(true);
    let (_, user) = first.post("/api/users", other).await;
    let second = first.login("other").await;
    let (_, me) = first.get("/api/session").await;

    let first_uri = format!("/api/users/{}", me["user"]["id"]);
    let second_uri = format!("/api/users/{}", user["id"]);
    let demote = json!({ "is_admin": false });
    let (status, _) = first.send(Method::PATCH, &first_uri, Some(demote)).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Two admins removing each other at once leaves one of them.
    tokio::join!(first.delete(&second_uri), second.delete(&first_uri));
    let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE is_admin")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(admins, 1);
}

#[sqlx::test]
async fn regular_accounts_cannot_change_panel_settings(db: PgPool) {
    let admin = Client::admin(db).await;
    admin.post("/api/users", account("sam")).await;
    let sam = admin.login("sam").await;
    assert_eq!(sam.get("/api/settings").await.0, StatusCode::FORBIDDEN);
    let (status, _) = sam.put("/api/settings/smtp", smtp(25)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = sam
        .put("/api/settings/signup", json!({ "enabled": true }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[sqlx::test]
async fn signup_is_closed_until_an_admin_opens_it(db: PgPool) {
    let admin = Client::admin(db).await;
    let (status, _) = admin.post("/api/signup", account("sam")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let open = json!({ "enabled": true });
    let (status, _) = admin.put("/api/settings/signup", open).await;
    assert_eq!(status, StatusCode::CONFLICT, "needs email first");

    let _mail = open_signup(&admin).await;
    let (_, session) = admin.get("/api/session").await;
    assert_eq!(session["signup_enabled"], true);
}

#[sqlx::test]
async fn signing_up_requires_a_confirmed_email(db: PgPool) {
    let admin = Client::admin(db).await;
    let mut mail = open_signup(&admin).await;

    // Asking to be an admin is ignored.
    let mut new = account("sam");
    new["is_admin"] = json!(true);
    let (_, body) = admin.post("/api/signup", new).await;
    let sam = Client {
        api: admin.api.clone(),
        token: Some(body["token"].as_str().unwrap().into()),
    };
    let message = mail.recv().await.unwrap();
    assert!(message.contains("To: sam@example.com"));

    let (status, body) = sam.get("/api/services").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "confirm_email");
    let (status, _) = sam
        .post("/api/account/confirmation", json!({ "code": "nope" }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = sam
        .post("/api/account/confirmation", code_in(&message))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(sam.get("/api/services").await.0, StatusCode::OK);
    assert_eq!(sam.get("/api/users").await.0, StatusCode::FORBIDDEN);
    let (_, session) = sam.get("/api/session").await;
    assert_eq!(session["user"]["email_confirmed"], true);
    assert_eq!(session["user"]["is_admin"], false);
}

#[sqlx::test]
async fn confirmation_codes_are_limited(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let mut mail = open_signup(&admin).await;
    let sam = admin.sign_up("sam").await;
    let first = code_in(&mail.recv().await.unwrap());

    let (status, _) = sam.post("/api/account/confirmation/send", json!({})).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

    // After five wrong guesses even the right code stops working.
    for _ in 0..5 {
        sam.post("/api/account/confirmation", json!({ "code": "x" }))
            .await;
    }
    let (status, _) = sam.post("/api/account/confirmation", first).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let rewind = "UPDATE email_codes SET sent_at = now() - interval '2 minutes'";
    sqlx::query(rewind).execute(&db).await.unwrap();
    let (status, _) = sam.post("/api/account/confirmation/send", json!({})).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let second = code_in(&mail.recv().await.unwrap());
    sqlx::query("UPDATE email_codes SET expires_at = now()")
        .execute(&db)
        .await
        .unwrap();
    let (status, _) = sam.post("/api/account/confirmation", second).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "expired");
}

#[sqlx::test]
async fn signup_survives_a_broken_mail_server(db: PgPool) {
    let admin = Client::admin(db).await;
    let _mail = open_signup(&admin).await;
    // Nothing listens on port 1.
    admin.put("/api/settings/smtp", smtp(1)).await;
    let sam = admin.sign_up("sam").await;
    let (_, body) = sam.get("/api/account/confirmation").await;
    assert_eq!(
        body,
        json!({ "email": "sam@example.com", "code_sent": false })
    );

    // Once it's fixed, the code can be sent without waiting.
    let mut mail = open_signup(&admin).await;
    let (status, _) = sam.post("/api/account/confirmation/send", json!({})).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    code_in(&mail.recv().await.unwrap());
}

#[sqlx::test]
async fn a_new_email_only_counts_once_confirmed(db: PgPool) {
    let admin = Client::admin(db).await;
    let mut mail = open_signup(&admin).await;
    let change =
        |email: &str, password: &str| json!({ "email": email, "current_password": password });

    let (status, _) = admin
        .put("/api/account/email", change("new@example.com", "wrong"))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = admin
        .put("/api/account/email", change("New@Example.com", PASSWORD))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let message = mail.recv().await.unwrap();
    assert!(message.contains("To: new@example.com"));

    let (_, session) = admin.get("/api/session").await;
    assert_eq!(session["user"]["email"], "admin@example.com");
    admin
        .post("/api/account/confirmation", code_in(&message))
        .await;
    let (_, session) = admin.get("/api/session").await;
    assert_eq!(session["user"]["email"], "new@example.com");
    assert_eq!(session["user"]["email_confirmed"], true);
}

#[sqlx::test]
async fn the_mail_password_stays_private(db: PgPool) {
    let admin = Client::admin(db).await;
    let mut server = smtp(587);
    server["username"] = json!("panel");
    server["password"] = json!("mail-secret");
    admin.put("/api/settings/smtp", server.clone()).await;
    let (_, settings) = admin.get("/api/settings").await;
    assert_eq!(settings["smtp"]["has_password"], true);
    assert!(!settings.to_string().contains("mail-secret"));

    // It can be kept for the same server, but not sent to a different one.
    server["password"] = json!("");
    let (status, _) = admin.put("/api/settings/smtp", server.clone()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    server["host"] = json!("evil.example.com");
    let (status, _) = admin.put("/api/settings/smtp", server).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test]
async fn profile_and_password_can_be_changed(db: PgPool) {
    let admin = Client::admin(db).await;
    let other = admin.login("admin").await;

    let profile = json!({ "first_name": " Ada ", "last_name": "Lovelace" });
    let (status, _) = admin.put("/api/account/profile", profile).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, session) = admin.get("/api/session").await;
    assert_eq!(session["user"]["first_name"], "Ada");

    let change = |current: &str| json!({ "current_password": current, "new_password": "another long password" });
    let (status, _) = admin.put("/api/account/password", change("wrong")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = admin.put("/api/account/password", change(PASSWORD)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // This session continues, the others end and the old password stops working.
    assert_eq!(admin.get("/api/services").await.0, StatusCode::OK);
    assert_eq!(other.get("/api/services").await.0, StatusCode::UNAUTHORIZED);
    let (status, _) = admin.post("/api/login", account("admin")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = false)]
async fn accounts_from_the_first_version_keep_working(db: PgPool) {
    let migrations = sqlx::migrate!();
    migrations.run_to(1, &db).await.unwrap();
    sqlx::query("INSERT INTO users (username, password_hash, is_admin) VALUES ('old', 'x', true)")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO apps (name, image, port) VALUES ('web', 'nginx', 80)")
        .execute(&db)
        .await
        .unwrap();
    let client = Client::new(db.clone()).await;
    let (_, session) = client.get("/api/session").await;
    assert_eq!(session["setup_required"], false);
    let container: String = sqlx::query_scalar("SELECT container FROM services WHERE name = 'web'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(container.starts_with("voltadactyl-web-"));
    let blocked: bool = sqlx::query_scalar("SELECT must_confirm_email FROM users")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!blocked);
}

#[sqlx::test]
async fn members_only_do_what_they_may(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let (_, account_of_sam) = admin.post("/api/users", account("sam")).await;
    let sam = admin.login("sam").await;
    sqlx::query(
        "INSERT INTO services (name, image, port, container, node_id)
         SELECT name, 'nginx', 80, name, id
         FROM (SELECT id FROM nodes) nodes, unnest(ARRAY['web', 'secret']) name",
    )
    .execute(&db)
    .await
    .unwrap();
    let members = "/api/services/1/members";
    for (wrong, expected) in [
        (("nobody", "power"), StatusCode::UNPROCESSABLE_ENTITY),
        (("sam", "everything"), StatusCode::UNPROCESSABLE_ENTITY),
        (("admin", "power"), StatusCode::CONFLICT),
    ] {
        let new = json!({ "username": wrong.0, "permissions": [wrong.1] });
        assert_eq!(admin.put(members, new).await.0, expected, "{wrong:?}");
    }
    let new = json!({ "username": "SAM@example.com", "permissions": ["schedules", "activity"] });
    let (status, body) = admin.put(members, new).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

    let (_, services) = sam.get("/api/services").await;
    assert_eq!(services.as_array().unwrap().len(), 1);
    assert_eq!(services[0]["name"], "web");
    let (status, service) = sam.get("/api/services/1").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(service["permissions"], json!(["schedules", "activity"]));
    assert_eq!(service["variables"], Value::Null);
    assert_eq!(service["connection"], json!([]));

    for (path, expected) in [
        ("1/schedules", StatusCode::OK),
        ("1/activity", StatusCode::OK),
        ("1/logs", StatusCode::FORBIDDEN),
        ("1/files", StatusCode::FORBIDDEN),
        ("1/files/content?path=/data/x", StatusCode::FORBIDDEN),
        ("1/backups", StatusCode::FORBIDDEN),
        ("1/backups/1", StatusCode::FORBIDDEN),
        ("1/databases", StatusCode::FORBIDDEN),
        ("1/software", StatusCode::FORBIDDEN),
        ("1/members", StatusCode::FORBIDDEN),
        ("2", StatusCode::FORBIDDEN),
        ("2/schedules", StatusCode::FORBIDDEN),
        ("x/schedules", StatusCode::FORBIDDEN),
    ] {
        let (status, _) = sam.get(&format!("/api/services/{path}")).await;
        assert_eq!(status, expected, "{path}");
    }
    for path in [
        "start", "stop", "command", "terminal", "deploy", "suspend", "backups",
    ] {
        let uri = format!("/api/services/1/{path}");
        let (status, _) = sam.post(&uri, json!({ "command": "x" })).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
    assert_eq!(sam.delete("/api/services/1").await, StatusCode::FORBIDDEN);

    // A schedule can't do more than they can do themselves.
    let stop = json!({ "cron": "0 4 * * *", "action": "stop" });
    let schedules = "/api/services/1/schedules";
    let (status, _) = sam.post(schedules, stop.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let new = json!({ "username": "sam", "permissions": ["schedules", "power", "activity"] });
    admin.put(members, new).await;
    assert_eq!(sam.post(schedules, stop).await.0, StatusCode::CREATED);
    let steps = json!([{ "action": "stop" }, { "action": "backup" }]);
    let more = json!({ "cron": "0 4 * * *", "steps": steps });
    assert_eq!(
        sam.post(schedules, more.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    let one = "/api/services/1/schedules/1";
    assert_eq!(sam.put(one, more).await.0, StatusCode::FORBIDDEN);
    let (_, list) = admin.get(members).await;
    assert_eq!(
        list[0]["permissions"],
        json!(["power", "schedules", "activity"])
    );

    // The activity only has what's about this service.
    let (_, page) = sam.get("/api/services/1/activity").await;
    let entries = page["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3, "{page}");
    assert_eq!(entries[0]["username"], "sam");

    // Nothing remains once they're removed.
    let one = format!("{members}/{}", account_of_sam["id"]);
    assert_eq!(admin.delete(&one).await, StatusCode::NO_CONTENT);
    assert_eq!(sam.get("/api/services/1").await.0, StatusCode::FORBIDDEN);
    assert_eq!(sam.get("/api/services").await.1, json!([]));
}

/// Serves something on a free port, and returns its address.
async fn site(routes: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    address
}

/// Waits until the panel is done with a service's files, and returns what went wrong.
async fn wait_for_files(client: &Client, files: &str) -> Value {
    for _ in 0..300 {
        let (_, task) = client.get(&format!("{files}/task")).await;
        if task["is_done"] == true {
            return task["error"].clone();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the work on the files doesn't end");
}

#[sqlx::test]
async fn archives_links_and_searches_work(db: PgPool) {
    let mut state = AppState::new(db.clone()).await.unwrap();
    let named = [("content-disposition", "attachment; filename=\"my mod.jar\"")];
    let routes = Router::new()
        .route("/named", get(move || async move { (named, JAR) }))
        .route("/a%20file.txt", get(|| async { "from the internet" }));
    let web = site(routes).await;
    state.sites = Arc::new(Sites {
        allow_private: true,
        ..Sites::default()
    });
    let admin = Client::with(&state).set_up().await;
    let new = json!({ "name": "archives", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let id = &created["id"];
    let uri = format!("/api/services/{id}");
    let files = format!("{uri}/files");
    wait_until_ready(&admin, &uri).await;
    assert_eq!(admin.get(&format!("{files}/task")).await.1, Value::Null);

    let write = async |path: &str, text: &str| {
        let new = json!({ "path": path, "text": text });
        let (status, body) = admin.put(&format!("{files}/text"), new).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    };
    let make = json!({ "path": "/data/My world" });
    admin.post(&format!("{files}/folder"), make).await;
    write("/data/My world/level.txt", "one\nThe C:\\new Seed is 42\n").await;
    write("/data/-r $(id).txt", "dash").await;

    let zip = async |names: Value, name: &str| {
        let new = json!({ "folder": "/data", "names": names, "name": name });
        admin.post(&format!("{files}/zip"), new).await.0
    };
    let names = json!(["My world", "-r $(id).txt"]);
    assert_eq!(zip(names.clone(), "backup").await, StatusCode::ACCEPTED);
    assert_eq!(wait_for_files(&admin, &files).await, Value::Null);
    assert_eq!(zip(names, "backup.zip").await, StatusCode::CONFLICT);
    for (names, name) in [
        (json!([]), "a"),
        (json!(["../etc"]), "a"),
        (json!([".."]), "a"),
        (json!(["My world"]), "../a"),
    ] {
        assert_eq!(zip(names, name).await, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(zip(json!(["gone"]), "b").await, StatusCode::ACCEPTED);
    assert!(wait_for_files(&admin, &files).await.is_string());

    let unzip = async |path: &str, to: &str| {
        let new = json!({ "path": path, "to": to });
        admin.post(&format!("{files}/unzip"), new).await.0
    };
    let status = unzip("/data/backup.zip", "/data/copy/here").await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(wait_for_files(&admin, &files).await, Value::Null);
    let seen = "cd /data/copy/here; cat './-r $(id).txt'; stat -c ' %u' 'My world/level.txt'; ls -A /data | grep -c '\\.zip'";
    assert_eq!(run_in(&db, id, seen).await, "dash 999\n1\n");
    // Replaces what's there.
    write("/data/copy/here/My world/level.txt", "changed").await;
    unzip("/data/backup.zip", "/data/copy/here").await;
    assert_eq!(wait_for_files(&admin, &files).await, Value::Null);
    let seen = "tail -n 1 '/data/copy/here/My world/level.txt'; cd /data; tar czf copy.tar.gz -C copy here; chown 999 copy.tar.gz";
    assert_eq!(run_in(&db, id, seen).await, "The C:\\new Seed is 42\n");
    unzip("/data/copy.tar.gz", "/data/other").await;
    assert_eq!(wait_for_files(&admin, &files).await, Value::Null);
    assert_eq!(
        run_in(&db, id, "ls /data/other/here").await.lines().count(),
        2
    );
    let status = unzip("/data/copy/here/My world/level.txt", "/data").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    write("/data/broken.zip", "not a zip").await;
    unzip("/data/broken.zip", "/data").await;
    assert!(wait_for_files(&admin, &files).await.is_string());

    // Text is found without looking at capitals, and is never a pattern or an option.
    let search = async |text: &str| {
        let query = format!("{files}/search?path=/data&text={text}");
        admin.get(&query).await
    };
    let (status, found) = search("c%3A%5Cnew%20SEED").await;
    assert_eq!(status, StatusCode::OK, "{found}");
    let found = found.as_array().unwrap();
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.contains(&json!({
        "path": "/data/My world/level.txt", "kind": "file",
        "line": 2, "text": "The C:\\new Seed is 42",
    })));
    let (_, found) = search("my%20WORLD").await;
    let expected =
        json!({ "path": "/data/My world", "kind": "folder", "line": null, "text": null });
    assert!(found.as_array().unwrap().contains(&expected), "{found}");
    assert_eq!(search("-r%20%24").await.1.as_array().unwrap().len(), 3);
    assert_eq!(search("s..d").await.1, json!([]));
    assert_eq!(search("a").await.0, StatusCode::UNPROCESSABLE_ENTITY);

    let fetch = async |client: &Client, url: &str, name: &str| {
        let new = json!({ "url": url, "folder": "/data", "name": name });
        client.post(&format!("{files}/fetch"), new).await.0
    };
    for (path, name) in [("named", ""), ("a%20file.txt", ""), ("named", "own.jar")] {
        let status = fetch(&admin, &format!("{web}/{path}"), name).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{path}");
        assert_eq!(wait_for_files(&admin, &files).await, Value::Null);
    }
    let seen = "cd /data; cat 'a file.txt'; cmp 'my mod.jar' own.jar && echo ' same'";
    assert_eq!(run_in(&db, id, seen).await, "from the internet same\n");
    let named = format!("{web}/named");
    assert_eq!(fetch(&admin, &named, "").await, StatusCode::CONFLICT);
    let missing = format!("{web}/missing");
    assert_eq!(fetch(&admin, &missing, "").await, StatusCode::BAD_GATEWAY);
    // Outside of tests, what's on the panel's own network can't be reached.
    let normal = Client::with(&AppState::new(db.clone()).await.unwrap())
        .login("admin")
        .await;
    for url in [
        named.as_str(),
        "http://localhost/",
        "file:///etc/passwd",
        "x",
    ] {
        let status = fetch(&normal, url, "new").await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{url}");
    }
    remove(&admin, &uri).await;
}

#[sqlx::test]
async fn usage_is_measured(db: PgPool) {
    let state = AppState::new(db.clone()).await.unwrap();
    let admin = Client::with(&state).set_up().await;
    let new = json!({ "name": "busy", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let id = &created["id"];
    let uri = format!("/api/services/{id}");
    wait_until_ready(&admin, &uri).await;
    let usage = async |range: &str| {
        let (status, usage) = admin.get(&format!("{uri}/usage?range={range}")).await;
        assert_eq!(status, StatusCode::OK, "{usage}");
        usage
    };

    let mut before = Before::new();
    measure_usage(&state, &mut before).await;
    // Docker only counts up, so once isn't enough.
    assert_eq!(usage("hour").await["points"], json!([]));
    let work = "timeout 2 sh -c 'while :; do :; done'";
    run_in(&db, id, work).await;
    measure_usage(&state, &mut before).await;
    let hour = usage("hour").await;
    let point = &hour["points"][0];
    assert!(point["cpu"].as_f64().unwrap() > 20.0, "{hour}");
    assert!(point["memory"].as_i64().unwrap() > 1 << 20, "{hour}");
    assert_eq!(point["players"], Value::Null);
    let last = hour["start"].as_i64().unwrap() + 60 * 59;
    assert!((0..=60).contains(&(last - point["at"].as_i64().unwrap())));

    // Longer times are put together.
    sqlx::query(
        "INSERT INTO usage (service_id, at, cpu, memory, received, sent, players)
         SELECT $1, date_bin('4 hours', now() - interval '3 days', 'epoch') + n * interval '1 minute',
                n * 10, 100, 0, 5, n
         FROM generate_series(1, 3) AS n",
    )
    .bind(id.as_i64())
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(usage("day").await["points"].as_array().unwrap().len(), 1);
    let expected = |range: &Value| {
        let first = &range["points"][0];
        assert_eq!(range["points"].as_array().unwrap().len(), 2, "{range}");
        assert_eq!(first["cpu"], 20.0);
        assert_eq!(first["players"], 3);
    };
    expected(&usage("month").await);
    // The first round also replaces old ones with averages.
    let watch = tokio::spawn(watch_usage(state));
    for _ in 0..100 {
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM usage WHERE is_average")
            .fetch_one(&db)
            .await
            .unwrap();
        if left == 1 {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    watch.abort();
    expected(&usage("month").await);
    let all: i64 = sqlx::query_scalar("SELECT count(*) FROM usage")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(all, 2);

    let (status, _) = admin.get(&format!("{uri}/usage?range=year")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    remove(&admin, &uri).await;
}

/// Stands in for Cloudflare, for a domain called example.com. Keeps its records here.
async fn cloudflare(records: Arc<std::sync::Mutex<Vec<Value>>>) -> Sites {
    let zones = get(|Query(asked): Query<Value>| async move {
        let zone = json!([{ "id": "zone" }]);
        let found = if asked["name"] == "example.com" {
            zone
        } else {
            json!([])
        };
        Json(json!({ "success": true, "result": found }))
    });
    let (list, add, gone) = (records.clone(), records.clone(), records.clone());
    let routes = get(move |Query(asked): Query<Value>| async move {
        let mut found = list.lock().unwrap().clone();
        found.retain(|one| one["name"] == asked["name.exact"]);
        Json(json!({ "success": true, "result": found }))
    })
    .post(
        move |headers: HeaderMap, Json(mut new): Json<Value>| async move {
            if headers["authorization"] != "Bearer good" {
                let errors = json!([{ "code": 10000, "message": "Authentication error" }]);
                let answer = json!({ "success": false, "errors": errors });
                return (StatusCode::FORBIDDEN, Json(answer));
            }
            let mut all = add.lock().unwrap();
            new["id"] = json!(format!("r{}", rand_id()));
            all.push(new.clone());
            (
                StatusCode::OK,
                Json(json!({ "success": true, "result": new })),
            )
        },
    );
    let one = axum::routing::delete(move |Path(id): Path<String>| async move {
        gone.lock().unwrap().retain(|one| one["id"] != id.as_str());
        Json(json!({ "success": true, "result": { "id": id } }))
    });
    let dns = get(|Query(asked): Query<Value>| async move {
        let data = match (
            asked["name"].as_str().unwrap(),
            asked["type"].as_str().unwrap(),
        ) {
            ("play.mine.net", "A") => {
                json!([{ "type": 5, "data": "x.net." }, { "type": 1, "data": "203.0.113.10" }])
            }
            ("_minecraft._tcp.play.mine.net", "SRV") => {
                json!([{ "type": 33, "data": "0 5 1000 play.mine.net." }])
            }
            _ => json!([]),
        };
        Json(json!({ "Status": 0, "Answer": data }))
    });
    let routes = Router::new()
        .route("/zones", zones)
        .route("/zones/zone/dns_records", routes)
        .route("/zones/zone/dns_records/{id}", one)
        .route("/dns", dns)
        .route("/trace", get(|| async { "fl=1\nip=203.0.113.10\nts=2\n" }));
    let address = site(routes).await;
    Sites {
        dns: format!("{address}/dns"),
        trace: format!("{address}/trace"),
        cloudflare: address,
        ..Sites::default()
    }
}

fn rand_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[sqlx::test]
async fn game_servers_get_an_address(db: PgPool) {
    let records = Arc::new(std::sync::Mutex::new(vec![
        json!({ "id": "theirs", "type": "A", "name": "taken.example.com", "content": "203.0.113.99", "comment": null }),
    ]));
    let mut state = AppState::new(db.clone()).await.unwrap();
    state.sites = Arc::new(cloudflare(records.clone()).await);
    let admin = Client::with(&state).set_up().await;
    let node: i64 = sqlx::query_scalar("SELECT id FROM nodes")
        .fetch_one(&db)
        .await
        .unwrap();
    let mut ids = Vec::new();
    for (name, template, port) in [
        ("smp", "minecraft", Some(25570)),
        ("taken", "terraria", Some(7777)),
        ("db", "postgres", None),
    ] {
        if let Some(port) = port {
            sqlx::query("INSERT INTO allocations (node_id, port) VALUES ($1, $2)")
                .bind(node)
                .bind(port)
                .execute(&db)
                .await
                .unwrap();
        }
        let insert =
            "INSERT INTO services (name, template, image, port, public_port, container, node_id)
                      VALUES ($1, $2, 'x', 1, $3, $1, $4) RETURNING id";
        let id: i64 = sqlx::query_scalar(insert)
            .bind(name)
            .bind(template)
            .bind(port)
            .bind(node)
            .fetch_one(&db)
            .await
            .unwrap();
        ids.push(id);
    }
    let names = || {
        let records = records.lock().unwrap();
        let name = |one: &Value| format!("{} {}", one["type"], one["name"]).replace('"', "");
        let mut names: Vec<_> = records.iter().map(name).collect();
        names.sort();
        names
    };
    let wait_for_names = async |expected: &[&str]| {
        for _ in 0..100 {
            if names() == expected {
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
        panic!("expected {expected:?}, but there is {:?}", names());
    };

    let add = async |domain: &str, token: &str| {
        let new = json!({ "domain": domain, "token": token, "server_ip": "203.0.113.10", "for_existing": true });
        admin.post("/api/domains", new).await
    };
    for (domain, token) in [("other.org", "good"), ("example.com", "bad"), ("x", "good")] {
        let (status, body) = add(domain, token).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    let (status, body) = add("example.com", "good").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let ours = [
        "A smp.example.com",
        "A taken.example.com",
        "SRV _minecraft._tcp.smp.example.com",
    ];
    wait_for_names(&ours).await;
    let saved: String = sqlx::query_scalar("SELECT token FROM domains")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!saved.contains("good"), "the token isn't encrypted");
    let (_, list) = admin.get("/api/domains").await;
    assert_eq!(list["own_address"], "203.0.113.10");
    assert_eq!(list["domains"][0]["services"], 2);
    assert_eq!(list["domains"][0]["token"], Value::Null);

    let uri = |id: i64| format!("/api/services/{id}");
    let (_, smp) = admin.get(&uri(ids[0])).await;
    assert_eq!(smp["join"], "smp.example.com");
    let (_, terraria) = admin.get(&uri(ids[1])).await;
    assert_eq!(terraria["join"], "taken.example.com:7777");
    let address = async |id: i64| admin.get(&format!("{}/address", uri(id))).await.1;
    assert_eq!(address(ids[0]).await["is_ready"], true);
    // The record that was already there stays the way it is.
    let taken = address(ids[1]).await;
    assert_eq!(taken["is_ready"], false);
    assert!(taken["problem"].as_str().unwrap().contains("didn't make"));
    assert_eq!(address(ids[2]).await, Value::Null);

    let set = async |id: i64, address: &str| {
        let uri = format!("{}/address", uri(id));
        admin.put(&uri, json!({ "address": address })).await.0
    };
    assert_eq!(
        set(ids[1], "example.com").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(set(ids[1], "smp.example.com").await, StatusCode::CONFLICT);
    assert_eq!(set(ids[2], "db.example.com").await, StatusCode::CONFLICT);
    assert_eq!(
        set(ids[1], "Terra.example.com").await,
        StatusCode::NO_CONTENT
    );
    let all = [
        ours[0],
        "A taken.example.com",
        "A terra.example.com",
        ours[2],
    ];
    wait_for_names(&all).await;

    // Another port only changes the record with the port.
    sqlx::query("INSERT INTO allocations (node_id, port) VALUES ($1, 25571)")
        .bind(node)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE services SET public_port = 25571 WHERE name = 'smp'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(address(ids[0]).await["is_ready"], false);
    let port = || {
        let records = records.lock().unwrap();
        let srv = records.iter().find(|one| one["type"] == "SRV").cloned();
        srv.unwrap_or_default()["data"]["port"].clone()
    };
    let watch = tokio::spawn(watch_dns(state.clone()));
    for _ in 0..100 {
        if port() == 25571 {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    watch.abort();
    assert_eq!(port(), 25571);
    wait_for_names(&all).await;

    // Someone else's domain needs records that they make themselves.
    assert_eq!(set(ids[0], "play.mine.net").await, StatusCode::NO_CONTENT);
    wait_for_names(&["A taken.example.com", "A terra.example.com"]).await;
    let own = address(ids[0]).await;
    assert_eq!(own["is_automatic"], false);
    assert_eq!(own["records"][0]["is_right"], true, "{own}");
    assert_eq!(own["records"][1]["value"], "0 5 25571 play.mine.net");
    assert_eq!(own["records"][1]["found"], "0 5 1000 play.mine.net");
    assert_eq!(own["is_ready"], false);

    // Removing a service or a domain also removes its records, but only the panel's own.
    sqlx::query("DELETE FROM services WHERE name = 'taken'")
        .execute(&db)
        .await
        .unwrap();
    let watch = tokio::spawn(watch_dns(state.clone()));
    wait_for_names(&["A taken.example.com"]).await;
    watch.abort();
    assert_eq!(
        set(ids[0], "again.example.com").await,
        StatusCode::NO_CONTENT
    );
    wait_for_names(&[
        "A again.example.com",
        "A taken.example.com",
        "SRV _minecraft._tcp.again.example.com",
    ])
    .await;
    let domain = &list["domains"][0]["id"];
    let status = admin.delete(&format!("/api/domains/{domain}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(names(), ["A taken.example.com"]);
    assert_eq!(admin.get(&uri(ids[0])).await.1["join"], Value::Null);
}

#[sqlx::test]
async fn a_captcha_guards_login_and_sign_up(db: PgPool) {
    let mut state = AppState::new(db).await.unwrap();
    let verify = post(|Form(form): Form<Value>| async move {
        let error = match (form["secret"].as_str(), form["response"].as_str()) {
            (Some("right"), Some("good")) => return Json(json!({ "success": true })),
            (Some("right"), _) => "invalid-input-response",
            _ => "invalid-input-secret",
        };
        Json(json!({ "success": false, "error-codes": [error] }))
    });
    let address = site(Router::new().route("/", verify)).await;
    state.sites = Arc::new(Sites {
        captcha: [("turnstile".to_owned(), address)].into(),
        ..Sites::default()
    });
    let admin = Client::with(&state).set_up().await;
    assert_eq!(admin.get("/api/session").await.1["captcha"], Value::Null);

    // Keys that don't work would lock everyone out.
    let uri = "/api/settings/captcha";
    let keys = |secret: &str, answer: &str| json!({ "provider": "turnstile", "site_key": "public", "secret": secret, "captcha": answer });
    for (secret, answer) in [("wrong", "good"), ("right", "bad"), ("right", "")] {
        let (status, _) = admin.put(uri, keys(secret, answer)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let (_, session) = admin.get("/api/session").await;
    assert_eq!(session["captcha"], Value::Null);
    let (status, body) = admin.put(uri, keys("right", "good")).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let visitor = Client::with(&state);
    let (_, session) = visitor.get("/api/session").await;
    let shown = json!({ "provider": "turnstile", "site_key": "public" });
    assert_eq!(session["captcha"], shown);

    let mut login = account("admin");
    let (status, _) = visitor.post("/api/login", login.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    login["captcha"] = json!("good");
    assert_eq!(visitor.post("/api/login", login).await.0, StatusCode::OK);

    let mut mail = open_signup(&admin).await;
    let mut new = account("visitor");
    let (status, _) = visitor.post("/api/signup", new.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    new["captcha"] = json!("good");
    let (status, _) = visitor.post("/api/signup", new).await;
    assert_eq!(status, StatusCode::CREATED);
    mail.close();

    let off = json!({ "provider": null });
    assert_eq!(admin.put(uri, off).await.0, StatusCode::NO_CONTENT);
    visitor.login("admin").await;
}

#[sqlx::test]
async fn the_logo_and_name_can_be_changed(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let (uri, logo) = ("/api/settings/logo", "/api/logo");
    assert_eq!(admin.get(logo).await.0, StatusCode::NOT_FOUND);
    for wrong in [b"<svg/>".to_vec(), vec![0x89; 600_000]] {
        let (status, _) = content(&admin, Method::PUT, uri, wrong).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let image = b"\x89PNG\r\n\x1a\nimage".to_vec();
    let (status, _) = content(&admin, Method::PUT, uri, image.clone()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let name = json!({ "name": " Blocky " });
    let (status, _) = admin.put("/api/settings/name", name).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Everyone can see them, because the login page has them too.
    let visitor = Client::new(db).await;
    let (_, session) = visitor.get("/api/session").await;
    assert_eq!(session["brand"]["name"], "Blocky");
    assert!(session["brand"]["logo"].is_string());
    let request = Request::builder().uri(logo).body(Body::empty()).unwrap();
    let response = visitor.api.clone().oneshot(request).await.unwrap();
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    let shown = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(shown, image);

    let (status, _) = visitor
        .put("/api/settings/name", json!({ "name": "x" }))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(admin.delete(uri).await, StatusCode::NO_CONTENT);
    assert_eq!(visitor.get(logo).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn people_choose_their_own_picture(db: PgPool) {
    let admin = Client::admin(db).await;
    admin.post("/api/users", account("sam")).await;
    let sam = admin.login("sam").await;
    let (_, session) = sam.get("/api/session").await;
    assert_eq!(session["user"]["picture"], Value::Null);
    let (id, own) = (&session["user"]["id"], "/api/account/picture");
    let picture = format!("/api/users/{id}/picture");
    assert_eq!(sam.get(&picture).await.0, StatusCode::NOT_FOUND);
    for wrong in [b"<svg/>".to_vec(), vec![0x89; 600_000]] {
        let (status, _) = content(&sam, Method::PUT, own, wrong).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    for text in ["one", "two"] {
        let image = [b"\x89PNG\r\n\x1a\n", text.as_bytes()].concat();
        let (status, _) = content(&sam, Method::PUT, own, image.clone()).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        for client in [&sam, &admin] {
            let (_, shown) = content(client, Method::GET, &picture, Vec::new()).await;
            assert_eq!(shown, image);
        }
    }
    let (_, users) = admin.get("/api/users").await;
    assert!(users[1]["picture"].is_string() && users[0]["picture"].is_null());

    // Members don't see who else is here.
    let (_, session) = admin.get("/api/session").await;
    let others = format!("/api/users/{}/picture", session["user"]["id"]);
    content(&admin, Method::PUT, own, b"\x89PNG\r\n\x1a\n".to_vec()).await;
    assert_eq!(sam.get(&others).await.0, StatusCode::NOT_FOUND);
    let visitor = Client {
        api: admin.api.clone(),
        token: None,
    };
    assert_eq!(visitor.get(&picture).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(sam.delete(own).await, StatusCode::NO_CONTENT);
    assert_eq!(admin.get(&picture).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn new_versions_are_found(db: PgPool) {
    let mut state = AppState::new(db.clone()).await.unwrap();
    let newest = Arc::new(std::sync::Mutex::new("v0.0.1"));
    let tag = newest.clone();
    let release = get(move || async move {
        Json(
            json!({ "tag_name": *tag.lock().unwrap(), "html_url": "https://x.test", "body": "New" }),
        )
    });
    let releases = site(Router::new().route("/latest", release)).await;
    state.sites = Arc::new(Sites {
        releases: format!("{releases}/latest"),
        ..Sites::default()
    });
    let admin = Client::with(&state).set_up().await;
    let (uri, look) = ("/api/update", "/api/update/check");
    let (_, status) = admin.get(uri).await;
    assert_eq!(status["version"], env!("CARGO_PKG_VERSION"));
    for (tag, expected) in [
        ("v0.0.1", StatusCode::NO_CONTENT),
        ("nightly", StatusCode::BAD_GATEWAY),
    ] {
        *newest.lock().unwrap() = tag;
        assert_eq!(admin.post(look, json!({})).await.0, expected, "{tag}");
        assert_eq!(admin.get(uri).await.1["new"], Value::Null, "{tag}");
        assert_eq!(admin.post(uri, json!({})).await.0, StatusCode::CONFLICT);
    }
    *newest.lock().unwrap() = "v99.0.0";
    admin.post(look, json!({})).await;
    let (_, status) = admin.get(uri).await;
    assert_eq!(status["new"]["version"], "99.0.0");
    // The tests don't run in a container of their own.
    if status["problem"].is_string() {
        let (status, _) = admin.post(uri, json!({})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    admin.post("/api/users", account("sam")).await;
    let sam = admin.login("sam").await;
    assert_eq!(sam.get(uri).await.0, StatusCode::FORBIDDEN);
    assert_eq!(sam.post(uri, json!({})).await.0, StatusCode::FORBIDDEN);
}

/// Something with a health check in place of the panel, because building that takes minutes.
#[sqlx::test]
async fn updates_replace_the_panel_or_are_undone(db: PgPool) {
    AppState::new(db.clone()).await.unwrap();
    let name = format!("volta-update-{}", std::process::id());
    let build = |tag: &str, command: &str| {
        shell(&format!(
            "printf '%s\\n' 'FROM valkey/valkey:9-alpine' 'ENV KIND={tag}' 'ENTRYPOINT []' \
             'HEALTHCHECK --interval=1s CMD test -e /tmp/ok' 'CMD {command}' \
             | docker build -q -t {name}:{tag} -"
        ));
    };
    build("old", "touch /tmp/ok; sleep 1000");
    build("good", "touch /tmp/ok; sleep 1001");
    build("bad", "echo it is broken; exit 3");
    let inspect = |what: &str| shell(&format!("docker inspect -f '{what}' {name}"));
    shell(&format!(
        "docker tag {name}:old {name}:latest; docker network create {name}-a; \
         docker network create {name}-b; \
         docker create --init --name {name} --network {name}-a --network-alias panel -e MINE=yes \
         -v {name}:/data --label com.example=1 --restart unless-stopped {name}:latest; \
         docker network connect --alias other {name}-b {name}; docker start {name}"
    ));
    let options = db.connect_options();
    let docker = bollard::Docker::connect_with_local_defaults().unwrap();
    let database = options.get_database().unwrap().to_owned();
    let replace = async |tag: &str| {
        let id = inspect("{{.Id}}");
        let image = format!("{name}:{tag}");
        let work = voltadactyl::updates::replace(&docker, &options, id.trim(), &image);
        timeout(Duration::from_secs(60), work).await.unwrap()
    };
    // Postgres can't copy a database that's in use.
    db.close().await;

    let error = replace("bad").await.unwrap_err();
    assert!(error.contains("it is broken"), "{error}");
    let looks = "{{.Config.Image}} {{.State.Running}} {{.HostConfig.RestartPolicy.Name}} \
                 {{index .Config.Labels \"com.example\"}} {{json .Config.Env}} \
                 {{range $name, $net := .NetworkSettings.Networks}}{{$name}} {{$net.Aliases}} {{end}}\
                 {{range .Mounts}}{{.Name}}{{end}}";
    let before = inspect(looks);
    assert!(
        before.contains("true") && before.contains("KIND=old"),
        "{before}"
    );
    let db = PgPool::connect_with((*options).clone()).await.unwrap();
    let said: String = sqlx::query_scalar("SELECT update_error FROM settings")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(said.contains("the old one is back"), "{said}");
    db.close().await;

    replace("good").await.unwrap();
    let after = inspect(looks);
    // Docker adds the short id to the names of a container.
    assert_eq!(after, before.replace("KIND=old", "KIND=good"));
    let id = |image: &str| {
        shell(&format!(
            "docker image inspect -f '{{{{.Id}}}}' {name}:{image}"
        ))
    };
    assert_eq!(id("latest"), id("good"));
    let db = PgPool::connect_with((*options).clone()).await.unwrap();
    let old: String = sqlx::query_scalar("SELECT old_image FROM settings")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(old, id("old").trim());
    shell(&format!(
        "docker rm -fv {name}; docker volume rm {name}; docker network rm {name}-a {name}-b; \
         docker rmi -f {name}:old {name}:good {name}:bad {name}:latest"
    ));
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE \"before_update_{database}\""
    )))
    .execute(&db)
    .await
    .unwrap();
}

const JAR: &[u8] = b"PK\x03\x04 a jar";

/// A small Modrinth and SpigotMC. "plugin" needs "library", and "broken" has another hash.
async fn registries() -> Sites {
    let hash: String = Sha512::digest(JAR)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let address = Arc::new(std::sync::OnceLock::<String>::new());
    let base = address.clone();
    let project = get(|Path(id): Path<String>| async move {
        Json(json!({ "id": id, "title": format!("The {id}") }))
    });
    let versions = get(
        move |Path(id): Path<String>, Query(asked): Query<Value>| async move {
            let is_pack = id == "pack";
            if !is_pack && asked["game_versions"] != "[\"1.21.4\"]" {
                return Json(json!([]));
            }
            let needs = json!([{ "project_id": "library", "dependency_type": "required" },
                               { "project_id": "other", "dependency_type": "optional" }]);
            let version = |number: &str, kind: &str| {
                json!({
                    "id": format!("{id}-{number}"), "project_id": id, "version_number": number,
                    "version_type": kind, "game_versions": ["1.21.4"],
                    "loaders": [if is_pack { "fabric" } else { "paper" }],
                    "dependencies": if id == "plugin" { needs.clone() } else { json!([]) },
                    "files": [{
                        "url": format!("{}/file", base.get().unwrap()), "primary": true,
                        "filename": format!("{id}-{number}.jar"),
                        "hashes": { "sha512": if id == "broken" { "00" } else { &hash } },
                    }],
                })
            };
            Json(json!([
                version("2.0-beta", "beta"),
                version("1.0", "release")
            ]))
        },
    );
    let search = get(|Query(asked): Query<Value>| async move {
        let hit = json!({
            "project_id": "plugin", "slug": "plugin", "title": asked["facets"],
            "description": "", "author": "sam", "icon_url": "", "downloads": 5,
            "project_type": "plugin",
        });
        Json(json!({ "hits": [hit], "total_hits": 21 }))
    });
    let resource = get(|| async {
        Json(
            json!({ "id": 9, "name": "My: Plugin / 2", "file": { "type": ".jar" },
                     "version": { "id": 3 } }),
        )
    });
    let routes = Router::new()
        .route("/v2/search", search)
        .route("/v2/project/{id}", project)
        .route("/v2/project/{id}/version", versions)
        .route("/v2/resources/9", resource)
        .route("/v2/resources/9/download", get(|| async { JAR }))
        .route("/file", get(|| async { JAR }));
    let found = site(routes).await;
    address.set(found.clone()).unwrap();
    Sites {
        modrinth: found.clone(),
        spiget: found,
        ..Sites::default()
    }
}

/// Turns every service into one from another template, without changing its container.
async fn pretend(db: &PgPool, template: &str, env: &Value) {
    // Without this, the panel encrypts everything when it starts, like after an update.
    sqlx::raw_sql(
        "UPDATE settings SET secret_check = NULL;
         UPDATE ssh_key SET private_key = '';
         UPDATE sftp_key SET private_key = ''",
    )
    .execute(db)
    .await
    .unwrap();
    sqlx::query("UPDATE services SET template = $1, env = $2")
        .bind(template)
        .bind(env.to_string())
        .execute(db)
        .await
        .unwrap();
    AppState::new(db.clone()).await.unwrap();
}

#[sqlx::test]
async fn plugins_and_modpacks_can_be_installed(db: PgPool) {
    let mut state = AppState::new(db.clone()).await.unwrap();
    state.sites = Arc::new(registries().await);
    let admin = Client::with(&state).set_up().await;
    let new = json!({ "name": "game", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let uri = format!("/api/services/{}", created["id"]);
    wait_until_ready(&admin, &uri).await;
    let software = format!("{uri}/software");
    assert_eq!(admin.get(&software).await.0, StatusCode::CONFLICT);
    // Both keep their files in /data, and this one starts without a download.
    let env = json!({ "TYPE": "PAPER", "VERSION": "1.21.4" });
    pretend(&db, "minecraft", &env).await;

    let search = format!("{software}/search?source=modrinth&query=x");
    let (_, found) = admin.get(&search).await;
    assert_eq!(found["has_more"], true);
    // The stub answers with what it was asked.
    let asked = found["results"][0]["name"].as_str().unwrap();
    for part in ["project_type:plugin", "categories:paper", "versions:1.21.4"] {
        assert!(asked.contains(part), "{asked}");
    }

    let addons = format!("{software}/addons");
    let install = async |source: &str, project: &str| {
        let chosen = json!({ "source": source, "project": project });
        admin.post(&addons, chosen).await.0
    };
    assert_eq!(install("modrinth", "plugin").await, StatusCode::CREATED);
    assert_eq!(install("spigot", "9").await, StatusCode::CREATED);
    assert_eq!(install("modrinth", "broken").await, StatusCode::BAD_GATEWAY);
    assert_eq!(install("modrinth", "../x").await, StatusCode::NOT_FOUND);
    // Again is fine, and only replaces it.
    assert_eq!(install("modrinth", "plugin").await, StatusCode::CREATED);
    let installed = async || {
        let (_, body) = admin.get(&software).await;
        let list = body["installed"].as_array().unwrap().clone();
        list.iter()
            .map(|one| one["file"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let files = installed().await;
    assert_eq!(
        files,
        ["My-Plugin-2.jar", "library-1.0.jar", "plugin-1.0.jar"]
    );
    let gone = format!("{addons}?file=plugin-1.0.jar");
    assert_eq!(admin.delete(&gone).await, StatusCode::NO_CONTENT);
    let outside = format!("{addons}?file=../dump.rdb");
    assert_eq!(admin.delete(&outside).await, StatusCode::CONFLICT);
    assert_eq!(installed().await.len(), 2);

    let pack = json!({ "project": "pack" });
    let (status, body) = admin.post(&format!("{software}/modpack"), pack).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    wait_for(&admin, &uri, "running").await;
    let (_, body) = admin.get(&software).await;
    assert_eq!(body["modpack"], "The pack 1.0");
    assert_eq!(body["kind"], "mod");
    let container = "SELECT container FROM services";
    let container: String = sqlx::query_scalar(container).fetch_one(&db).await.unwrap();
    let env = shell(&format!(
        "docker inspect -f '{{{{.Config.Env}}}}' {container}"
    ));
    assert!(env.contains("MODRINTH_VERSION=pack-1.0"), "{env}");

    let plain = json!({ "type": "PURPUR", "version": "1.21.4" });
    let (status, body) = admin.put(&software, plain).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let (_, body) = admin.get(&software).await;
    assert_eq!(body["modpack"], Value::Null);
    assert_eq!(body["current"]["type"], "PURPUR");
    remove(&admin, &uri).await;
}

#[sqlx::test]
async fn minecraft_settings_can_be_changed(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let new = json!({ "name": "game", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let uri = format!("/api/services/{}", created["id"]);
    wait_until_ready(&admin, &uri).await;
    let settings = format!("{uri}/properties");
    assert_eq!(admin.get(&settings).await.0, StatusCode::CONFLICT);
    pretend(&db, "minecraft", &json!({ "TYPE": "PAPER" })).await;
    let (_, service) = admin.get(&uri).await;
    assert_eq!(service["has_properties"], true);
    assert_eq!(admin.get(&settings).await.0, StatusCode::NOT_FOUND);

    let container = "SELECT container FROM services";
    let container: String = sqlx::query_scalar(container).fetch_one(&db).await.unwrap();
    let file = "#Mine\\npvp=true\\nmotd=Hello\\nrcon.password=x\\n";
    shell(&format!(
        "docker exec {container} sh -c 'printf \"{file}\" > /data/server.properties'"
    ));
    let (_, found) = admin.get(&settings).await;
    assert_eq!(found[0]["value"], "Hello");
    assert_eq!(found[1]["kind"], "switch");
    assert_eq!(found.as_array().unwrap().len(), 2);
    let wrong = json!({ "rcon.password": "y" });
    let (status, _) = admin.put(&settings, wrong).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let new = json!({ "motd": "Hé", "pvp": "false" });
    let (status, body) = admin.put(&settings, new).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let file = shell(&format!(
        "docker exec {container} cat /data/server.properties"
    ));
    assert_eq!(file, "#Mine\npvp=false\nmotd=H\\u00e9\nrcon.password=x");
    remove(&admin, &uri).await;
}

#[sqlx::test]
async fn minecraft_players_can_be_managed(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let new = json!({ "name": "game", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let uri = format!("/api/services/{}", created["id"]);
    wait_until_ready(&admin, &uri).await;
    let players = format!("{uri}/players");
    assert_eq!(admin.get(&players).await.0, StatusCode::CONFLICT);
    pretend(&db, "minecraft", &json!({ "TYPE": "PAPER" })).await;
    let (_, before) = admin.get(&players).await;
    assert_eq!(before["online"], Value::Null);
    assert!(before["problem"].is_string());

    // Answers like a server, and remembers what it was asked.
    let container = "SELECT container FROM services";
    let container: String = sqlx::query_scalar(container).fetch_one(&db).await.unwrap();
    let script = r#"
cat > /usr/local/bin/rcon-cli <<'END'
#!/bin/sh
echo "$1" >> /tmp/asked
echo 'There are 1 of a max of 20 players online: Sam'
END
chmod +x /usr/local/bin/rcon-cli
echo white-list=true > /data/server.properties
echo '[{"uuid":"1","name":"sam"},{"uuid":"2","name":"Kim"}]' > /data/whitelist.json
echo '[{"uuid":"3","name":"Bad","reason":"No"}]' > /data/banned-players.json
"#;
    let output = Command::new("docker")
        .args(["exec", &container, "sh", "-c", script])
        .output()
        .unwrap();
    assert!(output.status.success());
    let (_, found) = admin.get(&players).await;
    assert_eq!(found["online"], json!({ "most": 20, "names": ["Sam"] }));
    assert_eq!(found["whitelist_on"], true);
    assert_eq!(found["whitelist"][0]["name"], "Kim");
    assert_eq!(found["banned"][0]["reason"], "No");
    assert_eq!(found["operators"], json!([]));

    let change = async |body: Value| admin.post(&players, body).await.0;
    let ban = json!({ "action": "ban", "player": "Sam", "reason": "$(id) grief" });
    assert_eq!(change(ban).await, StatusCode::OK);
    let add = json!({ "action": "add_to_whitelist", "player": ".Lee" });
    assert_eq!(change(add).await, StatusCode::OK);
    let off = json!({ "action": "turn_off_whitelist" });
    assert_eq!(change(off).await, StatusCode::OK);
    let wrong = json!({ "action": "kick", "player": "@a" });
    assert_eq!(change(wrong).await, StatusCode::UNPROCESSABLE_ENTITY);
    let asked = shell(&format!("docker exec {container} tail -n 3 /tmp/asked"));
    assert_eq!(
        asked,
        "minecraft:ban Sam $(id) grief\nminecraft:whitelist add .Lee\nminecraft:whitelist off"
    );
    remove(&admin, &uri).await;
}

/// Runs a command that has to work, and returns what it printed.
fn shell(command: &str) -> String {
    let output = Command::new("sh").args(["-c", command]).output().unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{command}: {error}");
    String::from_utf8_lossy(&output.stdout).trim().into()
}

/// Waits until a service's newest backup is done.
async fn backed_up(admin: &Client, uri: &str) -> Value {
    for _ in 0..300 {
        let (_, list) = admin.get(&format!("{uri}/backups")).await;
        if list[0]["finished"] == true {
            return list[0].clone();
        }
        sleep(Duration::from_millis(200)).await;
    }
    panic!("the backup never finished");
}

#[sqlx::test]
async fn backups_can_be_made_and_restored(db: PgPool) {
    let state = AppState::new(db.clone()).await.unwrap();
    let admin = Client::with(&state).set_up().await;
    let new = json!({ "name": "saved", "template": "valkey" });
    let (_, created) = admin.post("/api/services", new).await;
    let id = &created["id"];
    let uri = format!("/api/services/{id}");
    let backups = format!("{uri}/backups");
    wait_until_ready(&admin, &uri).await;

    // Storage that works like Amazon S3.
    let store = format!("voltadactyl-test-s3-{}", std::process::id());
    shell(&format!(
        "docker run -d --rm --name {store} --entrypoint sh rclone/rclone:1 -c \
         'mkdir -p /s3/saves && rclone serve s3 --auth-key key,secret --addr :9000 /s3'"
    ));
    let address = shell(&format!(
        "docker inspect -f '{{{{.NetworkSettings.Networks.bridge.IPAddress}}}}' {store}"
    ));
    let bucket = |secret: &str| {
        json!({ "endpoint": format!("http://{address}:9000"), "bucket": "saves",
                "access_key": "key", "secret_key": secret })
    };
    let (status, body) = admin.post("/api/buckets", bucket("wrong")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = admin.post("/api/buckets", bucket("secret")).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, buckets) = admin.get("/api/buckets").await;
    assert!(!buckets.to_string().contains("secret"), "{buckets}");
    let node = admin.get("/api/nodes").await.1[0]["id"].clone();
    let choose = format!("/api/nodes/{node}/bucket");

    for in_bucket in [false, true] {
        let chosen = in_bucket.then(|| buckets[0]["id"].clone());
        let (status, _) = admin.put(&choose, json!({ "bucket_id": chosen })).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        run_in(
            &db,
            id,
            "echo old > '/data/a file'; echo keep > /data/.hidden",
        )
        .await;
        let (status, body) = admin.post(&backups, json!({})).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        let backup = backed_up(&admin, &uri).await;
        assert_eq!(backup["error"], Value::Null, "{backup}");
        assert_eq!(backup["bucket"].is_string(), in_bucket);
        wait_for(&admin, &uri, "running").await;

        run_in(
            &db,
            id,
            "echo new > '/data/a file'; rm /data/.hidden; echo x > /data/extra",
        )
        .await;
        let one = format!("{backups}/{}", backup["id"]);
        let (status, file) = content(&admin, Method::GET, &one, Vec::new()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json!(file.len()), backup["size"]);
        assert!(file.starts_with(&[0x1f, 0x8b]));
        let (status, _) = admin.post(&format!("{one}/restore"), json!({})).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        wait_for(&admin, &uri, "running").await;
        let seen = "cd /data; cat 'a file' .hidden; ls extra .voltadactyl-restore 2>/dev/null; stat -c %u .hidden";
        assert_eq!(run_in(&db, id, seen).await, "old\nkeep\n999\n");
    }
    let bucket_uri = format!("/api/buckets/{}", buckets[0]["id"]);
    assert_eq!(admin.delete(&bucket_uri).await, StatusCode::CONFLICT);

    // A backup that was cut off by a restart of the panel doesn't keep the service frozen.
    let container: String = sqlx::query_scalar("SELECT container FROM services")
        .fetch_one(&db)
        .await
        .unwrap();
    shell(&format!("docker pause {container}"));
    sqlx::query(
        "INSERT INTO backups (service_id, node_id, file, automatic)
         SELECT id, node_id, 'cut.tar.gz', false FROM services",
    )
    .execute(&db)
    .await
    .unwrap();
    recover_backups(state).await;
    let cut = backed_up(&admin, &uri).await;
    assert!(cut["error"].is_string(), "{cut}");
    assert_eq!(run_in(&db, id, "echo awake").await, "awake\n");

    // Its backups go away with it.
    let count = format!("docker exec {store} sh -c 'ls /s3/saves/voltadactyl | wc -l'");
    assert_eq!(shell(&count), "1");
    remove(&admin, &uri).await;
    assert_eq!(shell(&count), "0");
    let (status, _) = admin.put(&choose, json!({ "bucket_id": null })).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(admin.delete(&bucket_uri).await, StatusCode::NO_CONTENT);
    shell(&format!("docker rm -f {store}"));
}

#[sqlx::test(migrations = false)]
async fn secrets_are_encrypted_in_the_database(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let smtp = json!({
        "host": "127.0.0.1", "port": 2525, "security": "none",
        "username": "panel", "password": "hunter2", "from": "panel@example.com",
    });
    let (status, _) = admin.put("/api/settings/smtp", smtp).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let saved = "SELECT smtp_password FROM settings";
    let password: String = sqlx::query_scalar(saved).fetch_one(&db).await.unwrap();
    assert!(password.starts_with("v1.") && !password.contains("hunter2"));

    // What an older version left behind is encrypted when the panel starts.
    sqlx::query("UPDATE settings SET smtp_password = 'hunter2', secret_check = NULL")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO services (name, template, image, port, env, container, node_id)
         SELECT 'cache', 'valkey', 'valkey', 6379, '{\"REDISCLI_AUTH\": \"swordfish\"}', 'c', id
         FROM nodes",
    )
    .execute(&db)
    .await
    .unwrap();
    let restarted = Client {
        token: admin.token.clone(),
        ..Client::new(db.clone()).await
    };
    let password: String = sqlx::query_scalar(saved).fetch_one(&db).await.unwrap();
    assert!(password.starts_with("v1."));
    let env: String = sqlx::query_scalar("SELECT env FROM services")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(env.starts_with("v1."));
    let (_, services) = restarted.get("/api/services").await;
    let id = &services[0]["id"];
    let (_, service) = restarted.get(&format!("/api/services/{id}")).await;
    assert_eq!(service["connection"][2]["value"], "swordfish");

    // It doesn't start with the wrong key, because nothing would work.
    sqlx::query("UPDATE settings SET secret_check = 'v1.AAAA'")
        .execute(&db)
        .await
        .unwrap();
    assert!(AppState::new(db).await.is_err());
}

/// The code that someone's app would show now, or a bit later.
fn app_code(url: &str, later: i64) -> String {
    let secret = url.split("secret=").nth(1).unwrap();
    let secret = secret.split('&').next().unwrap();
    // The panel's own way of making codes is checked against the standard elsewhere, so this uses
    // another one.
    let script = "import base64, hmac, struct, sys, time
key = base64.b32decode(sys.argv[1])
step = int(time.time()) // 30 + int(sys.argv[2])
tag = hmac.new(key, struct.pack('>q', step), 'sha1').digest()
start = tag[19] & 15
print('%06d' % ((struct.unpack('>I', tag[start:start + 4])[0] & 0x7fffffff) % 10**6))";
    let output = Command::new("python3")
        .args(["-c", script, secret, &later.to_string()])
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap().trim().into()
}

#[sqlx::test]
async fn logging_in_can_need_a_code(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let other = admin.login("admin").await;
    let uri = "/api/account/two-factor";
    let wrong = json!({ "current_password": "wrong password" });
    assert_eq!(
        admin.post(uri, wrong).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let password = json!({ "current_password": PASSWORD });
    let (status, setup) = admin.post(uri, password.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let url = setup["url"].as_str().unwrap();
    assert!(url.starts_with("otpauth://totp/Voltadactyl:admin?secret="));

    // It's not on until a code was right.
    let wrong = json!({ "code": "000000" });
    assert_eq!(
        admin.put(uri, wrong).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let login = async || admin.post("/api/login", account("admin")).await.1;
    assert!(login().await["token"].is_string());
    let code = app_code(url, -1);
    let (status, recovery) = admin.put(uri, json!({ "code": code })).await;
    assert_eq!(status, StatusCode::OK, "{recovery}");
    assert_eq!(recovery["codes"].as_array().unwrap().len(), 10);
    assert_eq!(other.get("/api/services").await.0, StatusCode::UNAUTHORIZED);
    let (_, session) = admin.get("/api/session").await;
    assert_eq!(session["user"]["two_factor"], true);

    let step = login().await;
    assert_eq!(step["token"], Value::Null);
    let ticket = &step["ticket"];
    let answer = async |ticket: &Value, code: &str| {
        let answer = json!({ "ticket": ticket, "code": code });
        admin.post("/api/login/code", answer).await
    };
    // The one that turned it on doesn't work again.
    assert_eq!(
        answer(ticket, &code).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(answer(&json!("x"), &code).await.0, StatusCode::UNAUTHORIZED);
    let next = app_code(url, 0);
    let (status, body) = answer(ticket, &format!("{} {}", &next[..3], &next[3..])).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["token"].is_string());
    let (status, _) = answer(ticket, &app_code(url, 1)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let recovery = recovery["codes"][0].as_str().unwrap();
    let step = login().await;
    assert_eq!(answer(&step["ticket"], recovery).await.0, StatusCode::OK);
    let step = login().await;
    let (status, _) = answer(&step["ticket"], recovery).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // Guessing stops working, even with a new ticket each time.
    let mut statuses = Vec::new();
    for _ in 0..11 {
        let step = login().await;
        statuses.push(answer(&step["ticket"], "123").await.0);
    }
    assert_eq!(statuses[0], StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(statuses[10], StatusCode::TOO_MANY_REQUESTS);

    // Another admin can turn it off, and so can the server's owner.
    let (_, made) = admin.post("/api/users", account("second")).await;
    let role = json!({ "is_admin": true });
    let second = format!("/api/users/{}", made["id"]);
    admin.send(Method::PATCH, &second, Some(role)).await;
    let helper = admin.login("second").await;
    let id = &session["user"]["id"];
    let status = helper.delete(&format!("/api/users/{id}/two-factor")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(login().await["token"].is_string());
    let new = voltadactyl::reset_password(&db, "admin").await.unwrap();
    assert_eq!(login().await["token"], Value::Null);
    let credentials = json!({ "username": "admin", "password": new });
    let (status, _) = admin.post("/api/login", credentials).await;
    assert_eq!(status, StatusCode::OK);
}

#[sqlx::test]
async fn forgotten_passwords_can_be_replaced(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let forgot = json!({ "username": "Admin@example.com" });
    let (status, _) = admin.post("/api/password/forgot", forgot.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (port, mut mail) = mail_server().await;
    let smtp = json!({
        "host": "127.0.0.1", "port": port, "security": "none",
        "username": "", "password": "", "from": "panel@example.com",
    });
    admin.put("/api/settings/smtp", smtp).await;
    // An address that was never confirmed could be someone else's.
    let (status, _) = admin.post("/api/password/forgot", forgot.clone()).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    sqlx::query("UPDATE users SET email_confirmed = true")
        .execute(&db)
        .await
        .unwrap();
    let nobody = json!({ "username": "nobody" });
    let (status, _) = admin.post("/api/password/forgot", nobody).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    for _ in 0..2 {
        let (status, _) = admin.post("/api/password/forgot", forgot.clone()).await;
        assert_eq!(status, StatusCode::ACCEPTED);
    }
    let message = timeout(Duration::from_secs(10), mail.recv())
        .await
        .unwrap()
        .unwrap();
    sleep(Duration::from_millis(300)).await;
    assert!(mail.try_recv().is_err(), "only one email a minute");
    let code: String = message
        .split("password is ")
        .nth(1)
        .unwrap()
        .chars()
        .take(8)
        .collect();

    let reset = async |code: &str, password: &str| {
        let new = json!({ "username": "admin", "code": code, "password": password });
        admin.post("/api/password/reset", new).await.0
    };
    assert_eq!(
        reset(&code, "short").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        reset("x", "a whole new password").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(admin.get("/api/services").await.0, StatusCode::OK);
    assert_eq!(
        reset(&code, "a whole new password").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(admin.get("/api/services").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        reset(&code, "a whole new password").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let credentials = json!({ "username": "admin", "password": "a whole new password" });
    let (status, body) = admin.post("/api/login", credentials).await;
    assert_eq!(status, StatusCode::OK);

    // An admin can also hand out a code, which stops working after five wrong ones.
    let admin = Client {
        api: admin.api.clone(),
        token: Some(body["token"].as_str().unwrap().into()),
    };
    let (_, made) = admin.post("/api/users", account("member")).await;
    let uri = format!("/api/users/{}/code", made["id"]);
    let (status, made) = admin.post(&uri, json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let mut new = json!({
        "username": "member", "code": "wrong", "password": "a whole new password",
    });
    for _ in 0..5 {
        admin.post("/api/password/reset", new.clone()).await;
    }
    new["code"] = made["code"].clone();
    let (status, _) = admin.post("/api/password/reset", new.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    new["code"] = admin.post(&uri, json!({})).await.1["code"].clone();
    let (status, _) = admin.post("/api/password/reset", new).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// A small game that works like the ones from eggs: it only stops properly when told to.
const GAME: &str = r#"#!/bin/ash
cat > /mnt/server/game.sh <<'END'
echo "Port $1 for $2 as $(id -u)"
trap '' INT TERM
while read -r line; do
  echo "Got $line"
  if [ "$line" = bye ]; then echo saved >> saved; exit; fi
done
END
echo "Installing $NAME"
echo '{"port": 1, "keep": true}' > /mnt/server/config.json
exit 3
"#;

fn build_game_images() {
    // Runs its command like the images for eggs do.
    shell(
        "printf '%s\\n' 'FROM valkey/valkey:9-alpine' 'WORKDIR /home/container' \
         'ENTRYPOINT [\"sh\", \"-c\", \"eval \\\"$(echo \\\"$STARTUP\\\" | sed -e s/{{/\\\\${/g -e s/}}/}/g)\\\"\"]' \
         | docker build -q -t voltadactyl-test-egg:1 -t voltadactyl-test-egg:2 -",
    );
}

fn game_egg() -> Value {
    json!({
        "name": "Small game",
        "docker_images": { "One": "voltadactyl-test-egg:1", "Two": "voltadactyl-test-egg:2" },
        "features": ["eula"],
        "startup": "sh game.sh {{SERVER_PORT}} \"{{NAME}}\"",
        "config": {
            "files": json!({
                "config.json": { "parser": "json", "find": { "port": "{{server.build.default.port}}" } },
                "server.properties": { "parser": "properties", "find": {
                    "server-port": "{{server.build.default.port}}",
                    "max-players": "{{server.build.env.PLAYERS}}",
                    "pvp": "true",
                } },
            }).to_string(),
            "stop": "bye",
        },
        "scripts": { "installation": {
            "script": GAME.replace('\n', "\r\n"),
            "container": "valkey/valkey:9-alpine",
            "entrypoint": "ash",
        } },
        "variables": [
            { "name": "Name", "env_variable": "NAME", "default_value": "", "rules": "required|string|max:20" },
            { "name": "Players", "env_variable": "PLAYERS", "default_value": "8", "rules": "required|integer|max:50" },
        ],
    })
}

async fn listed_egg(admin: &Client, name: &str) -> Value {
    let (_, eggs) = admin.get("/api/eggs").await;
    let mut eggs = eggs.as_array().unwrap().iter();
    let found = eggs.find(|egg| egg["name"] == name);
    found.cloned().unwrap_or_default()
}

#[sqlx::test]
async fn the_panel_comes_with_eggs(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let paper = listed_egg(&admin, "Paper").await;
    assert_eq!(paper["group"], "Minecraft");
    let rust = listed_egg(&admin, "Rust").await;
    let uri = format!("/api/eggs/{}", rust["id"]);
    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);

    // A newer version of the panel has a newer egg, but doesn't change what someone replaced.
    let old = "UPDATE eggs SET file = 'old', egg = jsonb_set(egg, '{author}', '\"old\"')
               WHERE name IN ('Paper', 'Purpur')";
    sqlx::query(old).execute(&db).await.unwrap();
    let mine = "UPDATE eggs SET default_egg = NULL WHERE name = 'Purpur'";
    sqlx::query(mine).execute(&db).await.unwrap();
    // This one was there before the panel had its own.
    let before = "WITH gone AS (DELETE FROM default_eggs WHERE id = 'minecraft/folia')
                  UPDATE eggs SET default_egg = NULL, group_name = NULL, file = 'mine'
                  WHERE name = 'Folia'";
    sqlx::query(before).execute(&db).await.unwrap();
    AppState::new(db.clone()).await.unwrap();
    assert_eq!(listed_egg(&admin, "Rust").await, Value::Null);
    assert_eq!(listed_egg(&admin, "Paper").await["author"], paper["author"]);
    assert_eq!(listed_egg(&admin, "Purpur").await["author"], "old");
    assert_eq!(listed_egg(&admin, "Folia").await["group"], "Minecraft");
    let file: String = sqlx::query_scalar("SELECT file FROM eggs WHERE name = 'Folia'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(file, "mine");
}

#[sqlx::test]
async fn eggs_can_be_seen_and_updated(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    let mut egg = game_egg();
    egg["author"] = json!("someone@example.com");
    let import = json!({ "egg": egg.to_string() });
    let (_, created) = admin.post("/api/eggs", import).await;
    let uri = format!("/api/eggs/{}", created["id"]);

    let listed = listed_egg(&admin, "Small game").await;
    assert_eq!(listed["author"], "someone@example.com");
    assert_eq!(listed["servers"], 0);
    assert_eq!(listed["group"], Value::Null);
    let group = format!("{uri}/group");
    let (status, _) = admin.put(&group, json!({ "group": " Mine " })).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(listed_egg(&admin, "Small game").await["group"], "Mine");
    let (status, _) = admin.put(&group, json!({ "group": "x".repeat(51) })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, shown) = admin.get(&uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(shown["images"][0][1], "voltadactyl-test-egg:1");
    assert_eq!(shown["variables"][0]["name"], "NAME");
    assert_eq!(shown["has_file"], true);
    assert!(shown["imported_by"].is_string() && shown["imported_at"].is_i64());
    let (status, file) = admin.get(&format!("{uri}/file")).await;
    assert_eq!((status, file), (StatusCode::OK, egg.clone()));

    egg["name"] = json!("Newer");
    let newer = json!({ "egg": egg.to_string() });
    let (status, _) = admin.put(&uri, newer.clone()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(admin.get(&uri).await.1["name"], "Newer");
    let (status, _) = admin.put(&uri, json!({ "egg": "{}" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Two can't have the same name.
    let other = json!({ "egg": game_egg().to_string() });
    let (_, other) = admin.post("/api/eggs", other).await;
    let other = format!("/api/eggs/{}", other["id"]);
    let (status, _) = admin.put(&other, newer.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Ones from before don't have their file.
    sqlx::query("UPDATE eggs SET file = NULL")
        .execute(&db)
        .await
        .unwrap();
    let (status, _) = admin.get(&format!("{uri}/file")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);
    assert_eq!(admin.get(&uri).await.0, StatusCode::NOT_FOUND);
    assert_eq!(admin.put(&uri, newer).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn games_from_eggs_can_be_run(db: PgPool) {
    build_game_images();
    let admin = Client::admin(db.clone()).await;
    let ports = json!({ "ports": "24571-24574" });
    let node: i64 = sqlx::query_scalar("SELECT id FROM nodes")
        .fetch_one(&db)
        .await
        .unwrap();
    admin
        .post(&format!("/api/nodes/{node}/allocations"), ports)
        .await;

    let import = json!({ "egg": game_egg().to_string() });
    let (status, egg) = admin.post("/api/eggs", import.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{egg}");
    assert_eq!(
        admin.post("/api/eggs", import).await.0,
        StatusCode::CONFLICT
    );
    let wrong = json!({ "egg": "{}" });
    assert_eq!(
        admin.post("/api/eggs", wrong).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let template = format!("egg-{}", egg["id"]);
    let (_, templates) = admin.get("/api/templates").await;
    let mut templates = templates.as_array().unwrap().iter();
    let found = templates.find(|one| one["id"] == template).unwrap().clone();
    assert_eq!(found["settings"][1]["name"], "NAME");

    let new = json!({
        "name": "small", "template": template, "public_port": 24571, "extra_ports": "24572",
        "memory_mb": 128, "accept_eula": true, "settings": { "NAME": "It's $HOME" },
    });
    for (field, wrong) in [
        ("accept_eula", json!(false)),
        ("memory_mb", Value::Null),
        ("public_port", Value::Null),
        ("settings", json!({})),
        ("extra_ports", json!("24571")),
        ("extra_ports", json!("24579")),
    ] {
        let mut new = new.clone();
        new[field] = wrong;
        let (status, _) = admin.post("/api/services", new).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
    }
    let (status, created) = admin.post("/api/services", new).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let uri = format!("/api/services/{}", created["id"]);
    let egg = format!("/api/eggs/{}", egg["id"]);
    assert_eq!(listed_egg(&admin, "Small game").await["servers"], 1);
    let (_, shown) = admin.get(&egg).await;
    assert_eq!(shown["servers"][0]["name"], "small");
    // It keeps working without the egg.
    assert_eq!(admin.delete(&egg).await, StatusCode::NO_CONTENT);

    let details = wait_for(&admin, &uri, "running").await;
    let log = details["install_log"].as_str().unwrap();
    assert!(
        log.contains("Installing It's $HOME") && log.contains("code 3"),
        "{log}"
    );
    assert_eq!(details["kind"], "game");
    let logs = format!("{uri}/logs");
    let says = async |text: &str| {
        for _ in 0..50 {
            let (_, logs) = admin.get(&logs).await;
            if logs["text"].as_str().unwrap().contains(text) {
                return;
            }
            sleep(Duration::from_millis(100)).await;
        }
        panic!("it never said {text}: {:?}", admin.get(&logs).await);
    };
    says("Port 24571 for It's $HOME as 1000").await;
    let command = json!({ "command": "hello there" });
    let (status, _) = admin.post(&format!("{uri}/command"), command).await;
    assert_eq!(status, StatusCode::OK);
    says("Got hello there").await;

    let container: String = sqlx::query_scalar("SELECT container FROM services")
        .fetch_one(&db)
        .await
        .unwrap();
    let ports = shell(&format!(
        "docker port {container} | grep -v :: | sort | cut -d' ' -f1"
    ));
    assert_eq!(ports, "24571/tcp\n24571/udp\n24572/tcp\n24572/udp");
    let read = |file: &str| shell(&format!("docker exec {container} cat {file}"));
    let config: Value = serde_json::from_str(&read("config.json")).unwrap();
    assert_eq!(config, json!({ "port": 24571, "keep": true }));
    assert_eq!(read("eula.txt"), "eula=true");
    // Only what the egg doesn't set itself.
    let (_, properties) = admin.get(&format!("{uri}/properties")).await;
    assert_eq!(properties, json!([]));

    // Other services can't take its extra port, and it can't be removed.
    let other = json!({ "name": "other", "template": "valkey", "public_port": 24572 });
    assert_eq!(
        admin.post("/api/services", other).await.0,
        StatusCode::CONFLICT
    );
    let port = format!("/api/nodes/{node}/allocations/24572");
    assert_eq!(admin.delete(&port).await, StatusCode::CONFLICT);

    // Changing something stops it with its command, and prepares the files again.
    let access = json!({ "public_port": 24573, "extra_ports": "" });
    let (status, body) = admin.put(&format!("{uri}/access"), access).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    says("Port 24573 for").await;
    assert_eq!(read("saved"), "saved");
    assert!(read("server.properties").contains("server-port=24573"));
    let settings = json!({ "memory_mb": 128, "settings": {
        "NAME": "New", "docker_image": "voltadactyl-test-egg:2",
    } });
    let (status, body) = admin.put(&format!("{uri}/settings"), settings).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    says("Port 24573 for New").await;
    let (_, details) = admin.get(&uri).await;
    assert_eq!(details["image"], "voltadactyl-test-egg:2");
    assert_eq!(details["settings"]["PLAYERS"], "8");

    // A port that's taken brings back the old settings.
    let listener = std::net::TcpListener::bind("0.0.0.0:24574").unwrap();
    let access = json!({ "public_port": 24574 });
    let (status, _) = admin.put(&format!("{uri}/access"), access).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    drop(listener);
    assert!(read("server.properties").contains("server-port=24573"));
    assert_eq!(admin.get(&uri).await.1["public_port"], 24573);

    let saved = |times: usize| assert_eq!(read("saved").lines().count(), times);
    saved(3);
    assert_eq!(
        admin.post(&format!("{uri}/restart"), json!({})).await.0,
        StatusCode::NO_CONTENT
    );
    saved(4);
    assert_eq!(
        admin.post(&format!("{uri}/stop"), json!({})).await.0,
        StatusCode::NO_CONTENT
    );
    sleep(Duration::from_secs(1)).await;
    assert_eq!(admin.get(&uri).await.1["status"], "stopped");
    assert_eq!(
        admin.post(&format!("{uri}/reinstall"), json!({})).await.0,
        StatusCode::ACCEPTED
    );
    wait_for(&admin, &uri, "running").await;
    says("Port 24573 for New").await;
    let left = shell(&format!("docker exec {container} ls"));
    assert_eq!(left, "config.json\neula.txt\ngame.sh\nserver.properties");
    remove(&admin, &uri).await;
}

/// Waits until the panel is done with a service.
async fn settled(client: &Client, uri: &str) -> Value {
    for _ in 0..300 {
        let (_, service) = client.get(uri).await;
        let status = service["status"].as_str().unwrap();
        if ![
            "building",
            "installing",
            "reinstalling",
            "starting",
            "stopping",
            "restoring",
            "backing_up",
        ]
        .contains(&status)
        {
            return service;
        }
        sleep(Duration::from_millis(200)).await;
    }
    panic!("{uri} stays busy");
}

#[sqlx::test]
async fn earlier_versions_can_run_again(db: PgPool) {
    let repo = format!("site-{}", std::process::id());
    push(&repo, &[("index.html", "one"), (".env", "secret")]);
    let admin = Client::admin(db.clone()).await;
    let new = json!({ "name": "site", "template": "github", "port": 8080,
                      "source": { "repo": format!("voltadactyl-test/{repo}") } });
    let (status, body) = admin.post("/api/services", new).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let uri = format!("/api/services/{}", body["id"]);
    let service = deployed(&admin, &uri).await;
    assert_eq!(service["status"], "running", "{service}");
    assert_eq!(service["source"]["recipe"], "website");
    let page = async |path: &str| {
        // The web server may need a moment after its container started.
        let command = format!(
            "for i in $(seq 20); do page=$(wget -qO- http://127.0.0.1:8080/{path} 2>&1); \
             case $page in *refused*) sleep 0.5;; *) break;; esac; done; printf %s \"$page\""
        );
        run_in(&db, &body["id"], &command).await
    };
    assert_eq!(page("").await, "one");
    assert!(page(".env").await.contains("404"));
    let deploys = service["deploys"].as_array().unwrap();
    assert_eq!(deploys.len(), 1);
    let first = format!("{uri}/deploys/{}", deploys[0]["id"]);
    let (status, _) = admin.post(&first, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT);

    push(&repo, &[("index.html", "two")]);
    admin.post(&format!("{uri}/deploy"), json!({})).await;
    let service = deployed(&admin, &uri).await;
    assert_eq!(page("").await, "two");
    assert_eq!(service["deploys"].as_array().unwrap().len(), 2);
    assert_eq!(service["deploys"][0]["is_current"], true);

    let (status, body) = admin.post(&first, json!({})).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let service = settled(&admin, &uri).await;
    assert_eq!(service["source"]["commit"], deploys[0]["commit"]);
    assert_eq!(service["source"]["error"], Value::Null);
    assert_eq!(service["deploys"][1]["is_current"], true);
    let (status, _) = admin.post(&format!("{uri}/deploys/999"), json!({})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let images: Vec<String> = sqlx::query_scalar("SELECT image FROM deploys")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);
    for image in images {
        assert_eq!(shell(&format!("docker images -q {image}")), "");
    }
}

#[sqlx::test]
async fn private_images_can_be_used(db: PgPool) {
    let name = format!("voltadactyl-registry-{}", std::process::id());
    let hash = "panel:$2y$05$g6KvQoUVXmLWn5zZ762/KezSzHjK0014rgD5j9AHwZdY3Vy7bDnvm";
    shell(&format!(
        "docker run -d --name {name} -p 127.0.0.1::5000 -e REGISTRY_AUTH=htpasswd \
         -e REGISTRY_AUTH_HTPASSWD_REALM=test -e REGISTRY_AUTH_HTPASSWD_PATH=/users \
         -e USERS='{hash}' --entrypoint sh registry:2 \
         -c 'echo \"$USERS\" >/users; exec registry serve /etc/docker/registry/config.yml'"
    ));
    let host = shell(&format!("docker port {name} 5000"));
    let image = format!("{host}/app:1");
    shell(&format!(
        "sleep 1; export DOCKER_CONFIG=$(mktemp -d); \
         echo letmein | docker login {host} -u panel --password-stdin 2>/dev/null; \
         docker pull -q valkey/valkey:9-alpine; docker tag valkey/valkey:9-alpine {image}; \
         docker push -q {image}; docker rmi {image}; rm -r $DOCKER_CONFIG"
    ));

    let admin = Client::admin(db.clone()).await;
    let new = json!({ "name": "app", "template": "custom", "image": image, "port": 6379 });
    let (_, body) = admin.post("/api/services", new).await;
    let uri = format!("/api/services/{}", body["id"]);
    let service = settled(&admin, &uri).await;
    assert_eq!(service["status"], "failed", "{service}");

    let login = |password: &str| json!({ "host": host, "username": "panel", "password": password });
    let (status, body) = admin.post("/api/registries", login("wrong")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = admin.post("/api/registries", login("letmein")).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, list) = admin.get("/api/registries").await;
    assert_eq!(list[0]["host"], host.as_str());
    assert!(!list.to_string().contains("letmein"));
    let saved: String = sqlx::query_scalar("SELECT password FROM registries")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!saved.contains("letmein"));

    admin.post(&format!("{uri}/start"), json!({})).await;
    let service = settled(&admin, &uri).await;
    assert_eq!(service["status"], "running", "{service}");
    remove(&admin, &uri).await;

    // Docker Compose and builds use the same login.
    shell(&format!("docker rmi {image}"));
    let file = format!("services:\n  app:\n    image: {image}\n");
    let new = json!({ "name": "stack", "template": "compose", "compose": file });
    let (status, body) = admin.post("/api/services", new).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let uri = format!("/api/services/{}", body["id"]);
    let service = settled(&admin, &uri).await;
    assert_eq!(service["status"], "running", "{service}");
    remove(&admin, &uri).await;
    shell(&format!("docker rmi {image}"));
    let repo = format!("private-{}", std::process::id());
    push(&repo, &[("Dockerfile", &format!("FROM {image}\n"))]);
    let new = json!({ "name": "built", "template": "github", "port": 6379,
                      "source": { "repo": format!("voltadactyl-test/{repo}") } });
    let (_, body) = admin.post("/api/services", new).await;
    let uri = format!("/api/services/{}", body["id"]);
    let service = deployed(&admin, &uri).await;
    assert_eq!(service["status"], "running", "{service}");
    remove(&admin, &uri).await;

    let id = &list[0]["id"];
    let status = admin.delete(&format!("/api/registries/{id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    shell(&format!("docker rm -fv {name}"));
}

#[sqlx::test]
async fn compose_files_run_as_one_service(db: PgPool) {
    let admin = Client::admin(db.clone()).await;
    // Has the same name as a container in the file, which should find its own.
    let decoy = json!({ "name": "db", "template": "custom", "image": "valkey/valkey:9-alpine",
                        "port": 6379 });
    let (_, decoy) = admin.post("/api/services", decoy).await;
    let decoy = format!("/api/services/{}", decoy["id"]);
    wait_until_ready(&admin, &decoy).await;

    let file = "services:
  web:
    image: valkey/valkey:9-alpine
    command: sh -c 'echo color is $$COLOR; exec sleep 1000'
    environment: { COLOR: \"${COLOR:?}\" }
    depends_on: { db: { condition: service_healthy } }
    ports: ['6379']
  db:
    image: valkey/valkey:9-alpine
    container_name: store
    healthcheck: { test: valkey-cli ping, interval: 1s }
    volumes: ['./data:/data']
";
    let new = |file: &str| {
        json!({ "name": "shop", "template": "compose", "compose": file, "main": "web",
                "variables": "COLOR=it's $blue \"x\" \\ y" })
    };
    for bad in ["nope", "services:\n  api: {image: x}\n"] {
        let (status, _) = admin.post("/api/services", new(bad)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let (status, body) = admin.post("/api/services", new(file)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["id"].clone();
    let uri = format!("/api/services/{id}");
    let service = settled(&admin, &uri).await;
    assert_eq!(service["status"], "running", "{service}");
    let parts = &service["stack"]["parts"];
    assert_eq!(
        *parts,
        json!([{ "name": "web", "state": "running" }, { "name": "db", "state": "running" }])
    );
    let (_, logs) = admin.get(&format!("{uri}/logs")).await;
    assert_eq!(logs["text"], "color is it's $blue \"x\" \\ y\n");

    let project = run_in(
        &db,
        &id,
        "valkey-cli -h db set a 1; valkey-cli -h store get a",
    )
    .await;
    assert_eq!(project.trim(), "OK\n1");
    let (_, list) = admin.get(&decoy).await;
    let theirs = run_in(
        &db,
        &list["id"],
        "valkey-cli get a; valkey-cli -h shop ping 2>&1",
    )
    .await;
    assert!(
        theirs.starts_with('\n'),
        "it used the wrong database: {theirs}"
    );
    assert!(
        theirs.contains("Connection refused"),
        "it can't find it: {theirs}"
    );

    // The files of every container are there, and so are they in backups.
    let (_, files) = admin.get(&format!("{uri}/files?path=/db/data")).await;
    assert!(files["entries"].is_array(), "{files}");
    run_in(&db, &id, "valkey-cli -h db save").await;
    let (status, body) = admin.post(&format!("{uri}/backups"), json!({})).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let backup = backed_up(&admin, &uri).await;
    assert_eq!(backup["error"], Value::Null);
    run_in(&db, &id, "valkey-cli -h db set a 2").await;
    let restore = format!("{uri}/backups/{}/restore", backup["id"]);
    assert_eq!(
        admin.post(&restore, json!({})).await.0,
        StatusCode::ACCEPTED
    );
    settled(&admin, &uri).await;
    sleep(Duration::from_secs(1)).await;
    let value = run_in(&db, &id, "valkey-cli -h db get a").await;
    assert_eq!(value.trim(), "1");

    let states = async || {
        let (_, service) = admin.get(&uri).await;
        let parts = service["stack"]["parts"].as_array().unwrap().iter();
        parts
            .map(|part| part["state"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    admin.post(&format!("{uri}/stop"), json!({})).await;
    assert_eq!(states().await, ["exited", "exited"]);
    admin.post(&format!("{uri}/start"), json!({})).await;
    settled(&admin, &uri).await;
    assert_eq!(states().await, ["running", "running"]);
    // Compose makes the containers again, but the names have to stay right.
    let changed =
        file.replace("exec sleep 1000", "exec sleep 2000") + "    command: valkey-server\n";
    let change = json!({ "compose": changed, "main": "web" });
    let (status, body) = admin.put(&format!("{uri}/compose"), change).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let service = settled(&admin, &uri).await;
    assert_eq!(service["stack"]["error"], Value::Null, "{service}");
    let value = run_in(&db, &id, "valkey-cli -h db get a").await;
    assert_eq!(value.trim(), "1");

    // One that doesn't work is explained.
    let broken = json!({ "compose": "services:\n  web:\n    image: valkey/valkey:9-alpine\n    command: sh -c 'echo oh no; exit 1'\n" });
    admin.put(&format!("{uri}/compose"), broken).await;
    let service = settled(&admin, &uri).await;
    let error = service["stack"]["error"].to_string();
    assert!(error.contains("oh no"), "{service}");

    let container: String = sqlx::query_scalar("SELECT container FROM services WHERE id = $1")
        .bind(id.as_i64())
        .fetch_one(&db)
        .await
        .unwrap();
    remove(&admin, &uri).await;
    remove(&admin, &decoy).await;
    for kind in ["ps -a", "volume ls", "network ls"] {
        let filter =
            format!("docker {kind} -q --filter label=com.docker.compose.project={container}");
        assert_eq!(shell(&filter), "", "{kind}");
    }
}

/// Runs one of the two kinds of Wings on this server, which needs Docker and root.
struct RunningWings {
    container: String,
    folder: String,
}

impl RunningWings {
    fn start(image: &str, config_folder: &str, config: &str) -> Self {
        let container = format!("voltadactyl-test-{config_folder}-{}", std::process::id());
        let folder = format!("/tmp/{container}");
        // Has the same path inside and outside, because Wings gives these to Docker.
        let config = config.replace(
            "system:\n",
            &format!(
                "system:\n  root_directory: {folder}\n  log_directory: {folder}/logs\n  \
                 data: {folder}/volumes\n  archive_directory: {folder}/archives\n  \
                 backup_directory: {folder}/backups\n  tmp_directory: {folder}/tmp\n  \
                 passwd:\n    directory: {folder}/etc\n  \
                 machine_id:\n    directory: {folder}/machine-id\n"
            ),
        );
        // Its own network wants IPv6, which isn't everywhere.
        let config = config.replace(
            "  network:\n",
            &format!("  network:\n    name: {container}\n    network_mode: {container}\n"),
        );
        shell(&format!("docker network create {container}"));
        // The images don't have this folder yet.
        let files = std::env::temp_dir().join(format!("{container}-config"));
        std::fs::create_dir_all(files.join(config_folder)).unwrap();
        std::fs::write(files.join(config_folder).join("config.yml"), config).unwrap();
        shell(&format!(
            "docker create --name {container} --network host --pid host --cgroupns host \
             -v /var/run/docker.sock:/var/run/docker.sock \
             -v /var/lib/docker/containers:/var/lib/docker/containers \
             -v {folder}:{folder} -e TZ=UTC -e WINGS_UID=988 -e WINGS_GID=988 \
             -e WINGS_USERNAME=wings {image} && docker cp {} {container}:/etc/ && \
             docker start {container}",
            files.join(config_folder).display()
        ));
        std::fs::remove_dir_all(files).unwrap();
        Self { container, folder }
    }

    fn is_running(&self) -> bool {
        let running = "docker inspect -f '{{.State.Running}}'";
        shell(&format!("{running} {}", self.container)) == "true"
    }

    fn restart(&self) {
        shell(&format!("docker restart -t 5 {}", self.container));
    }
}

impl Drop for RunningWings {
    fn drop(&mut self) {
        let Self { container, folder } = self;
        if std::thread::panicking() {
            println!(
                "{}",
                shell(&format!("docker logs --tail 60 {container} 2>&1"))
            );
        }
        // Its files belong to other users.
        shell(&format!(
            "docker rm -f {container} >/dev/null; docker ps -aq --filter network={container} | \
             xargs -r docker rm -f >/dev/null; docker network rm -f {container}; docker run --rm -v /tmp:/host valkey/valkey:9-alpine \
             rm -rf /host/{}",
            folder.trim_start_matches("/tmp/")
        ));
    }
}

#[sqlx::test]
async fn games_run_on_wings(db: PgPool) {
    let image = "ghcr.io/pterodactyl/wings:latest";
    games_run_on(db, image, "pterodactyl", "Wings 1.", 24580).await;
}

#[sqlx::test]
async fn games_run_on_calagopus_wings(db: PgPool) {
    let image = "ghcr.io/calagopus/wings:latest";
    games_run_on(db, image, "calagopus-wings", "Calagopus Wings ", 24590).await;
}

/// Uses the first ports from this one on.
async fn games_run_on(db: PgPool, image: &str, config_folder: &str, name: &str, port: u16) {
    build_game_images();
    let state = AppState::new(db.clone()).await.unwrap();
    let admin = Client::with(&state).set_up().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(axum::serve(listener, admin.api.clone()).into_future());
    tokio::spawn(watch_nodes(state.clone()));
    let import = json!({ "egg": game_egg().to_string() });
    let (_, egg) = admin.post("/api/eggs", import).await;
    let egg = format!("egg-{}", egg["id"]);
    admin.post("/api/users", account("member")).await;

    let new = json!({
        "name": "games", "url": format!("http://127.0.0.1:{port}"), "sftp_port": port + 1,
        "panel_url": format!("http://{address}/"),
    });
    let (status, node) = admin.post("/api/nodes/wings", new).await;
    assert_eq!(status, StatusCode::CREATED, "{node}");
    let node = node["id"].as_i64().unwrap();
    let (_, setup) = admin.get(&format!("/api/nodes/{node}/wings")).await;
    let config = setup["config"].as_str().unwrap();
    let wings = RunningWings::start(image, config_folder, config);
    let online = async || {
        let mut last = Value::Null;
        for _ in 0..300 {
            last = admin.get("/api/nodes").await.1[1].clone();
            if last["online"] == true {
                return last;
            }
            assert!(wings.is_running(), "it stopped: {last}");
            sleep(Duration::from_millis(200)).await;
        }
        panic!("it never came online: {last}");
    };
    let found = online().await;
    let version = found["wings_version"].as_str().unwrap();
    assert!(version.starts_with(name), "{found}");
    assert!(
        found["memory"].is_number() && found["cpus"].is_number(),
        "{found}"
    );
    games_work(&db, &state, &admin, &address, &egg, (node, port), || {
        wings.restart();
    })
    .await;
    let node = format!("/api/nodes/{node}");
    assert_eq!(admin.delete(&node).await, StatusCode::NO_CONTENT);
}

async fn games_work(
    db: &PgPool,
    state: &AppState,
    admin: &Client,
    address: &str,
    egg: &str,
    (node, first): (i64, u16),
    restart: impl Fn(),
) {
    let [sftp_port, port, extra, other, taken] = [1, 2, 3, 4, 5].map(|number| first + number);
    admin
        .post(
            &format!("/api/nodes/{node}/allocations"),
            json!({ "ports": format!("{port}-{taken}") }),
        )
        .await;
    let app = json!({ "name": "other", "template": "valkey", "node_id": node });
    let (status, _) = admin.post("/api/services", app).await;
    assert_eq!(status, StatusCode::CONFLICT, "Wings only runs games");
    let new = json!({
        "name": "small", "template": egg, "public_port": port, "extra_ports": extra.to_string(),
        "memory_mb": 128, "disk_mb": 500, "accept_eula": true, "settings": { "NAME": "It's me" },
    });
    let (status, created) = admin.post("/api/services", new).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_i64().unwrap();
    let uri = format!("/api/services/{id}");
    let settled = async || {
        let details = settled(admin, &uri).await;
        assert_eq!(details["error"], Value::Null, "{details}");
        details
    };
    let details = settled().await;
    assert_eq!(details["status"], "running", "{details}");
    assert_eq!(details["node_id"], node);
    let log = details["install_log"].as_str().unwrap_or_default();
    assert!(log.contains("Installing It's me"), "{details}");

    let logs = format!("{uri}/logs");
    let says = async |text: &str| {
        for _ in 0..100 {
            let (_, logs) = admin.get(&logs).await;
            if logs["text"]
                .as_str()
                .is_some_and(|logs| logs.contains(text))
            {
                return;
            }
            sleep(Duration::from_millis(100)).await;
        }
        panic!("it never said {text}: {:?}", admin.get(&logs).await);
    };
    says(&format!("Port {port} for It's me")).await;
    let ticket = admin.post(&format!("{uri}/terminal"), json!({})).await.1["ticket"].clone();
    let command = async {
        sleep(Duration::from_secs(3)).await;
        let command = json!({ "command": "hello there" });
        let (status, _) = admin.post(&format!("{uri}/command"), command).await;
        assert_eq!(status, StatusCode::OK);
    };
    let ((), output) = tokio::join!(command, terminal(address, &ticket, "", "Got hello there"));
    assert!(
        output.contains(&format!("Port {port}")) && output.contains("Got hello there"),
        "{output}"
    );

    // Files, which come over SFTP.
    let files = format!("{uri}/files");
    let text = format!("{files}/text");
    let read = async |file: &str| {
        let (_, text) = admin
            .get(&format!("{text}?path=/home/container/{file}"))
            .await;
        text["text"].as_str().map(str::to_owned)
    };
    let config: Value = serde_json::from_str(&read("config.json").await.unwrap()).unwrap();
    assert_eq!(config["keep"], true);
    assert_eq!(
        config["port"].to_string().trim_matches('"'),
        port.to_string()
    );
    assert_eq!(read("eula.txt").await.unwrap().trim(), "eula=true");
    let properties = read("server.properties").await.unwrap();
    assert!(
        properties.contains(&format!("server-port={port}")) && properties.contains("max-players=8"),
        "{properties}"
    );
    let ok = |(status, body): (StatusCode, Value)| assert!(status.is_success(), "{status} {body}");
    let folder = json!({ "path": "/home/container/My plugins" });
    ok(admin.post(&format!("{files}/folder"), folder).await);
    for contents in ["one\n", "two\n"] {
        let new = json!({ "path": "/home/container/My plugins/a.yml", "text": contents });
        ok(admin.put(&text, new).await);
        assert_eq!(read("My%20plugins/a.yml").await.as_deref(), Some(contents));
    }
    let list = async |path: &str| {
        let (_, list) = admin
            .get(&format!("{files}?path=/home/container{path}"))
            .await;
        let entries = list["entries"].as_array().unwrap().iter();
        entries
            .map(|entry| entry["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(list("/My%20plugins").await, ["a.yml"]);
    let task = async || {
        for _ in 0..100 {
            let (_, task) = admin.get(&format!("{files}/task")).await;
            if task["is_done"] == true {
                assert_eq!(task["error"], Value::Null, "{task}");
                return;
            }
            sleep(Duration::from_millis(100)).await;
        }
        panic!("it never got done");
    };
    let zip = json!({ "folder": "/home/container/My plugins", "names": ["a.yml"], "name": "all" });
    ok(admin.post(&format!("{files}/zip"), zip).await);
    task().await;
    assert_eq!(list("/My%20plugins").await, ["a.yml", "all.tar.gz"]);
    let unzip = json!({
        "path": "/home/container/My plugins/all.tar.gz", "to": "/home/container/deep"
    });
    ok(admin.post(&format!("{files}/unzip"), unzip).await);
    task().await;
    assert_eq!(read("deep/a.yml").await.as_deref(), Some("two\n"));
    let deep = format!("{files}?path=/home/container/deep");
    assert_eq!(admin.delete(&deep).await, StatusCode::NO_CONTENT);

    // People use the SFTP server of Wings.
    let (_, details) = admin.get(&uri).await;
    let short = details["wings"]["name"].as_str().unwrap();
    assert_eq!(details["wings"]["sftp_port"], sftp_port);
    let folder = sftp_folder(sftp_port);
    let user = format!("admin.{short}");
    let (out, err) = sftp(&folder, sftp_port, &user, PASSWORD, "ls\n").await;
    assert!(out.contains("config.json"), "{out}\n{err}");
    // Calagopus Wings refuses everyone from an address with three failed logins.
    let member = format!("member.{short}");
    for user in [member.as_str(), "admin.00000000"] {
        let (out, _) = sftp(&folder, sftp_port, user, PASSWORD, "ls\n").await;
        assert!(!out.contains("config.json"), "{user}: {out}");
    }
    // People who lose access are shut out, which the panel only forgets once that worked.
    let members = format!("{uri}/members");
    let new = json!({ "username": "member", "permissions": ["files"] });
    ok(admin.put(&members, new).await);
    let (out, err) = sftp(&folder, sftp_port, &member, PASSWORD, "ls\n").await;
    assert!(out.contains("config.json"), "{out}\n{err}");
    std::fs::remove_dir_all(folder).unwrap();
    let logins = async || -> i64 {
        let count = sqlx::query_scalar("SELECT count(*) FROM wings_logins");
        count.fetch_one(db).await.unwrap()
    };
    assert_eq!(logins().await, 2);
    let member = admin.get(&members).await.1[0]["user_id"].clone();
    let member = format!("{members}/{member}");
    assert_eq!(admin.delete(&member).await, StatusCode::NO_CONTENT);
    for _ in 0..150 {
        if logins().await == 1 {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(logins().await, 1);

    let mut before = Before::default();
    measure_usage(state, &mut before).await;
    sleep(Duration::from_secs(1)).await;
    measure_usage(state, &mut before).await;
    let memory: i64 = sqlx::query_scalar("SELECT max(memory) FROM usage WHERE service_id = $1")
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap();
    assert!(memory > 0);

    // Backups, which stay on the node.
    let backups = format!("{uri}/backups");
    ok(admin.post(&backups, json!({})).await);
    let backup = backed_up(admin, &uri).await;
    assert_eq!(backup["error"], Value::Null, "{backup}");
    settled().await;
    let new = json!({ "path": "/home/container/extra", "text": "new" });
    ok(admin.put(&text, new).await);
    let one = format!("{backups}/{}", backup["id"]);
    let (status, file) = content(admin, Method::GET, &one, Vec::new()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(file.starts_with(&[0x1f, 0x8b]));
    ok(admin.post(&format!("{one}/restore"), json!({})).await);
    assert_eq!(settled().await["status"], "running");
    assert_eq!(read("extra").await, None);
    assert_eq!(read("My%20plugins/a.yml").await.as_deref(), Some("two\n"));
    assert_eq!(admin.delete(&one).await, StatusCode::NO_CONTENT);

    // Everything still works after a restart of Wings.
    restart();
    for _ in 0..200 {
        let (_, details) = admin.get(&uri).await;
        if details["status"] == "running" && read("config.json").await.is_some() {
            break;
        }
        sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(settled().await["status"], "running");

    let access = json!({ "public_port": other, "extra_ports": "" });
    ok(admin.put(&format!("{uri}/access"), access).await);
    says(&format!("Port {other} for")).await;
    let settings = json!({ "memory_mb": 128, "settings": {
        "NAME": "New", "docker_image": "voltadactyl-test-egg:2",
    } });
    ok(admin.put(&format!("{uri}/settings"), settings).await);
    says(&format!("Port {other} for New")).await;
    // A port that's taken brings back the old settings.
    let listener = std::net::TcpListener::bind(("0.0.0.0", taken)).unwrap();
    let access = json!({ "public_port": taken });
    let (status, body) = admin.put(&format!("{uri}/access"), access).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    drop(listener);
    let (_, details) = admin.get(&uri).await;
    assert_eq!(details["public_port"], other);
    assert_eq!(details["status"], "running", "{details}");

    ok(admin.post(&format!("{uri}/restart"), json!({})).await);
    assert_eq!(settled().await["status"], "running");
    ok(admin.post(&format!("{uri}/suspend"), json!({})).await);
    assert_eq!(settled().await["status"], "suspended");
    ok(admin.post(&format!("{uri}/unsuspend"), json!({})).await);
    ok(admin.post(&format!("{uri}/start"), json!({})).await);
    assert_eq!(settled().await["status"], "running");
    ok(admin.post(&format!("{uri}/stop"), json!({})).await);
    assert_eq!(settled().await["status"], "stopped");
    ok(admin.post(&format!("{uri}/reinstall"), json!({})).await);
    assert_eq!(settled().await["status"], "running");
    assert_eq!(
        list("").await,
        ["config.json", "eula.txt", "game.sh", "server.properties"]
    );
    remove(admin, &uri).await;
}

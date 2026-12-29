use std::mem::take;

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::mpsc::{UnboundedReceiver, unbounded_channel},
};
use tower::ServiceExt;
use voltadactyl::{AppState, router};

const PASSWORD: &str = "correct horse battery";

/// The API with an optional session token.
struct Client {
    api: Router,
    token: Option<String>,
}

impl Client {
    async fn new(db: PgPool) -> Self {
        Self {
            api: router(AppState::new(db).await.unwrap()),
            token: None,
        }
    }

    /// A client logged in as the first account, "admin".
    async fn admin(db: PgPool) -> Self {
        let mut client = Self::new(db).await;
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
    for token in [None, Some("wrong".to_string())] {
        client.token = token;
        for (method, uri) in [
            (Method::GET, "/api/server"),
            (Method::GET, "/api/apps"),
            (Method::POST, "/api/apps"),
            (Method::DELETE, "/api/apps/1"),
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
    let (status, _) = admin.login("admin").await.get("/api/apps").await;
    assert_eq!(status, StatusCode::OK);
}

#[sqlx::test]
async fn sessions_end_on_logout_and_expiry(db: PgPool) {
    let first = Client::admin(db.clone()).await;
    let second = first.login("admin").await;

    first.post("/api/logout", json!({})).await;
    assert_eq!(first.get("/api/apps").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(second.get("/api/apps").await.0, StatusCode::OK);

    sqlx::query("UPDATE sessions SET expires_at = now()")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(second.get("/api/apps").await.0, StatusCode::UNAUTHORIZED);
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
    assert_eq!(sam.get("/api/apps").await.0, StatusCode::UNAUTHORIZED);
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
async fn apps_can_be_added_listed_and_removed(db: PgPool) {
    let admin = Client::admin(db).await;
    let new = json!({ "name": "web", "image": "nginx:latest", "port": 80 });

    let (status, app) = admin.post("/api/apps", new.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(app["name"], "web");
    assert_eq!(app["port"], 80);
    assert!(app["created_at"].as_i64().unwrap() > 0);

    let (status, body) = admin.post("/api/apps", new).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "An app with this name already exists.");

    assert_eq!(admin.get("/api/apps").await.1, json!([app]));

    let uri = format!("/api/apps/{}", app["id"]);
    assert_eq!(admin.delete(&uri).await, StatusCode::NO_CONTENT);
    assert_eq!(admin.delete(&uri).await, StatusCode::NOT_FOUND);
    assert_eq!(admin.get("/api/apps").await.1, json!([]));
}

#[sqlx::test]
async fn invalid_apps_are_rejected(db: PgPool) {
    let admin = Client::admin(db).await;
    for new in [
        json!({ "name": "", "image": "nginx", "port": 80 }),
        json!({ "name": "My App", "image": "nginx", "port": 80 }),
        json!({ "name": "-web", "image": "nginx", "port": 80 }),
        json!({ "name": "web", "image": "ng inx", "port": 80 }),
        json!({ "name": "web", "image": "nginx", "port": 0 }),
        json!({ "name": "web", "image": "nginx", "port": 70000 }),
    ] {
        let (status, _) = admin.post("/api/apps", new.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{new}");
    }
}

#[sqlx::test]
async fn only_admins_manage_accounts(db: PgPool) {
    let admin = Client::admin(db).await;
    let (_, user) = admin.post("/api/users", account("sam")).await;
    assert_eq!(user["is_admin"], false);
    let uri = format!("/api/users/{}", user["id"]);
    let sam = admin.login("sam").await;

    // Regular accounts can use the panel but not manage accounts, including their own role.
    assert_eq!(sam.get("/api/apps").await.0, StatusCode::OK);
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

    let (status, body) = sam.get("/api/apps").await;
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
    assert_eq!(sam.get("/api/apps").await.0, StatusCode::OK);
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
    assert_eq!(admin.get("/api/apps").await.0, StatusCode::OK);
    assert_eq!(other.get("/api/apps").await.0, StatusCode::UNAUTHORIZED);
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
    let client = Client::new(db.clone()).await;
    let (_, session) = client.get("/api/session").await;
    assert_eq!(session["setup_required"], false);
    let blocked: bool = sqlx::query_scalar("SELECT must_confirm_email FROM users")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!blocked);
}

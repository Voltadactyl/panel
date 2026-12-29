use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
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

    async fn delete(&self, uri: &str) -> StatusCode {
        self.send(Method::DELETE, uri, None).await.0
    }
}

fn account(username: &str) -> Value {
    json!({ "username": username, "password": PASSWORD })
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
    assert_eq!(body, json!({ "setup_required": true, "user": null }));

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
        assert_eq!(body["error"], "Wrong username or password.");
    }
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
    for (username, password) in [
        ("ab", PASSWORD),
        ("Sam Smith", PASSWORD),
        ("sam", "too short"),
        ("sam", &"x".repeat(513)),
    ] {
        let body = json!({ "username": username, "password": password });
        let (status, _) = admin.post("/api/users", body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{username}");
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

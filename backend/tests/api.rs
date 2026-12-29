use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::sqlite::SqlitePoolOptions;
use tower::ServiceExt;
use voltadactyl::{AppState, router};

async fn api() -> Router {
    // One connection, because every in-memory connection is its own database.
    let db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    router(AppState::new(db).await.unwrap())
}

async fn send(api: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = api.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn health_is_ok() {
    let (status, body) = send(&api().await, Method::GET, "/api/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "status": "ok" }));
}

#[tokio::test]
async fn server_reports_memory() {
    let (status, body) = send(&api().await, Method::GET, "/api/server", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["memory"]["total"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn app_can_be_added_listed_and_removed() {
    let api = api().await;
    let new = json!({ "name": "web", "image": "nginx:latest", "port": 80 });

    let (status, app) = send(&api, Method::POST, "/api/apps", Some(new)).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(app["name"], "web");
    assert_eq!(app["port"], 80);

    let (_, apps) = send(&api, Method::GET, "/api/apps", None).await;
    assert_eq!(apps, json!([app]));

    let uri = format!("/api/apps/{}", app["id"]);
    let (status, _) = send(&api, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(&api, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, apps) = send(&api, Method::GET, "/api/apps", None).await;
    assert_eq!(apps, json!([]));
}

#[tokio::test]
async fn duplicate_names_are_rejected() {
    let api = api().await;
    let new = json!({ "name": "web", "image": "nginx", "port": 80 });
    send(&api, Method::POST, "/api/apps", Some(new.clone())).await;
    let (status, body) = send(&api, Method::POST, "/api/apps", Some(new)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "An app with this name already exists.");
}

#[tokio::test]
async fn invalid_apps_are_rejected() {
    let api = api().await;
    for new in [
        json!({ "name": "", "image": "nginx", "port": 80 }),
        json!({ "name": "My App", "image": "nginx", "port": 80 }),
        json!({ "name": "-web", "image": "nginx", "port": 80 }),
        json!({ "name": "web", "image": "ng inx", "port": 80 }),
        json!({ "name": "web", "image": "nginx", "port": 0 }),
        json!({ "name": "web", "image": "nginx", "port": 70000 }),
    ] {
        let (status, _) = send(&api, Method::POST, "/api/apps", Some(new.clone())).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{new}");
    }
}

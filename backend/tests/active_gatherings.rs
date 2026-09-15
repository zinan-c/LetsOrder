use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use letsorder_backend::{
    db,
    routes::{self, RealtimeEvent},
    services::auth_service,
};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tower::ServiceExt;
use uuid::Uuid;

async fn test_app() -> (Router, broadcast::Receiver<RealtimeEvent>) {
    let database_path = format!("/tmp/letsorder-active-list-{}.db", Uuid::new_v4());
    let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
        .await
        .expect("test database should connect");
    auth_service::reconcile_system_admin_credential(&pool, "Admin_1234")
        .await
        .expect("system administrator should reconcile");
    let (realtime_tx, realtime_rx) = broadcast::channel(16);
    let app = routes::router(pool, realtime_tx);

    (app, realtime_rx)
}

async fn request_json(
    app: &Router,
    method: Method,
    path: &str,
    token: Option<&str>,
    payload: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if payload.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }

    let body = payload.map_or_else(Body::empty, |payload| Body::from(payload.to_string()));
    let response = app
        .clone()
        .oneshot(builder.body(body).expect("request should build"))
        .await
        .expect("request should complete");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body should read");
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

    (status, body)
}

async fn login_admin(app: &Router) -> String {
    let (status, body) = request_json(
        app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({
            "username": "suite-admin",
            "password": "Admin_1234"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    body["token"]
        .as_str()
        .expect("admin token should exist")
        .to_string()
}

async fn create_gathering(app: &Router, admin_token: &str, title: &str, expires_at: &str) -> Value {
    let (status, body) = request_json(
        app,
        Method::POST,
        "/api/gatherings",
        Some(admin_token),
        Some(json!({
            "title": title,
            "description": "Active list realtime test",
            "host_name": "Active List Host",
            "expires_at": expires_at
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    body["gathering"].clone()
}

async fn assert_active_list_refresh(events: &mut broadcast::Receiver<RealtimeEvent>) {
    let event = tokio::time::timeout(std::time::Duration::from_secs(1), async {
        loop {
            let event = events
                .recv()
                .await
                .expect("realtime channel should remain open");
            if event.event == "active_gatherings_changed" {
                break event;
            }
        }
    })
    .await
    .expect("active list refresh should be broadcast");
    assert!(event.gathering_id.is_none());
}

#[tokio::test]
async fn active_list_mutations_emit_global_metadata_free_refreshes() {
    let (app, mut events) = test_app().await;
    let admin_token = login_admin(&app).await;

    let locked_gathering = create_gathering(
        &app,
        &admin_token,
        &format!("Active list lock {}", Uuid::new_v4()),
        "2099-08-01T12:00:00Z",
    )
    .await;
    assert_active_list_refresh(&mut events).await;
    let locked_id = locked_gathering["id"].as_str().expect("gathering id");

    let (lock_status, _) = request_json(
        &app,
        Method::POST,
        &format!("/api/gatherings/{locked_id}/lock"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(lock_status, StatusCode::OK);
    assert_active_list_refresh(&mut events).await;

    let expired_gathering = create_gathering(
        &app,
        &admin_token,
        &format!("Active list expiry {}", Uuid::new_v4()),
        "2020-08-01T12:00:00Z",
    )
    .await;
    assert_active_list_refresh(&mut events).await;
    let expired_invite_code = expired_gathering["invite_code"]
        .as_str()
        .expect("invite code");
    let (expiry_status, expiry_body) = request_json(
        &app,
        Method::GET,
        &format!("/api/gatherings/{expired_invite_code}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(expiry_status, StatusCode::OK);
    assert_eq!(expiry_body["gathering"]["status"], "locked");
    assert_active_list_refresh(&mut events).await;

    let archived_gathering = create_gathering(
        &app,
        &admin_token,
        &format!("Active list archive {}", Uuid::new_v4()),
        "2099-08-01T12:00:00Z",
    )
    .await;
    assert_active_list_refresh(&mut events).await;
    let archived_id = archived_gathering["id"].as_str().expect("gathering id");
    let (archive_status, _) = request_json(
        &app,
        Method::DELETE,
        &format!("/api/gatherings/{archived_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(archive_status, StatusCode::OK);
    assert_active_list_refresh(&mut events).await;
}

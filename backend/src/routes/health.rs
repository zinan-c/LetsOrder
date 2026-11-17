use axum::{Json, extract::State, http::StatusCode};

use crate::{models::HealthResponse, routes::AppState, storage};

pub async fn health_check() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "letsorder-backend",
    })
}

pub async fn readiness_check(State(state): State<AppState>) -> StatusCode {
    let database_ready = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
        .is_ok();
    let uploads_ready = std::env::var("LETSORDER_ENV").as_deref() != Ok("production")
        || storage::upload_dir().is_dir();
    if database_ready && uploads_ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}

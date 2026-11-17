use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use std::path::Path as FilePath;
use uuid::Uuid;

use crate::{
    errors::{AppError, AppResult},
    models::{
        ClaimHostRequest, CreateGatheringRequest, CreateMenuItemRequest, JoinGatheringRequest,
        Participant, UpdateGatheringRequest, UpdatePhotoRequest, User,
    },
    routes::{AppState, RealtimeEvent},
    services::{auth_service, gathering_service},
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_gatherings).post(create_gathering))
        .route("/active", get(list_active_gatherings))
        .route(
            "/invite/{invite_code}/participants",
            post(join_gathering_by_invite_code),
        )
        .route(
            "/{identifier}",
            get(get_gathering)
                .patch(update_gathering)
                .delete(delete_gathering),
        )
        .route("/{gathering_id}/lock", post(lock_gathering))
        .route("/{gathering_id}/host/claim", post(claim_host))
        .route("/{gathering_id}/activity-logs", get(list_activity_logs))
        .route("/{gathering_id}/menu-ratings", get(list_menu_ratings))
        .route(
            "/{gathering_id}/participants",
            post(join_gathering).get(list_participants),
        )
        .route(
            "/{gathering_id}/photos",
            get(list_photos)
                .post(upload_photo)
                .layer(DefaultBodyLimit::max(
                    gathering_service::MAX_PHOTO_REQUEST_BYTES,
                )),
        )
        .route(
            "/{gathering_id}/menu-items",
            get(list_menu_items).post(create_menu_item),
        )
}

pub async fn serve_photo_resource(
    State(state): State<AppState>,
    Path(filename): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    if filename.is_empty() || filename.contains('/') || filename.contains('\\') {
        return Err(AppError::NotFound);
    }

    let file_url = format!("/resources/uploads/{filename}");
    let row: Option<(String,)> =
        sqlx::query_as("SELECT gathering_id FROM photos WHERE file_url = $1 AND deleted_at IS NULL")
            .bind(&file_url)
            .fetch_optional(&state.pool)
            .await?;
    let Some((gathering_id,)) = row else {
        return Err(AppError::NotFound);
    };
    let gathering_id = Uuid::parse_str(&gathering_id)
        .map_err(|error| AppError::Validation(format!("invalid gathering id: {error}")))?;
    require_gathering_access(&state, &headers, gathering_id).await?;

    let file_path = FilePath::new(&super::resource_dir())
        .join("uploads")
        .join(&filename);
    let bytes = tokio::fs::read(file_path)
        .await
        .map_err(|_| AppError::NotFound)?;
    let content_type = match FilePath::new(&filename)
        .extension()
        .and_then(|extension| extension.to_str())
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "application/octet-stream",
    };

    Ok(([(header::CONTENT_TYPE, content_type)], Body::from(bytes)).into_response())
}

async fn list_gatherings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    let user = require_user(&state, &headers).await?;
    let gatherings = if user.role == "admin" {
        gathering_service::list_gatherings(&state.pool).await?
    } else {
        gathering_service::list_gatherings_for_user(&state.pool, user.id).await?
    };
    Ok(Json(serde_json::json!({ "gatherings": gatherings })))
}

async fn list_active_gatherings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    require_user(&state, &headers).await?;
    let gatherings = gathering_service::list_active_gatherings(&state.pool).await?;
    Ok(Json(serde_json::json!({ "gatherings": gatherings })))
}

async fn create_gathering(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateGatheringRequest>,
) -> AppResult<Json<serde_json::Value>> {
    ensure_admin(&state, &headers).await?;
    let gathering = gathering_service::create_gathering(&state.pool, payload).await?;
    notify_refresh(&state, Some(gathering.gathering.id));
    notify_active_gatherings_changed(&state);
    Ok(Json(serde_json::json!(gathering)))
}

async fn get_gathering(
    State(state): State<AppState>,
    Path(invite_code): Path<String>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    let gathering =
        gathering_service::get_gathering_by_invite_code(&state.pool, &invite_code).await?;
    require_gathering_access(&state, &headers, gathering.id).await?;
    let outcome = gathering_service::sync_expired_gathering(&state.pool, gathering).await?;
    if outcome.transitioned {
        notify_refresh(&state, Some(outcome.gathering.id));
        notify_active_gatherings_changed(&state);
    }
    Ok(Json(serde_json::json!({ "gathering": outcome.gathering })))
}

async fn delete_gathering(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    let user = require_user(&state, &headers).await?;
    let gathering = gathering_service::archive_gathering(&state.pool, gathering_id, &user).await?;
    notify_refresh(&state, Some(gathering.id));
    notify_active_gatherings_changed(&state);
    Ok(Json(serde_json::json!({ "gathering": gathering })))
}

async fn update_gathering(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<UpdateGatheringRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let user = require_user(&state, &headers).await?;
    let gathering =
        gathering_service::update_gathering_deadline(&state.pool, gathering_id, payload, &user)
            .await?;
    notify_refresh(&state, Some(gathering.id));
    notify_active_gatherings_changed(&state);
    Ok(Json(serde_json::json!({ "gathering": gathering })))
}

async fn lock_gathering(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    let user = require_user(&state, &headers).await?;
    let gathering = gathering_service::lock_gathering(&state.pool, gathering_id, &user).await?;
    notify_refresh(&state, Some(gathering.id));
    notify_active_gatherings_changed(&state);
    Ok(Json(serde_json::json!({ "gathering": gathering })))
}

async fn claim_host(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<ClaimHostRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let user = require_user(&state, &headers).await?;
    let participant =
        gathering_service::claim_host(&state.pool, gathering_id, &user, &payload.claim_token)
            .await?;
    notify_refresh(&state, Some(gathering_id));
    Ok(Json(serde_json::json!({ "participant": participant })))
}

async fn join_gathering(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<JoinGatheringRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let _ = payload;
    let user = require_user(&state, &headers).await?;
    if user.role == "admin" {
        notify_refresh(&state, Some(gathering_id));
        return Ok(Json(serde_json::json!({
            "participant": null,
            "access_token": ""
        })));
    }

    let participant =
        auth_service::ensure_participant_for_user(&state.pool, gathering_id, user.id).await?;
    notify_refresh(&state, Some(gathering_id));
    notify_active_gatherings_changed(&state);
    Ok(Json(serde_json::json!({
        "participant": participant,
        "access_token": ""
    })))
}

async fn join_gathering_by_invite_code(
    State(state): State<AppState>,
    Path(invite_code): Path<String>,
    headers: HeaderMap,
    Json(payload): Json<JoinGatheringRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let _ = payload;
    let user = require_user(&state, &headers).await?;
    let gathering =
        gathering_service::get_gathering_by_invite_code(&state.pool, &invite_code).await?;
    if user.role == "admin" {
        let outcome = gathering_service::sync_expired_gathering(&state.pool, gathering).await?;
        notify_refresh(&state, Some(outcome.gathering.id));
        if outcome.transitioned {
            notify_active_gatherings_changed(&state);
        }
        return Ok(Json(serde_json::json!({
            "gathering": outcome.gathering,
            "participant": null,
            "access_token": ""
        })));
    }

    let participant =
        auth_service::ensure_participant_for_user(&state.pool, gathering.id, user.id).await?;
    let outcome = gathering_service::sync_expired_gathering(&state.pool, gathering).await?;
    notify_refresh(&state, Some(outcome.gathering.id));
    notify_active_gatherings_changed(&state);
    Ok(Json(serde_json::json!({
        "gathering": outcome.gathering,
        "participant": participant,
        "access_token": ""
    })))
}

async fn list_participants(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    require_gathering_access(&state, &headers, gathering_id).await?;
    let participants = gathering_service::list_participants(&state.pool, gathering_id).await?;
    Ok(Json(serde_json::json!({ "participants": participants })))
}

async fn list_activity_logs(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    require_gathering_access(&state, &headers, gathering_id).await?;
    let activity_logs = gathering_service::list_activity_logs(&state.pool, gathering_id).await?;
    Ok(Json(serde_json::json!({ "activity_logs": activity_logs })))
}

async fn list_menu_ratings(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    let participant = require_gathering_access(&state, &headers, gathering_id).await?;
    let ratings = gathering_service::list_menu_ratings(
        &state.pool,
        gathering_id,
        participant.map(|item| item.id),
    )
    .await?;
    Ok(Json(serde_json::json!({ "ratings": ratings })))
}

async fn list_photos(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    require_gathering_access(&state, &headers, gathering_id).await?;
    let photos = gathering_service::list_photos(&state.pool, gathering_id).await?;
    Ok(Json(serde_json::json!({ "photos": photos })))
}

async fn upload_photo(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
    multipart: Multipart,
) -> AppResult<Json<serde_json::Value>> {
    let participant = require_gathering_access(&state, &headers, gathering_id)
        .await?
        .ok_or(AppError::Forbidden)?;
    let photo =
        gathering_service::upload_photo(&state.pool, gathering_id, participant.id, multipart)
            .await?;
    notify_refresh(&state, Some(photo.gathering_id));
    Ok(Json(serde_json::json!({ "photo": photo })))
}

async fn list_menu_items(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    require_gathering_access(&state, &headers, gathering_id).await?;
    let menu_items = gathering_service::list_menu_items(&state.pool, gathering_id).await?;
    Ok(Json(serde_json::json!({ "menu_items": menu_items })))
}

async fn create_menu_item(
    State(state): State<AppState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
    Json(mut payload): Json<CreateMenuItemRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let user = require_user(&state, &headers).await?;
    let participant =
        auth_service::ensure_participant_for_user(&state.pool, gathering_id, user.id).await?;
    payload.created_by = participant.id;
    let menu_item = gathering_service::create_menu_item(&state.pool, gathering_id, payload).await?;
    notify_refresh(&state, Some(menu_item.gathering_id));
    notify_active_gatherings_changed(&state);
    Ok(Json(serde_json::json!({ "menu_item": menu_item })))
}

pub fn menu_item_router() -> Router<AppState> {
    Router::new()
        .route("/{menu_item_id}", patch(update_menu_item))
        .route("/{menu_item_id}/rating", post(rate_menu_item))
}

pub fn photo_router() -> Router<AppState> {
    Router::new().route("/{photo_id}", patch(update_photo).delete(delete_photo))
}

async fn update_menu_item(
    State(state): State<AppState>,
    Path(menu_item_id): Path<Uuid>,
    headers: HeaderMap,
    Json(mut payload): Json<crate::models::UpdateMenuItemRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let user = require_user(&state, &headers).await?;
    let gathering_id = gathering_service::menu_item_gathering_id(&state.pool, menu_item_id).await?;
    let participant =
        auth_service::ensure_participant_for_user(&state.pool, gathering_id, user.id).await?;
    payload.updated_by = participant.id;
    let menu_item = gathering_service::update_menu_item(&state.pool, menu_item_id, payload).await?;
    notify_refresh(&state, Some(menu_item.gathering_id));
    notify_active_gatherings_changed(&state);
    Ok(Json(serde_json::json!({ "menu_item": menu_item })))
}

async fn rate_menu_item(
    State(state): State<AppState>,
    Path(menu_item_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<crate::models::RateMenuItemRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let user = require_user(&state, &headers).await?;
    let gathering_id = gathering_service::menu_item_gathering_id(&state.pool, menu_item_id).await?;
    let participant =
        auth_service::ensure_participant_for_user(&state.pool, gathering_id, user.id).await?;
    let rating =
        gathering_service::rate_menu_item(&state.pool, menu_item_id, participant.id, payload)
            .await?;
    notify_refresh(&state, Some(gathering_id));
    Ok(Json(serde_json::json!({ "rating": rating })))
}

async fn update_photo(
    State(state): State<AppState>,
    Path(photo_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<UpdatePhotoRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let user = require_user(&state, &headers).await?;
    let photo =
        gathering_service::update_photo_caption(&state.pool, photo_id, payload.caption, &user)
            .await?;
    notify_refresh(&state, Some(photo.gathering_id));
    Ok(Json(serde_json::json!({ "photo": photo })))
}

async fn delete_photo(
    State(state): State<AppState>,
    Path(photo_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    let user = require_user(&state, &headers).await?;
    let photo = gathering_service::delete_photo(&state.pool, photo_id, &user).await?;
    notify_refresh(&state, Some(photo.gathering_id));
    Ok(Json(serde_json::json!({ "photo": photo })))
}

async fn ensure_admin(state: &AppState, headers: &HeaderMap) -> AppResult<()> {
    let user = require_user(state, headers).await?;

    if user.role == "admin" {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

async fn require_gathering_access(
    state: &AppState,
    headers: &HeaderMap,
    gathering_id: Uuid,
) -> AppResult<Option<Participant>> {
    let user = require_user(state, headers).await?;

    if user.role == "admin" {
        return Ok(None);
    }

    let participant = auth_service::participant_for_user(&state.pool, gathering_id, user.id)
        .await?
        .ok_or(AppError::Forbidden)?;

    Ok(Some(participant))
}

async fn require_user(state: &AppState, headers: &HeaderMap) -> AppResult<User> {
    let Some(token) = optional_bearer_token(headers) else {
        return Err(AppError::Forbidden);
    };

    auth_service::user_from_token(&state.pool, token).await
}

fn optional_bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn notify_refresh(state: &AppState, gathering_id: Option<Uuid>) {
    let _ = state.realtime_tx.send(RealtimeEvent {
        event: "refresh".to_string(),
        gathering_id,
    });
}

fn notify_active_gatherings_changed(state: &AppState) {
    let _ = state.realtime_tx.send(RealtimeEvent {
        event: "active_gatherings_changed".to_string(),
        gathering_id: None,
    });
}

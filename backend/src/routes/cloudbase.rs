//! HTTP routes backed by CloudBase shared PostgreSQL RPC. Keep this router
//! separate until every TCP feature has a matching RPC implementation.
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    db::{
        cloudbase_auth, cloudbase_gatherings, cloudbase_menu, cloudbase_photos, cloudbase_review,
        cloudbase_rpc::CloudbaseRpc,
    },
    errors::{AppError, AppResult},
    models::{
        ClaimHostRequest, CreateGatheringRequest, CreateMenuItemRequest, DishRecommendation,
        LoginRequest, RateMenuItemRequest, RegisterRequest, UpdateAccountRequest,
        UpdateGatheringRequest, UpdateMemberRequest, UpdateMenuItemRequest, UpdatePhotoRequest,
    },
    routes::{LoginRateLimiter, RegisterRateLimiter},
};

#[derive(Clone)]
struct CloudbaseState {
    rpc: CloudbaseRpc,
    photos_enabled: bool,
    login_limiter: LoginRateLimiter,
    register_limiter: RegisterRateLimiter,
}

pub fn router(rpc: CloudbaseRpc, photos_enabled: bool) -> Router {
    let state = CloudbaseState {
        rpc,
        photos_enabled,
        login_limiter: LoginRateLimiter::default(),
        register_limiter: RegisterRateLimiter::default(),
    };
    Router::new()
        .route("/health", get(super::health::health_check))
        .route("/ready", get(readiness))
        .route("/api/auth/login", post(login))
        .route("/api/auth/register", post(register))
        .route("/api/auth/me", get(me))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/account", patch(update_account))
        .route("/api/auth/members", get(list_members))
        .route("/api/auth/members/{user_id}", patch(update_member))
        .route(
            "/api/chefs/{chef_name}/dish-recommendations",
            get(list_dish_recommendations),
        )
        .route(
            "/api/gatherings",
            get(list_gatherings).post(create_gathering),
        )
        .route("/api/gatherings/active", get(list_active_gatherings))
        .route(
            "/api/gatherings/{identifier}",
            get(get_gathering)
                .patch(update_gathering)
                .delete(archive_gathering),
        )
        .route("/api/gatherings/{gathering_id}/lock", post(lock_gathering))
        .route(
            "/api/gatherings/{gathering_id}/host/claim",
            post(claim_host),
        )
        .route(
            "/api/gatherings/{gathering_id}/participants",
            get(list_participants),
        )
        .route(
            "/api/gatherings/{gathering_id}/activity-logs",
            get(list_activity_logs),
        )
        .route(
            "/api/gatherings/{gathering_id}/menu-ratings",
            get(list_ratings),
        )
        .route(
            "/api/gatherings/invite/{invite_code}/participants",
            post(join_gathering),
        )
        .route(
            "/api/gatherings/{gathering_id}/menu-items",
            get(list_menu_items).post(create_menu_item),
        )
        .route(
            "/api/gatherings/{gathering_id}/photos",
            get(list_photos)
                .post(upload_photo)
                .layer(DefaultBodyLimit::max(
                    crate::services::gathering_service::MAX_PHOTO_REQUEST_BYTES,
                )),
        )
        .route("/api/menu-items/{item_id}", patch(update_menu_item))
        .route("/api/menu-items/{item_id}/rating", post(rate_menu_item))
        .route(
            "/api/photos/{photo_id}",
            patch(update_photo).delete(delete_photo),
        )
        .route("/resources/uploads/{filename}", get(serve_photo_resource))
        .fallback(not_implemented)
        .with_state(state)
}

async fn readiness(State(state): State<CloudbaseState>) -> StatusCode {
    let response: Result<Value, _> = state.rpc.call("letsorder_rpc_probe", &json!({})).await;
    if matches!(response, Ok(value) if value == json!({ "status": "ok" })) {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}

async fn login(
    State(state): State<CloudbaseState>,
    Json(payload): Json<LoginRequest>,
) -> AppResult<Json<Value>> {
    let key = payload.username.trim().to_lowercase();
    if state.login_limiter.is_blocked(&key) {
        return Err(AppError::RateLimited);
    }
    let response = match cloudbase_auth::login(&state.rpc, payload).await {
        Ok(response) => {
            state.login_limiter.clear(&key);
            response
        }
        Err(AppError::Forbidden) => {
            state.login_limiter.record_failure(&key);
            return Err(AppError::Forbidden);
        }
        Err(error) => return Err(error),
    };
    Ok(Json(json!(response)))
}

async fn register(
    State(state): State<CloudbaseState>,
    headers: HeaderMap,
    Json(payload): Json<RegisterRequest>,
) -> AppResult<Json<Value>> {
    let key = headers
        .get("x-forwarded-for")
        .or_else(|| headers.get("x-real-ip"))
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("unknown-client");
    if !state.register_limiter.try_acquire(key) {
        return Err(AppError::RateLimited);
    }
    Ok(Json(json!(
        cloudbase_auth::register(&state.rpc, payload).await?
    )))
}

async fn me(State(state): State<CloudbaseState>, headers: HeaderMap) -> AppResult<Json<Value>> {
    let user = cloudbase_auth::me(&state.rpc, bearer_token(&headers)?).await?;
    Ok(Json(json!({ "user": user })))
}

async fn logout(State(state): State<CloudbaseState>, headers: HeaderMap) -> AppResult<StatusCode> {
    cloudbase_auth::logout(&state.rpc, bearer_token(&headers)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn update_account(
    State(state): State<CloudbaseState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateAccountRequest>,
) -> AppResult<Json<Value>> {
    let user = cloudbase_auth::update_account(&state.rpc, bearer_token(&headers)?, payload).await?;
    Ok(Json(json!({ "user": user })))
}

async fn list_members(
    State(state): State<CloudbaseState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let members = cloudbase_auth::list_members(&state.rpc, bearer_token(&headers)?).await?;
    Ok(Json(json!({ "members": members })))
}

async fn update_member(
    State(state): State<CloudbaseState>,
    Path(user_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<UpdateMemberRequest>,
) -> AppResult<Json<Value>> {
    let member =
        cloudbase_auth::update_member(&state.rpc, bearer_token(&headers)?, user_id, payload)
            .await?;
    Ok(Json(json!({ "member": member })))
}

#[derive(Deserialize)]
struct RecommendationQuery {
    limit: Option<i64>,
}

async fn list_dish_recommendations(
    State(state): State<CloudbaseState>,
    Path(chef_name): Path<String>,
    Query(query): Query<RecommendationQuery>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let result: Value = state
        .rpc
        .call(
            "letsorder_chef_recommendations",
            &json!({
                "p_token": bearer_token(&headers)?,
                "p_chef_name": chef_name,
                "p_limit": query.limit.unwrap_or(8).clamp(1, 24),
            }),
        )
        .await?;
    let recommendations: Vec<DishRecommendation> = cloudbase_gatherings::decode(result)?;
    Ok(Json(json!({ "recommendations": recommendations })))
}

async fn list_gatherings(
    State(state): State<CloudbaseState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let gatherings = cloudbase_gatherings::list(&state.rpc, bearer_token(&headers)?, false).await?;
    Ok(Json(json!({ "gatherings": gatherings })))
}

async fn list_active_gatherings(
    State(state): State<CloudbaseState>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let gatherings = cloudbase_gatherings::list(&state.rpc, bearer_token(&headers)?, true).await?;
    Ok(Json(json!({ "gatherings": gatherings })))
}

async fn create_gathering(
    State(state): State<CloudbaseState>,
    headers: HeaderMap,
    Json(payload): Json<CreateGatheringRequest>,
) -> AppResult<Json<Value>> {
    let gathering =
        cloudbase_gatherings::create(&state.rpc, bearer_token(&headers)?, payload).await?;
    Ok(Json(json!(gathering)))
}

async fn get_gathering(
    State(state): State<CloudbaseState>,
    Path(invite_code): Path<String>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let gathering =
        cloudbase_gatherings::get(&state.rpc, bearer_token(&headers)?, &invite_code).await?;
    Ok(Json(json!({ "gathering": gathering })))
}

async fn join_gathering(
    State(state): State<CloudbaseState>,
    Path(invite_code): Path<String>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let result =
        cloudbase_gatherings::join(&state.rpc, bearer_token(&headers)?, &invite_code).await?;
    Ok(Json(json!(result)))
}

async fn list_menu_items(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let items = cloudbase_menu::list(&state.rpc, bearer_token(&headers)?, gathering_id).await?;
    Ok(Json(json!({ "menu_items": items })))
}

async fn create_menu_item(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<CreateMenuItemRequest>,
) -> AppResult<Json<Value>> {
    let item =
        cloudbase_menu::create(&state.rpc, bearer_token(&headers)?, gathering_id, payload).await?;
    Ok(Json(json!({ "menu_item": item })))
}

async fn update_menu_item(
    State(state): State<CloudbaseState>,
    Path(item_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<UpdateMenuItemRequest>,
) -> AppResult<Json<Value>> {
    let item =
        cloudbase_menu::update(&state.rpc, bearer_token(&headers)?, item_id, payload).await?;
    Ok(Json(json!({ "menu_item": item })))
}

async fn lock_gathering(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let gathering =
        cloudbase_review::lock(&state.rpc, bearer_token(&headers)?, gathering_id).await?;
    Ok(Json(json!({ "gathering": gathering })))
}

async fn update_gathering(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<UpdateGatheringRequest>,
) -> AppResult<Json<Value>> {
    let gathering = cloudbase_review::update_deadline(
        &state.rpc,
        bearer_token(&headers)?,
        gathering_id,
        payload.expires_at,
    )
    .await?;
    Ok(Json(json!({ "gathering": gathering })))
}

async fn archive_gathering(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let gathering =
        cloudbase_review::archive(&state.rpc, bearer_token(&headers)?, gathering_id).await?;
    Ok(Json(json!({ "gathering": gathering })))
}

async fn claim_host(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<ClaimHostRequest>,
) -> AppResult<Json<Value>> {
    let participant = cloudbase_review::claim_host(
        &state.rpc,
        bearer_token(&headers)?,
        gathering_id,
        &payload.claim_token,
    )
    .await?;
    Ok(Json(json!({ "participant": participant })))
}

async fn list_participants(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let participants =
        cloudbase_review::participants(&state.rpc, bearer_token(&headers)?, gathering_id).await?;
    Ok(Json(json!({ "participants": participants })))
}

async fn list_activity_logs(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let activity_logs =
        cloudbase_review::activity_logs(&state.rpc, bearer_token(&headers)?, gathering_id).await?;
    Ok(Json(json!({ "activity_logs": activity_logs })))
}

async fn list_ratings(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    let ratings =
        cloudbase_review::ratings(&state.rpc, bearer_token(&headers)?, gathering_id).await?;
    Ok(Json(json!({ "ratings": ratings })))
}

async fn rate_menu_item(
    State(state): State<CloudbaseState>,
    Path(item_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<RateMenuItemRequest>,
) -> AppResult<Json<Value>> {
    let rating =
        cloudbase_review::rate(&state.rpc, bearer_token(&headers)?, item_id, payload.rating)
            .await?;
    Ok(Json(json!({ "rating": rating })))
}

async fn list_photos(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    ensure_photos_enabled(&state)?;
    let photos = cloudbase_photos::list(&state.rpc, bearer_token(&headers)?, gathering_id).await?;
    Ok(Json(json!({ "photos": photos })))
}

async fn upload_photo(
    State(state): State<CloudbaseState>,
    Path(gathering_id): Path<Uuid>,
    headers: HeaderMap,
    multipart: Multipart,
) -> AppResult<Json<Value>> {
    ensure_photos_enabled(&state)?;
    let photo =
        cloudbase_photos::upload(&state.rpc, bearer_token(&headers)?, gathering_id, multipart)
            .await?;
    Ok(Json(json!({ "photo": photo })))
}

async fn update_photo(
    State(state): State<CloudbaseState>,
    Path(photo_id): Path<Uuid>,
    headers: HeaderMap,
    Json(payload): Json<UpdatePhotoRequest>,
) -> AppResult<Json<Value>> {
    ensure_photos_enabled(&state)?;
    let photo = cloudbase_photos::update_caption(
        &state.rpc,
        bearer_token(&headers)?,
        photo_id,
        &payload.caption,
    )
    .await?;
    Ok(Json(json!({ "photo": photo })))
}

async fn delete_photo(
    State(state): State<CloudbaseState>,
    Path(photo_id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    ensure_photos_enabled(&state)?;
    let photo = cloudbase_photos::delete(&state.rpc, bearer_token(&headers)?, photo_id).await?;
    Ok(Json(json!({ "photo": photo })))
}

async fn serve_photo_resource(
    State(state): State<CloudbaseState>,
    Path(filename): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    ensure_photos_enabled(&state)?;
    if filename.is_empty() || filename.contains('/') || filename.contains('\\') {
        return Err(AppError::NotFound);
    }
    let file_url = format!("/resources/uploads/{filename}");
    if !cloudbase_photos::can_read(&state.rpc, bearer_token(&headers)?, &file_url).await? {
        return Err(AppError::NotFound);
    }
    let bytes = tokio::fs::read(crate::storage::upload_dir().join(&filename))
        .await
        .map_err(|_| AppError::NotFound)?;
    let content_type = match std::path::Path::new(&filename)
        .extension()
        .and_then(|e| e.to_str())
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "application/octet-stream",
    };
    Ok(([(header::CONTENT_TYPE, content_type)], Body::from(bytes)).into_response())
}

fn ensure_photos_enabled(state: &CloudbaseState) -> AppResult<()> {
    if state.photos_enabled {
        Ok(())
    } else {
        Err(AppError::Unavailable)
    }
}

async fn not_implemented() -> (StatusCode, Json<Value>) {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({ "error": "CloudBase shared PG route is not implemented yet" })),
    )
}

fn bearer_token(headers: &HeaderMap) -> AppResult<&str> {
    headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(AppError::Forbidden)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
        routing::post,
    };
    use tower::ServiceExt;

    async fn rpc_response(Path(name): Path<String>, headers: HeaderMap) -> Json<Value> {
        assert_eq!(headers.get("authorization").unwrap(), "Bearer test-key");
        Json(match name.as_str() {
            "letsorder_rpc_probe" => json!({ "status": "ok" }),
            "letsorder_gathering_lock_expired" => json!(0),
            "letsorder_gathering_list" => json!([]),
            _ => panic!("unexpected RPC call: {name}"),
        })
    }

    #[tokio::test]
    async fn shared_pg_routes_provide_ready_and_list_responses() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mock = Router::new().route("/rpc/{name}", post(rpc_response));
        let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
        let rpc = CloudbaseRpc::new("test-env", "test-key".into())
            .unwrap()
            .with_base_url(format!("http://{address}"));
        let app = router(rpc, false);

        let ready = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/ready")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ready.status(), StatusCode::OK);
        let list = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/gatherings")
                    .header("authorization", "Bearer member-session")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list.status(), StatusCode::OK);
        let body = to_bytes(list.into_body(), 1024).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({ "gatherings": [] })
        );
        let unavailable = app
            .oneshot(
                Request::builder()
                    .uri("/api/gatherings/00000000-0000-0000-0000-000000000001/photos")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);
        server.abort();
    }
}

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    errors::{AppError, AppResult},
    models::{
        CreateGatheringRequest, CreateGatheringResponse, Gathering, GatheringListItem, Participant,
    },
    services::gathering_service::slugify_title,
};

use super::cloudbase_rpc::CloudbaseRpc;

pub(crate) fn decode<T: DeserializeOwned>(value: Value) -> AppResult<T> {
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        return Err(match error {
            "forbidden" => AppError::Forbidden,
            "unauthorized" => AppError::Unauthorized,
            "not_found" => AppError::NotFound,
            "invite_code_conflict" => {
                AppError::Conflict(json!({ "error": "could not allocate a unique invite code" }))
            }
            "invalid_input" => AppError::Validation("title and host_name are required".into()),
            "expected_revision_required" => {
                AppError::Validation("expected_revision is required".into())
            }
            "revision_conflict" => AppError::Conflict(json!({
                "error": "menu item was updated by someone else",
                "latest_menu_item": value.get("latest_menu_item"),
            })),
            "archived_gathering" => AppError::Conflict(json!({
                "error": "archived gatherings cannot be locked"
            })),
            "already_locked" => AppError::Conflict(json!({
                "error": "only active gatherings can be locked"
            })),
            "invalid_rating" => AppError::Validation("rating must be between 1 and 5".into()),
            "invalid_claim" => AppError::Conflict(json!({
                "error": "host claim token is invalid or already used"
            })),
            _ => AppError::Cloudbase,
        });
    }
    serde_json::from_value(value).map_err(|error| {
        tracing::error!(%error, "invalid CloudBase gathering response");
        AppError::Cloudbase
    })
}

pub async fn create(
    rpc: &CloudbaseRpc,
    token: &str,
    payload: CreateGatheringRequest,
) -> AppResult<CreateGatheringResponse> {
    if payload.title.trim().is_empty() {
        return Err(AppError::Validation("title is required".into()));
    }
    if payload.host_name.trim().is_empty() {
        return Err(AppError::Validation("host_name is required".into()));
    }
    if payload.host_name.trim() == "suite-admin" {
        return Err(AppError::Validation(
            "这是系统管理员账号名称，请使用系统管理员账号及密码登陆".into(),
        ));
    }
    let host_token = Uuid::new_v4().to_string();
    let digest = Sha256::digest(host_token.as_bytes());
    let host_token_hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let result: Value = rpc
        .call(
            "letsorder_gathering_create",
            &json!({
                "p_token": token,
                "p_id": Uuid::new_v4(),
                "p_title": payload.title,
                "p_description": payload.description,
                "p_invite_code_base": slugify_title(&payload.title),
                "p_starts_at": payload.starts_at,
                "p_expires_at": payload.expires_at,
                "p_host_id": Uuid::new_v4(),
                "p_host_name": payload.host_name,
                "p_host_token_hash": host_token_hash,
                "p_host_token": host_token,
                "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(result)
}

pub async fn list(
    rpc: &CloudbaseRpc,
    token: &str,
    active_only: bool,
) -> AppResult<Vec<GatheringListItem>> {
    super::cloudbase_review::lock_expired(rpc, 100).await?;
    let result: Value = rpc
        .call(
            "letsorder_gathering_list",
            &json!({ "p_token": token, "p_active_only": active_only }),
        )
        .await?;
    decode(result)
}

pub async fn get(rpc: &CloudbaseRpc, token: &str, invite_code: &str) -> AppResult<Gathering> {
    let result: Value = rpc
        .call(
            "letsorder_gathering_sync_expired",
            &json!({
                "p_token": token,
                "p_identifier": invite_code,
                "p_by_id": false,
                "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(result)
}

pub async fn sync_expired_by_id(
    rpc: &CloudbaseRpc,
    token: &str,
    gathering_id: Uuid,
) -> AppResult<Gathering> {
    let result: Value = rpc
        .call(
            "letsorder_gathering_sync_expired",
            &json!({
                "p_token": token,
                "p_identifier": gathering_id,
                "p_by_id": true,
                "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(result)
}

#[derive(serde::Deserialize, serde::Serialize)]
pub struct JoinResult {
    pub gathering: Gathering,
    pub participant: Option<Participant>,
    pub access_token: String,
}

pub async fn join(rpc: &CloudbaseRpc, token: &str, invite_code: &str) -> AppResult<JoinResult> {
    let result: Value = rpc
        .call(
            "letsorder_gathering_join",
            &json!({
                "p_token": token,
                "p_invite_code": invite_code,
                "p_participant_id": Uuid::new_v4(),
            }),
        )
        .await?;
    let mut joined: JoinResult = decode(result)?;
    joined.gathering = sync_expired_by_id(rpc, token, joined.gathering.id).await?;
    Ok(joined)
}

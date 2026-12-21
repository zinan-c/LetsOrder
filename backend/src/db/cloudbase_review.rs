use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    errors::AppResult,
    models::{ActivityLog, Gathering, MenuItemRatingSummary, Participant},
};

use super::{
    cloudbase_gatherings::{decode, sync_expired_by_id},
    cloudbase_rpc::CloudbaseRpc,
};

pub async fn lock(rpc: &CloudbaseRpc, token: &str, gathering_id: Uuid) -> AppResult<Gathering> {
    let value: Value = rpc
        .call(
            "letsorder_gathering_lock",
            &json!({
                "p_token": token,
                "p_gathering_id": gathering_id,
                "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(value)
}

pub async fn participants(
    rpc: &CloudbaseRpc,
    token: &str,
    gathering_id: Uuid,
) -> AppResult<Vec<Participant>> {
    let value: Value = rpc
        .call(
            "letsorder_gathering_participants",
            &json!({
                "p_token": token, "p_gathering_id": gathering_id,
            }),
        )
        .await?;
    decode(value)
}

pub async fn activity_logs(
    rpc: &CloudbaseRpc,
    token: &str,
    gathering_id: Uuid,
) -> AppResult<Vec<ActivityLog>> {
    let value: Value = rpc
        .call(
            "letsorder_gathering_activity_logs",
            &json!({
                "p_token": token, "p_gathering_id": gathering_id,
            }),
        )
        .await?;
    decode(value)
}

pub async fn ratings(
    rpc: &CloudbaseRpc,
    token: &str,
    gathering_id: Uuid,
) -> AppResult<Vec<MenuItemRatingSummary>> {
    sync_expired_by_id(rpc, token, gathering_id).await?;
    let value: Value = rpc
        .call(
            "letsorder_rating_list",
            &json!({
                "p_token": token, "p_gathering_id": gathering_id,
            }),
        )
        .await?;
    decode(value)
}

pub async fn rate(
    rpc: &CloudbaseRpc,
    token: &str,
    item_id: Uuid,
    rating: i64,
) -> AppResult<MenuItemRatingSummary> {
    let value: Value = rpc
        .call(
            "letsorder_rating_rate",
            &json!({
                "p_token": token,
                "p_item_id": item_id,
                "p_rating": rating,
                "p_rating_id": Uuid::new_v4(),
                "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(value)
}

pub async fn update_deadline(
    rpc: &CloudbaseRpc,
    token: &str,
    gathering_id: Uuid,
    expires_at: chrono::DateTime<chrono::Utc>,
) -> AppResult<Gathering> {
    let value: Value = rpc
        .call(
            "letsorder_gathering_update_deadline",
            &json!({
                "p_token": token,
                "p_gathering_id": gathering_id,
                "p_expires_at": expires_at,
                "p_log_id": Uuid::new_v4(),
                "p_reopen_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(value)
}

pub async fn archive(rpc: &CloudbaseRpc, token: &str, gathering_id: Uuid) -> AppResult<Gathering> {
    let value: Value = rpc
        .call(
            "letsorder_gathering_archive",
            &json!({
                "p_token": token,
                "p_gathering_id": gathering_id,
                "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(value)
}

pub async fn claim_host(
    rpc: &CloudbaseRpc,
    token: &str,
    gathering_id: Uuid,
    claim_token: &str,
) -> AppResult<Participant> {
    let digest = Sha256::digest(claim_token.as_bytes());
    let claim_hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let value: Value = rpc
        .call(
            "letsorder_gathering_claim_host",
            &json!({
                "p_token": token,
                "p_gathering_id": gathering_id,
                "p_claim_hash": claim_hash,
                "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(value)
}

pub async fn lock_expired(rpc: &CloudbaseRpc, limit: i32) -> AppResult<i32> {
    rpc.call(
        "letsorder_gathering_lock_expired",
        &json!({ "p_limit": limit }),
    )
    .await
    .map_err(Into::into)
}

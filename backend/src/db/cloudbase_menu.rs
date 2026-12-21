use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    errors::AppResult,
    models::{CreateMenuItemRequest, MenuItem, UpdateMenuItemRequest},
};

use super::{cloudbase_gatherings::decode, cloudbase_rpc::CloudbaseRpc};

pub async fn list(rpc: &CloudbaseRpc, token: &str, gathering_id: Uuid) -> AppResult<Vec<MenuItem>> {
    let result: Value = rpc
        .call(
            "letsorder_menu_list",
            &json!({ "p_token": token, "p_gathering_id": gathering_id }),
        )
        .await?;
    decode(result)
}

pub async fn create(
    rpc: &CloudbaseRpc,
    token: &str,
    gathering_id: Uuid,
    payload: CreateMenuItemRequest,
) -> AppResult<MenuItem> {
    let result: Value = rpc
        .call(
            "letsorder_menu_create",
            &json!({
                "p_token": token,
                "p_gathering_id": gathering_id,
                "p_item_id": Uuid::new_v4(),
                "p_name": payload.name,
                "p_category": payload.category,
                "p_quantity": payload.quantity.unwrap_or(1),
                "p_unit": payload.unit,
                "p_owner_name": payload.owner_name,
                "p_reference_url": payload.reference_url,
                "p_note": payload.note,
                "p_status": payload.status.unwrap_or_else(|| "planned".into()),
                "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(result)
}

pub async fn update(
    rpc: &CloudbaseRpc,
    token: &str,
    item_id: Uuid,
    payload: UpdateMenuItemRequest,
) -> AppResult<MenuItem> {
    let result: Value = rpc
        .call(
            "letsorder_menu_update",
            &json!({
                "p_token": token,
                "p_item_id": item_id,
                "p_expected_revision": payload.expected_revision,
                "p_name": payload.name,
                "p_category": payload.category,
                "p_quantity": payload.quantity,
                "p_unit": payload.unit,
                "p_owner_name": payload.owner_name,
                "p_reference_url": payload.reference_url,
                "p_note": payload.note,
                "p_status": payload.status,
                "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(result)
}

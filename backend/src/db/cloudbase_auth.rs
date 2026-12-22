//! Account operations backed by CloudBase PostgreSQL RPC. Password hashing and
//! verification stay in Rust; each multi-table write is one database function.
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::{
        hash_password, random_password, slugify_username, validate_display_name, verify_password,
    },
    errors::{AppError, AppResult},
    models::{
        AuthResponse, LoginRequest, Participant, RegisterRequest, UpdateAccountRequest,
        UpdateMemberRequest, User,
    },
};

use super::cloudbase_gatherings::decode;
use super::cloudbase_rpc::CloudbaseRpc;

#[derive(Deserialize)]
struct LoginLookup {
    id: Uuid,
    password_hash: String,
}

#[derive(Deserialize)]
struct RegistrationResult {
    user: User,
    token: String,
    participant: Option<Participant>,
}

pub async fn login(rpc: &CloudbaseRpc, payload: LoginRequest) -> AppResult<AuthResponse> {
    let username = payload.username.trim();
    if username.is_empty() || payload.password.is_empty() {
        return Err(AppError::Validation(
            "username and password are required".into(),
        ));
    }
    let lookup: Option<LoginLookup> = rpc
        .call("letsorder_auth_lookup", &json!({ "p_username": username }))
        .await?;
    let Some(lookup) = lookup else {
        return Err(AppError::Forbidden);
    };
    if !verify_password(&payload.password, &lookup.password_hash).await? {
        return Err(AppError::Forbidden);
    }
    let token = Uuid::new_v4().to_string();
    let user: User = rpc
        .call(
            "letsorder_auth_create_session",
            &json!({
                "p_user_id": lookup.id,
                "p_token": token,
                "p_expires_at": Utc::now() + Duration::hours(48),
            }),
        )
        .await?;
    Ok(AuthResponse {
        user,
        token,
        generated_password: None,
        participant: None,
    })
}

pub async fn register(rpc: &CloudbaseRpc, payload: RegisterRequest) -> AppResult<AuthResponse> {
    let display_name = payload.display_name.trim();
    if display_name.is_empty() {
        return Err(AppError::Validation("display_name is required".into()));
    }
    validate_display_name(display_name)?;
    let generated_password = random_password();
    let token = Uuid::new_v4().to_string();
    let result: Value = rpc
        .call(
            "letsorder_auth_register",
            &json!({
                "p_user_id": Uuid::new_v4(),
                "p_username_base": slugify_username(display_name),
                "p_display_name": display_name,
                "p_password_hash": hash_password(&generated_password).await?,
                "p_token": token,
                "p_expires_at": Utc::now() + Duration::hours(48),
                "p_participant_id": Uuid::new_v4(),
                "p_gathering_id": payload.gathering_id,
                "p_invite_code": payload.invite_code,
            }),
        )
        .await?;
    if result.get("error").and_then(Value::as_str) == Some("gathering_not_found") {
        return Err(AppError::NotFound);
    }
    let registered: RegistrationResult = serde_json::from_value(result).map_err(|error| {
        tracing::error!(%error, "invalid CloudBase registration response");
        AppError::Cloudbase
    })?;
    Ok(AuthResponse {
        user: registered.user,
        token: registered.token,
        generated_password: Some(generated_password),
        participant: registered.participant,
    })
}

pub async fn me(rpc: &CloudbaseRpc, token: &str) -> AppResult<User> {
    rpc.call::<_, Option<User>>(
        "letsorder_auth_user_from_token",
        &json!({ "p_token": token.trim() }),
    )
    .await?
    .ok_or(AppError::Unauthorized)
}

pub async fn logout(rpc: &CloudbaseRpc, token: &str) -> AppResult<()> {
    let _: bool = rpc
        .call("letsorder_auth_logout", &json!({ "p_token": token.trim() }))
        .await?;
    Ok(())
}

fn account_changes(display_name: Option<&str>, password: Option<&str>) -> AppResult<()> {
    if let Some(name) = display_name.map(str::trim).filter(|name| !name.is_empty()) {
        validate_display_name(name)?;
    }
    if let Some(password) = password
        && password.len() < 8
    {
        return Err(AppError::Validation(
            "password must be at least 8 characters".into(),
        ));
    }
    Ok(())
}

pub async fn update_account(
    rpc: &CloudbaseRpc,
    token: &str,
    payload: UpdateAccountRequest,
) -> AppResult<User> {
    account_changes(payload.display_name.as_deref(), payload.password.as_deref())?;
    let password_hash = match payload.password.as_deref() {
        Some(password) if !password.is_empty() => Some(hash_password(password).await?),
        _ => None,
    };
    let result: Value = rpc
        .call(
            "letsorder_auth_update_account",
            &json!({
                "p_token": token,
                "p_display_name": payload.display_name,
                "p_password_hash": password_hash,
            }),
        )
        .await?;
    decode(result)
}

pub async fn list_members(rpc: &CloudbaseRpc, token: &str) -> AppResult<Vec<User>> {
    let result: Value = rpc
        .call("letsorder_auth_list_members", &json!({ "p_token": token }))
        .await?;
    decode(result)
}

pub async fn update_member(
    rpc: &CloudbaseRpc,
    token: &str,
    user_id: Uuid,
    payload: UpdateMemberRequest,
) -> AppResult<User> {
    account_changes(payload.display_name.as_deref(), payload.password.as_deref())?;
    let password_hash = match payload.password.as_deref() {
        Some(password) if !password.is_empty() => Some(hash_password(password).await?),
        _ => None,
    };
    let result: Value = rpc
        .call(
            "letsorder_auth_update_member",
            &json!({
                "p_token": token,
                "p_user_id": user_id,
                "p_display_name": payload.display_name,
                "p_password_hash": password_hash,
            }),
        )
        .await?;
    decode(result)
}

pub async fn reconcile_system_admin_credential(
    rpc: &CloudbaseRpc,
    admin_password: &str,
) -> AppResult<bool> {
    let lookup: Option<LoginLookup> = rpc
        .call(
            "letsorder_auth_lookup",
            &json!({ "p_username": "suite-admin" }),
        )
        .await?;
    if let Some(lookup) = lookup
        && verify_password(admin_password, &lookup.password_hash).await?
        && lookup.password_hash.starts_with("$argon2")
    {
        return Ok(false);
    }
    rpc.call(
        "letsorder_auth_reconcile_admin",
        &json!({ "p_password_hash": hash_password(admin_password).await? }),
    )
    .await
    .map_err(Into::into)
}

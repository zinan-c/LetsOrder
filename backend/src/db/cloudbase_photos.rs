use std::{io::ErrorKind, path::Path};

use axum::extract::Multipart;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    errors::{AppError, AppResult},
    models::Photo,
    services::gathering_service::{
        MAX_PHOTO_BYTES, detect_image_extension, map_multipart_error,
        validate_photo_in_blocking_pool,
    },
    storage,
};

use super::{
    cloudbase_gatherings::{decode, sync_expired_by_id},
    cloudbase_rpc::CloudbaseRpc,
};

const FILE_PREFIX: &str = "/resources/uploads/";

pub async fn list(rpc: &CloudbaseRpc, token: &str, gathering_id: Uuid) -> AppResult<Vec<Photo>> {
    sync_expired_by_id(rpc, token, gathering_id).await?;
    if let Err(error) = cleanup_deleted(rpc, 20).await {
        tracing::warn!(%error, "deferred photo cleanup failed");
    }
    let value: Value = rpc
        .call(
            "letsorder_photo_list",
            &json!({
                "p_token": token, "p_gathering_id": gathering_id,
            }),
        )
        .await?;
    decode(value)
}

pub async fn upload(
    rpc: &CloudbaseRpc,
    token: &str,
    gathering_id: Uuid,
    mut multipart: Multipart,
) -> AppResult<Photo> {
    let mut caption = None;
    let mut file_name = None;
    let mut file_bytes = None;
    while let Some(field) = multipart.next_field().await.map_err(map_multipart_error)? {
        match field.name().unwrap_or_default() {
            "caption" => caption = Some(field.text().await.map_err(map_multipart_error)?),
            "file" => {
                file_name = field.file_name().map(ToOwned::to_owned);
                file_bytes = Some(field.bytes().await.map_err(map_multipart_error)?.to_vec());
            }
            _ => {}
        }
    }
    let bytes = file_bytes.ok_or_else(|| AppError::Validation("file is required".into()))?;
    if bytes.len() > MAX_PHOTO_BYTES {
        return Err(AppError::PayloadTooLarge);
    }
    let bytes = validate_photo_in_blocking_pool(bytes).await?;
    let detected = detect_image_extension(&bytes)
        .ok_or_else(|| AppError::Validation("unsupported or invalid image".into()))?;
    let requested = file_name
        .as_deref()
        .and_then(|name| Path::new(name).extension())
        .and_then(|extension| extension.to_str())
        .map(str::to_lowercase);
    let extension = match requested.as_deref() {
        Some("jpg" | "jpeg") if detected == "jpg" => requested.unwrap(),
        Some(value) if value == detected => value.to_string(),
        Some(_) => {
            return Err(AppError::Validation(
                "file extension does not match image content".into(),
            ));
        }
        None => detected.to_string(),
    };
    let photo_id = Uuid::new_v4();
    let stored_name = format!("{}.{}", photo_id.simple(), extension);
    let file_url = format!("{FILE_PREFIX}{stored_name}");
    let upload_dir = storage::upload_dir();
    let staging_dir = upload_dir.join(".staging");
    tokio::fs::create_dir_all(&staging_dir)
        .await
        .map_err(|error| AppError::Validation(format!("could not create upload dir: {error}")))?;
    let staging_path = staging_dir.join(format!("{}.part", photo_id.simple()));
    let final_path = upload_dir.join(stored_name);
    tokio::fs::write(&staging_path, bytes)
        .await
        .map_err(|error| AppError::Validation(format!("could not write upload file: {error}")))?;
    if let Err(error) = tokio::fs::rename(&staging_path, &final_path).await {
        let _ = tokio::fs::remove_file(&staging_path).await;
        return Err(AppError::Validation(format!(
            "could not store upload file: {error}"
        )));
    }
    let trimmed = caption
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Image");
    let result: AppResult<Photo> = async {
        let value: Value = rpc
            .call(
                "letsorder_photo_create",
                &json!({
                    "p_token": token,
                    "p_gathering_id": gathering_id,
                    "p_photo_id": photo_id,
                    "p_file_url": file_url,
                    "p_caption": trimmed,
                    "p_log_id": Uuid::new_v4(),
                }),
            )
            .await?;
        decode(value)
    }
    .await;
    if result.is_err() {
        if let Err(error) = tokio::fs::remove_file(&final_path).await {
            tracing::warn!(path = %final_path.display(), %error, "failed to remove photo after RPC error");
        }
    }
    result
}

pub async fn can_read(rpc: &CloudbaseRpc, token: &str, file_url: &str) -> AppResult<bool> {
    rpc.call(
        "letsorder_photo_access",
        &json!({
            "p_token": token, "p_file_url": file_url,
        }),
    )
    .await
    .map_err(Into::into)
}

pub async fn update_caption(
    rpc: &CloudbaseRpc,
    token: &str,
    photo_id: Uuid,
    caption: &str,
) -> AppResult<Photo> {
    let value: Value = rpc
        .call(
            "letsorder_photo_update_caption",
            &json!({
                "p_token": token,
                "p_photo_id": photo_id,
                "p_caption": caption,
                "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    decode(value)
}

pub async fn delete(rpc: &CloudbaseRpc, token: &str, photo_id: Uuid) -> AppResult<Photo> {
    let value: Value = rpc
        .call(
            "letsorder_photo_delete",
            &json!({
                "p_token": token, "p_photo_id": photo_id, "p_log_id": Uuid::new_v4(),
            }),
        )
        .await?;
    let photo: Photo = decode(value)?;
    if let Some(path) = path_for_file_url(&photo.file_url) {
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(%error, photo_id = %photo.id, "photo file deletion queued for retry");
                return Ok(photo);
            }
        }
        if let Err(error) = rpc
            .call::<_, bool>(
                "letsorder_photo_purge_deleted",
                &json!({ "p_photo_id": photo.id }),
            )
            .await
        {
            tracing::warn!(%error, photo_id = %photo.id, "photo tombstone cleanup queued for retry");
        }
    }
    Ok(photo)
}

#[derive(Deserialize)]
struct DeletedFile {
    id: Uuid,
    file_url: String,
}

pub async fn cleanup_deleted(rpc: &CloudbaseRpc, limit: i32) -> AppResult<usize> {
    let files: Vec<DeletedFile> = rpc
        .call(
            "letsorder_photo_deleted_files",
            &json!({
                "p_limit": limit,
            }),
        )
        .await?;
    let mut cleaned = 0;
    for file in files {
        let Some(path) = path_for_file_url(&file.file_url) else {
            tracing::warn!(photo_id = %file.id, "invalid stored photo path");
            continue;
        };
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(photo_id = %file.id, %error, "failed to clean deleted photo file");
                continue;
            }
        }
        let purged: bool = rpc
            .call(
                "letsorder_photo_purge_deleted",
                &json!({
                    "p_photo_id": file.id,
                }),
            )
            .await?;
        cleaned += usize::from(purged);
    }
    Ok(cleaned)
}

fn path_for_file_url(file_url: &str) -> Option<std::path::PathBuf> {
    let filename = file_url.strip_prefix(FILE_PREFIX)?;
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return None;
    }
    Some(storage::upload_dir().join(filename))
}

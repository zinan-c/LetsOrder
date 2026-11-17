use std::{
    path::Path,
    sync::{Arc, LazyLock},
};

use axum::{
    extract::{Multipart, multipart::MultipartError},
    http::StatusCode,
};
use chrono::Utc;
use image::ImageReader;
use tokio::{io::AsyncWriteExt, sync::Semaphore};
use uuid::Uuid;

use crate::{
    db::DbPool,
    errors::{AppError, AppResult},
    models::{Photo, PhotoRow, User},
};

use super::common::{
    ensure_participant_in_gathering, ensure_user_is_admin, get_gathering_by_id, get_photo_by_id,
    get_photo_by_id_tx, insert_activity_log_tx, resource_dir,
};

pub const MAX_PHOTO_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_PHOTO_REQUEST_BYTES: usize = MAX_PHOTO_BYTES + 1024 * 1024;
const MAX_PHOTO_DIMENSION: u32 = 12_000;
const MAX_PHOTO_PIXELS: u64 = 24_000_000;
const MAX_CONCURRENT_IMAGE_DECODES: usize = 2;
static IMAGE_PROCESSING_SLOTS: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(MAX_CONCURRENT_IMAGE_DECODES)));

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PhotoPersistenceStage {
    Begin,
    PhotoInsert,
    FilePromote,
    ActivityInsert,
    Commit,
}

struct NewPhotoMetadata {
    photo_id: Uuid,
    gathering_id: Uuid,
    uploaded_by: Uuid,
    file_url: String,
    caption: String,
    created_at: chrono::DateTime<Utc>,
}

pub async fn list_photos(pool: &DbPool, gathering_id: Uuid) -> AppResult<Vec<Photo>> {
    let gathering = get_gathering_by_id(pool, gathering_id).await?;
    if gathering.status != "locked" && gathering.status != "archived" {
        return Err(AppError::Forbidden);
    }

    let rows = sqlx::query_as::<_, PhotoRow>(
        r#"
        SELECT id, gathering_id, uploaded_by, file_url, thumbnail_url, caption,
               taken_at, created_at, updated_at
        FROM photos
        WHERE gathering_id = $1 AND deleted_at IS NULL
        ORDER BY created_at DESC
        "#,
    )
    .bind(gathering_id.to_string())
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(TryInto::try_into).collect()
}

pub async fn upload_photo(
    pool: &DbPool,
    gathering_id: Uuid,
    uploaded_by: Uuid,
    mut multipart: Multipart,
) -> AppResult<Photo> {
    let gathering = get_gathering_by_id(pool, gathering_id).await?;
    if gathering.status != "locked" || !gathering.is_locked {
        return Err(AppError::Forbidden);
    }
    ensure_participant_in_gathering(pool, gathering_id, uploaded_by).await?;
    let mut caption: Option<String> = None;
    let mut file_name: Option<String> = None;
    let mut file_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart.next_field().await.map_err(map_multipart_error)? {
        let field_name = field.name().unwrap_or_default().to_string();

        match field_name.as_str() {
            "caption" => {
                caption = Some(field.text().await.map_err(map_multipart_error)?);
            }
            "file" => {
                file_name = field.file_name().map(ToOwned::to_owned);
                file_bytes = Some(field.bytes().await.map_err(map_multipart_error)?.to_vec());
            }
            _ => {}
        }
    }

    let file_bytes = file_bytes.ok_or_else(|| AppError::Validation("file is required".into()))?;
    if file_bytes.len() > MAX_PHOTO_BYTES {
        return Err(AppError::PayloadTooLarge);
    }
    let file_bytes = validate_photo_in_blocking_pool(file_bytes).await?;

    let requested_extension = file_name
        .as_deref()
        .and_then(|name| Path::new(name).extension())
        .and_then(|extension| extension.to_str())
        .map(str::to_lowercase);
    let detected_extension = detect_image_extension(&file_bytes)
        .ok_or_else(|| AppError::Validation("unsupported or invalid image".to_string()))?;
    let extension = match requested_extension.as_deref() {
        Some("jpg" | "jpeg") if detected_extension == "jpg" => requested_extension.unwrap(),
        Some(extension) if extension == detected_extension => extension.to_string(),
        Some(_) => {
            return Err(AppError::Validation(
                "file extension does not match image content".to_string(),
            ));
        }
        None => detected_extension.to_string(),
    };
    let now = Utc::now();
    let photo_id = Uuid::new_v4();
    let stored_file_name = format!("{}.{}", photo_id.simple(), extension);
    let resource_dir = resource_dir();
    let upload_dir = Path::new(&resource_dir).join("uploads");
    let staging_dir = upload_dir.join(".staging");
    tokio::fs::create_dir_all(&staging_dir)
        .await
        .map_err(|error| AppError::Validation(format!("could not create upload dir: {error}")))?;

    let staging_path = staging_dir.join(format!("{}.part", photo_id.simple()));
    let final_path = upload_dir.join(&stored_file_name);
    let mut file = tokio::fs::File::create(&staging_path)
        .await
        .map_err(|error| AppError::Validation(format!("could not create upload file: {error}")))?;
    if let Err(error) = file.write_all(&file_bytes).await {
        let _ = tokio::fs::remove_file(&staging_path).await;
        return Err(AppError::Validation(format!(
            "could not write upload file: {error}"
        )));
    }
    drop(file);

    let file_url = format!("/resources/uploads/{stored_file_name}");
    let caption = caption
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Image")
        .to_string();
    let metadata = NewPhotoMetadata {
        photo_id,
        gathering_id,
        uploaded_by,
        file_url,
        caption,
        created_at: now,
    };

    persist_photo_with_compensation(pool, &metadata, &staging_path, &final_path, None).await?;

    get_photo_by_id(pool, photo_id).await
}

fn map_multipart_error(error: MultipartError) -> AppError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        AppError::PayloadTooLarge
    } else {
        AppError::Validation(format!("invalid multipart payload: {error}"))
    }
}

async fn validate_photo_in_blocking_pool(file_bytes: Vec<u8>) -> AppResult<Vec<u8>> {
    let permit = IMAGE_PROCESSING_SLOTS
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| AppError::Validation("image processor is unavailable".to_string()))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        validate_photo_bytes(file_bytes)
    })
    .await
    .map_err(|error| AppError::Validation(format!("image validation failed: {error}")))?
}

fn validate_photo_bytes(file_bytes: Vec<u8>) -> AppResult<Vec<u8>> {
    let reader = ImageReader::new(std::io::Cursor::new(&file_bytes))
        .with_guessed_format()
        .map_err(|_| AppError::Validation("unsupported or invalid image".to_string()))?;
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| AppError::Validation("unsupported or invalid image".to_string()))?;
    validate_photo_dimensions(width, height)?;

    ImageReader::new(std::io::Cursor::new(&file_bytes))
        .with_guessed_format()
        .map_err(|_| AppError::Validation("unsupported or invalid image".to_string()))?
        .decode()
        .map_err(|_| AppError::Validation("unsupported or invalid image".to_string()))?;

    Ok(file_bytes)
}

fn validate_photo_dimensions(width: u32, height: u32) -> AppResult<()> {
    let pixel_count = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or_else(|| AppError::Validation("image dimensions are not supported".to_string()))?;
    if width == 0
        || height == 0
        || width > MAX_PHOTO_DIMENSION
        || height > MAX_PHOTO_DIMENSION
        || pixel_count > MAX_PHOTO_PIXELS
    {
        return Err(AppError::Validation(
            "image dimensions are not supported".to_string(),
        ));
    }
    Ok(())
}

async fn persist_photo_with_compensation(
    pool: &DbPool,
    metadata: &NewPhotoMetadata,
    staging_path: &Path,
    final_path: &Path,
    failure_stage: Option<PhotoPersistenceStage>,
) -> AppResult<()> {
    let result = persist_photo(pool, metadata, staging_path, final_path, failure_stage).await;
    if let Err(error) = result {
        for path in [staging_path, final_path] {
            if let Err(cleanup_error) = tokio::fs::remove_file(path).await
                && cleanup_error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(
                    path = %path.display(),
                    error = %cleanup_error,
                    "failed to remove upload after persistence error"
                );
            }
        }
        return Err(error);
    }

    Ok(())
}

async fn persist_photo(
    pool: &DbPool,
    metadata: &NewPhotoMetadata,
    staging_path: &Path,
    final_path: &Path,
    failure_stage: Option<PhotoPersistenceStage>,
) -> AppResult<()> {
    inject_photo_persistence_failure(failure_stage, PhotoPersistenceStage::Begin)?;
    let mut transaction = pool.begin().await?;

    inject_photo_persistence_failure(failure_stage, PhotoPersistenceStage::PhotoInsert)?;
    let result = sqlx::query(
        r#"
        INSERT INTO photos (
            id, gathering_id, uploaded_by, file_url, thumbnail_url, caption,
            created_at, updated_at
        )
        SELECT $1, g.id, p.id, $2, NULL, $3, $4, $5
        FROM gatherings g
        JOIN participants p ON p.gathering_id = g.id AND p.id = $6
        WHERE g.id = $7
          AND g.status = 'locked'
          AND g.is_locked = true
        "#,
    )
    .bind(metadata.photo_id.to_string())
    .bind(&metadata.file_url)
    .bind(&metadata.caption)
    .bind(metadata.created_at)
    .bind(metadata.created_at)
    .bind(metadata.uploaded_by.to_string())
    .bind(metadata.gathering_id.to_string())
    .execute(&mut *transaction)
    .await?;

    if result.rows_affected() == 0 {
        transaction.rollback().await?;
        return Err(AppError::Forbidden);
    }

    inject_photo_persistence_failure(failure_stage, PhotoPersistenceStage::FilePromote)?;
    tokio::fs::rename(staging_path, final_path)
        .await
        .map_err(|error| AppError::Validation(format!("could not store upload file: {error}")))?;

    inject_photo_persistence_failure(failure_stage, PhotoPersistenceStage::ActivityInsert)?;
    insert_activity_log_tx(
        &mut transaction,
        metadata.gathering_id,
        Some(metadata.uploaded_by),
        "photo_uploaded",
        "photo",
        Some(metadata.photo_id),
        Some(serde_json::json!({ "file_url": metadata.file_url }).to_string()),
    )
    .await?;

    inject_photo_persistence_failure(failure_stage, PhotoPersistenceStage::Commit)?;
    transaction.commit().await?;
    Ok(())
}

fn inject_photo_persistence_failure(
    failure_stage: Option<PhotoPersistenceStage>,
    current_stage: PhotoPersistenceStage,
) -> AppResult<()> {
    if failure_stage == Some(current_stage) {
        return Err(AppError::Validation(format!(
            "injected photo persistence failure at {current_stage:?}"
        )));
    }

    Ok(())
}

fn detect_image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("png");
    }

    if bytes.starts_with(b"\xff\xd8\xff") && bytes.ends_with(b"\xff\xd9") {
        return Some("jpg");
    }

    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }

    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("gif");
    }

    None
}

pub async fn update_photo_caption(
    pool: &DbPool,
    photo_id: Uuid,
    caption: String,
    actor: &User,
) -> AppResult<Photo> {
    ensure_user_is_admin(actor)?;
    let mut transaction = pool.begin().await?;
    let current = get_photo_by_id_tx(&mut transaction, photo_id).await?;
    let now = Utc::now();
    let caption = caption.trim();
    let caption = if caption.is_empty() { "Image" } else { caption };

    sqlx::query(
        r#"
        UPDATE photos
        SET caption = $1, updated_at = $2
        WHERE id = $3 AND deleted_at IS NULL
        "#,
    )
    .bind(caption)
    .bind(now)
    .bind(photo_id.to_string())
    .execute(&mut *transaction)
    .await?;

    insert_activity_log_tx(
        &mut transaction,
        current.gathering_id,
        None,
        "photo_caption_updated",
        "photo",
        Some(photo_id),
        Some(format!(
            "caption: {} -> {}",
            current.caption.unwrap_or_else(|| "Image".to_string()),
            caption
        )),
    )
    .await?;

    let photo = get_photo_by_id_tx(&mut transaction, photo_id).await?;
    transaction.commit().await?;
    Ok(photo)
}

pub async fn delete_photo(pool: &DbPool, photo_id: Uuid, actor: &User) -> AppResult<Photo> {
    ensure_user_is_admin(actor)?;
    let mut transaction = pool.begin().await?;
    let photo = get_photo_by_id_tx(&mut transaction, photo_id).await?;
    let now = Utc::now();

    sqlx::query(
        r#"
        UPDATE photos
        SET deleted_at = $1, updated_at = $2
        WHERE id = $3 AND deleted_at IS NULL
        "#,
    )
    .bind(now)
    .bind(now)
    .bind(photo_id.to_string())
    .execute(&mut *transaction)
    .await?;

    insert_activity_log_tx(
        &mut transaction,
        photo.gathering_id,
        None,
        "photo_deleted",
        "photo",
        Some(photo_id),
        photo
            .caption
            .clone()
            .map(|caption| format!("caption: {caption}")),
    )
    .await?;
    transaction.commit().await?;

    if let Err(error) = cleanup_deleted_photo_file(pool, photo_id, Path::new(&resource_dir())).await
    {
        tracing::warn!(photo_id = %photo_id, error = %error, "photo file deletion queued for retry");
    }

    Ok(photo)
}

pub async fn cleanup_deleted_photo_files(pool: &DbPool, limit: i64) -> AppResult<usize> {
    cleanup_deleted_photo_files_in(pool, limit, Path::new(&resource_dir())).await
}

async fn cleanup_deleted_photo_files_in(
    pool: &DbPool,
    limit: i64,
    resource_root: &Path,
) -> AppResult<usize> {
    let candidates = sqlx::query_as::<_, (String,)>(
        r#"
        SELECT id
        FROM photos
        WHERE deleted_at IS NOT NULL
        ORDER BY deleted_at ASC
        LIMIT $1
        "#,
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let mut cleaned = 0;

    for (photo_id,) in candidates {
        let photo_id = Uuid::parse_str(&photo_id)
            .map_err(|error| AppError::Validation(format!("invalid photo id: {error}")))?;
        cleaned += usize::from(cleanup_deleted_photo_file(pool, photo_id, resource_root).await?);
    }

    Ok(cleaned)
}

async fn cleanup_deleted_photo_file(
    pool: &DbPool,
    photo_id: Uuid,
    resource_root: &Path,
) -> AppResult<bool> {
    let file_url: Option<(String,)> =
        sqlx::query_as("SELECT file_url FROM photos WHERE id = $1 AND deleted_at IS NOT NULL")
            .bind(photo_id.to_string())
            .fetch_optional(pool)
            .await?;
    let Some((file_url,)) = file_url else {
        return Ok(false);
    };

    let Some(relative_path) = file_url.strip_prefix("/resources/") else {
        tracing::warn!(%photo_id, file_url, "deleted photo has an invalid resource path");
        return Ok(false);
    };
    let file_path = resource_root.join(relative_path);
    match tokio::fs::remove_file(&file_path).await {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(
                %photo_id,
                path = %file_path.display(),
                error = %error,
                "failed to delete photo file; will retry"
            );
            return Ok(false);
        }
    }

    let result = sqlx::query("DELETE FROM photos WHERE id = $1 AND deleted_at IS NOT NULL")
        .bind(photo_id.to_string())
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use tokio::io::AsyncWriteExt;
    use uuid::Uuid;

    use crate::{db, errors::AppError, models::User};

    use super::{
        MAX_PHOTO_PIXELS, NewPhotoMetadata, PhotoPersistenceStage, cleanup_deleted_photo_files_in,
        delete_photo, persist_photo_with_compensation, update_photo_caption,
        validate_photo_dimensions,
    };

    #[test]
    fn rejects_images_over_the_decoded_pixel_budget() {
        assert!(validate_photo_dimensions(4_000, 6_000).is_ok());
        assert_eq!(4_000_u64 * 6_000, MAX_PHOTO_PIXELS);
        assert!(validate_photo_dimensions(4_001, 6_000).is_err());
        assert!(validate_photo_dimensions(12_001, 1).is_err());
        assert!(validate_photo_dimensions(0, 1).is_err());
    }

    #[tokio::test]
    async fn database_failures_at_every_stage_remove_the_new_upload() {
        let database_path = format!("/tmp/letsorder-photo-test-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        let gathering_id = Uuid::new_v4();
        let participant_id = Uuid::new_v4();
        let now = Utc::now();

        sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, invite_code, status, is_locked, expires_at, created_at, updated_at
            )
            VALUES ($1, 'Photo compensation', $2, 'locked', true, $3, $4, $5)
            "#,
        )
        .bind(gathering_id.to_string())
        .bind(format!("photo-{}", gathering_id.simple()))
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("gathering should insert");
        sqlx::query(
            r#"
            INSERT INTO participants (
                id, gathering_id, display_name, role, access_token_hash,
                joined_at, created_at, updated_at
            )
            VALUES ($1, $2, 'Photo Tester', 'participant', '', $3, $4, $5)
            "#,
        )
        .bind(participant_id.to_string())
        .bind(gathering_id.to_string())
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("participant should insert");

        for stage in [
            PhotoPersistenceStage::Begin,
            PhotoPersistenceStage::PhotoInsert,
            PhotoPersistenceStage::FilePromote,
            PhotoPersistenceStage::ActivityInsert,
            PhotoPersistenceStage::Commit,
        ] {
            let photo_id = Uuid::new_v4();
            let staging_path = std::env::temp_dir().join(format!("letsorder-{photo_id}.part"));
            let final_path = std::env::temp_dir().join(format!("letsorder-{photo_id}.png"));
            let mut file = tokio::fs::File::create(&staging_path)
                .await
                .expect("temporary upload should create");
            file.write_all(b"test upload")
                .await
                .expect("temporary upload should write");
            drop(file);
            let metadata = NewPhotoMetadata {
                photo_id,
                gathering_id,
                uploaded_by: participant_id,
                file_url: format!("/resources/uploads/{photo_id}.png"),
                caption: "Test photo".to_string(),
                created_at: Utc::now(),
            };

            let result = persist_photo_with_compensation(
                &pool,
                &metadata,
                &staging_path,
                &final_path,
                Some(stage),
            )
            .await;
            assert!(result.is_err(), "{stage:?} failure should surface");
            assert!(
                !staging_path.exists() && !final_path.exists(),
                "{stage:?} failure should remove staged and final uploads"
            );

            let photo_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM photos WHERE id = $1")
                .bind(photo_id.to_string())
                .fetch_one(&pool)
                .await
                .expect("photo count should query");
            assert_eq!(photo_count.0, 0, "{stage:?} failure should roll back");
        }
    }

    #[tokio::test]
    async fn photo_waiting_on_reopen_rechecks_the_locked_phase_and_removes_staging() {
        let database_path = format!("/tmp/letsorder-photo-race-test-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        let gathering_id = Uuid::new_v4();
        let participant_id = Uuid::new_v4();
        let photo_id = Uuid::new_v4();
        let now = Utc::now();

        sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, invite_code, status, is_locked, expires_at, created_at, updated_at
            )
            VALUES ($1, 'Photo race', $2, 'locked', true, $3, $4, $5)
            "#,
        )
        .bind(gathering_id.to_string())
        .bind(format!("photo-race-{}", gathering_id.simple()))
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("gathering should insert");
        sqlx::query(
            r#"
            INSERT INTO participants (
                id, gathering_id, display_name, role, access_token_hash,
                joined_at, created_at, updated_at
            )
            VALUES ($1, $2, 'Photo Race Tester', 'participant', '', $3, $4, $5)
            "#,
        )
        .bind(participant_id.to_string())
        .bind(gathering_id.to_string())
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("participant should insert");

        let staging_path = std::env::temp_dir().join(format!("letsorder-{photo_id}.part"));
        let final_path = std::env::temp_dir().join(format!("letsorder-{photo_id}.png"));
        let mut file = tokio::fs::File::create(&staging_path)
            .await
            .expect("staged upload should create");
        file.write_all(b"test upload")
            .await
            .expect("staged upload should write");
        drop(file);
        let metadata = NewPhotoMetadata {
            photo_id,
            gathering_id,
            uploaded_by: participant_id,
            file_url: format!("/resources/uploads/{photo_id}.png"),
            caption: "Race photo".to_string(),
            created_at: now,
        };

        let mut reopen_transaction = pool.begin().await.expect("reopen should begin");
        sqlx::query(
            "UPDATE gatherings SET status = 'active', is_locked = false, locked_at = NULL WHERE id = $1",
        )
        .bind(gathering_id.to_string())
        .execute(&mut *reopen_transaction)
        .await
        .expect("gathering should reopen inside transaction");

        let persistence_pool = pool.clone();
        let task_staging_path = staging_path.clone();
        let task_final_path = final_path.clone();
        let persistence_task = tokio::spawn(async move {
            persist_photo_with_compensation(
                &persistence_pool,
                &metadata,
                &task_staging_path,
                &task_final_path,
                None,
            )
            .await
        });

        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        reopen_transaction
            .commit()
            .await
            .expect("reopen should commit");
        let result = persistence_task
            .await
            .expect("photo persistence task should complete");
        assert!(matches!(result, Err(AppError::Forbidden)));
        assert!(!staging_path.exists());
        assert!(!final_path.exists());

        let photo_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM photos WHERE id = $1")
            .bind(photo_id.to_string())
            .fetch_one(&pool)
            .await
            .expect("photo count should query");
        let activity_count: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM activity_logs WHERE gathering_id = $1 AND action = 'photo_uploaded'",
        )
        .bind(gathering_id.to_string())
        .fetch_one(&pool)
        .await
        .expect("activity count should query");
        assert_eq!(photo_count.0, 0);
        assert_eq!(activity_count.0, 0);
    }

    #[tokio::test]
    async fn photo_metadata_changes_roll_back_when_activity_logging_fails() {
        let database_path = format!("/tmp/letsorder-photo-atomic-test-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        let gathering_id = Uuid::new_v4();
        let participant_id = Uuid::new_v4();
        let photo_id = Uuid::new_v4();
        let admin_id = Uuid::new_v4();
        let now = Utc::now();

        sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, invite_code, status, is_locked, expires_at, created_at, updated_at
            )
            VALUES ($1, 'Photo metadata atomicity', $2, 'locked', true, $3, $4, $5)
            "#,
        )
        .bind(gathering_id.to_string())
        .bind(format!("photo-atomic-{}", gathering_id.simple()))
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("gathering should insert");
        sqlx::query(
            r#"
            INSERT INTO participants (
                id, gathering_id, display_name, role, access_token_hash,
                joined_at, created_at, updated_at
            )
            VALUES ($1, $2, 'Photo Owner', 'participant', '', $3, $4, $5)
            "#,
        )
        .bind(participant_id.to_string())
        .bind(gathering_id.to_string())
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("participant should insert");
        sqlx::query(
            r#"
            INSERT INTO photos (
                id, gathering_id, uploaded_by, file_url, caption, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, 'Original caption', $5, $6)
            "#,
        )
        .bind(photo_id.to_string())
        .bind(gathering_id.to_string())
        .bind(participant_id.to_string())
        .bind(format!("/resources/uploads/{photo_id}.png"))
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("photo should insert");
        let admin = User {
            id: admin_id,
            username: "atomic-admin".to_string(),
            display_name: "Atomic Admin".to_string(),
            role: "admin".to_string(),
            created_at: now,
            updated_at: now,
        };

        sqlx::query(
            r#"
            CREATE TRIGGER fail_photo_activity
            BEFORE INSERT ON activity_logs
            WHEN NEW.action IN ('photo_caption_updated', 'photo_deleted')
            BEGIN
                SELECT RAISE(FAIL, 'injected activity failure');
            END
            "#,
        )
        .execute(&pool)
        .await
        .expect("failure trigger should create");

        let caption_result =
            update_photo_caption(&pool, photo_id, "Changed caption".to_string(), &admin).await;
        assert!(matches!(caption_result, Err(AppError::Database(_))));
        let after_caption: (String, Option<chrono::DateTime<Utc>>) =
            sqlx::query_as("SELECT caption, deleted_at FROM photos WHERE id = $1")
                .bind(photo_id.to_string())
                .fetch_one(&pool)
                .await
                .expect("photo should query");
        assert_eq!(after_caption.0, "Original caption");
        assert!(after_caption.1.is_none());

        let delete_result = delete_photo(&pool, photo_id, &admin).await;
        assert!(matches!(delete_result, Err(AppError::Database(_))));
        let after_delete: (String, Option<chrono::DateTime<Utc>>) =
            sqlx::query_as("SELECT caption, deleted_at FROM photos WHERE id = $1")
                .bind(photo_id.to_string())
                .fetch_one(&pool)
                .await
                .expect("photo should query");
        assert_eq!(after_delete.0, "Original caption");
        assert!(after_delete.1.is_none());
    }

    #[tokio::test]
    async fn deleted_photo_files_are_removed_before_tombstones_are_purged() {
        let database_path = format!("/tmp/letsorder-photo-cleanup-test-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        let gathering_id = Uuid::new_v4();
        let participant_id = Uuid::new_v4();
        let photo_id = Uuid::new_v4();
        let now = Utc::now();
        let resource_root =
            std::env::temp_dir().join(format!("letsorder-photo-cleanup-{photo_id}"));
        let upload_dir = resource_root.join("uploads");
        let file_path = upload_dir.join(format!("{photo_id}.png"));
        tokio::fs::create_dir_all(&upload_dir)
            .await
            .expect("upload directory should create");
        tokio::fs::write(&file_path, b"photo")
            .await
            .expect("photo file should write");

        sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, invite_code, status, is_locked, expires_at, created_at, updated_at
            )
            VALUES ($1, 'Photo cleanup', $2, 'locked', true, $3, $4, $5)
            "#,
        )
        .bind(gathering_id.to_string())
        .bind(format!("photo-cleanup-{}", gathering_id.simple()))
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("gathering should insert");
        sqlx::query(
            r#"
            INSERT INTO participants (
                id, gathering_id, display_name, role, access_token_hash,
                joined_at, created_at, updated_at
            )
            VALUES ($1, $2, 'Cleanup Owner', 'participant', '', $3, $4, $5)
            "#,
        )
        .bind(participant_id.to_string())
        .bind(gathering_id.to_string())
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("participant should insert");
        sqlx::query(
            r#"
            INSERT INTO photos (
                id, gathering_id, uploaded_by, file_url, caption,
                created_at, updated_at, deleted_at
            )
            VALUES ($1, $2, $3, $4, 'Deleted photo', $5, $6, $7)
            "#,
        )
        .bind(photo_id.to_string())
        .bind(gathering_id.to_string())
        .bind(participant_id.to_string())
        .bind(format!("/resources/uploads/{photo_id}.png"))
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("deleted photo should insert");

        let cleaned = cleanup_deleted_photo_files_in(&pool, 10, &resource_root)
            .await
            .expect("deleted photo cleanup should succeed");
        assert_eq!(cleaned, 1);
        assert!(!file_path.exists());
        let photo_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM photos WHERE id = $1")
            .bind(photo_id.to_string())
            .fetch_one(&pool)
            .await
            .expect("photo count should query");
        assert_eq!(photo_count.0, 0);

        tokio::fs::remove_dir_all(&resource_root)
            .await
            .expect("temporary resource directory should remove");
    }
}

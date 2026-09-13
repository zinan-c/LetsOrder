use std::path::Path;

use axum::extract::Multipart;
use chrono::Utc;
use image::{GenericImageView, ImageReader};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::{
    db::DbPool,
    errors::{AppError, AppResult},
    models::{Photo, PhotoRow, User},
};

use super::common::{
    ensure_participant_in_gathering, ensure_user_is_admin, get_gathering_by_id, get_photo_by_id,
    insert_activity_log, insert_activity_log_tx, resource_dir,
};

pub const MAX_PHOTO_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_PHOTO_REQUEST_BYTES: usize = MAX_PHOTO_BYTES + 1024 * 1024;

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
    if gathering.status != "locked" || !gathering.is_locked {
        return Err(AppError::Forbidden);
    }

    let rows = sqlx::query_as::<_, PhotoRow>(
        r#"
        SELECT id, gathering_id, uploaded_by, file_url, thumbnail_url, caption,
               taken_at, created_at, updated_at
        FROM photos
        WHERE gathering_id = ?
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
    if !gathering.is_locked {
        return Err(AppError::Forbidden);
    }
    ensure_participant_in_gathering(pool, gathering_id, uploaded_by).await?;
    let mut caption: Option<String> = None;
    let mut file_name: Option<String> = None;
    let mut file_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| AppError::Validation(format!("invalid multipart payload: {error}")))?
    {
        let field_name = field.name().unwrap_or_default().to_string();

        match field_name.as_str() {
            "caption" => {
                caption = Some(field.text().await.map_err(|error| {
                    AppError::Validation(format!("invalid caption field: {error}"))
                })?);
            }
            "file" => {
                file_name = field.file_name().map(ToOwned::to_owned);
                file_bytes = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|error| {
                            AppError::Validation(format!("invalid file field: {error}"))
                        })?
                        .to_vec(),
                );
            }
            _ => {}
        }
    }

    let file_bytes = file_bytes.ok_or_else(|| AppError::Validation("file is required".into()))?;
    if file_bytes.len() > MAX_PHOTO_BYTES {
        return Err(AppError::Validation("photo is too large".to_string()));
    }

    let image = ImageReader::new(std::io::Cursor::new(&file_bytes))
        .with_guessed_format()
        .map_err(|_| AppError::Validation("unsupported or invalid image".to_string()))?
        .decode()
        .map_err(|_| AppError::Validation("unsupported or invalid image".to_string()))?;
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 || width > 12_000 || height > 12_000 {
        return Err(AppError::Validation(
            "image dimensions are not supported".to_string(),
        ));
    }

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
        SELECT ?, g.id, p.id, ?, NULL, ?, ?, ?
        FROM gatherings g
        JOIN participants p ON p.gathering_id = g.id AND p.id = ?
        WHERE g.id = ?
          AND g.status = 'locked'
          AND g.is_locked = 1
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
    let current = get_photo_by_id(pool, photo_id).await?;
    let now = Utc::now();
    let caption = caption.trim();
    let caption = if caption.is_empty() { "Image" } else { caption };

    sqlx::query(
        r#"
        UPDATE photos
        SET caption = ?, updated_at = ?
        WHERE id = ?
        "#,
    )
    .bind(caption)
    .bind(now)
    .bind(photo_id.to_string())
    .execute(pool)
    .await?;

    insert_activity_log(
        pool,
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

    get_photo_by_id(pool, photo_id).await
}

pub async fn delete_photo(pool: &DbPool, photo_id: Uuid, actor: &User) -> AppResult<Photo> {
    ensure_user_is_admin(actor)?;
    let photo = get_photo_by_id(pool, photo_id).await?;

    sqlx::query(
        r#"
        DELETE FROM photos
        WHERE id = ?
        "#,
    )
    .bind(photo_id.to_string())
    .execute(pool)
    .await?;

    if let Some(relative_path) = photo.file_url.strip_prefix("/resources/") {
        let file_path = Path::new(&resource_dir()).join(relative_path);
        let _ = tokio::fs::remove_file(file_path).await;
    }

    insert_activity_log(
        pool,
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

    Ok(photo)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use tokio::io::AsyncWriteExt;
    use uuid::Uuid;

    use crate::db;
    use crate::errors::AppError;

    use super::{NewPhotoMetadata, PhotoPersistenceStage, persist_photo_with_compensation};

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
            VALUES (?, 'Photo compensation', ?, 'locked', 1, ?, ?, ?)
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
            VALUES (?, ?, 'Photo Tester', 'participant', '', ?, ?, ?)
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

            let photo_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM photos WHERE id = ?")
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
            VALUES (?, 'Photo race', ?, 'locked', 1, ?, ?, ?)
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
            VALUES (?, ?, 'Photo Race Tester', 'participant', '', ?, ?, ?)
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
            "UPDATE gatherings SET status = 'active', is_locked = 0, locked_at = NULL WHERE id = ?",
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

        let photo_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM photos WHERE id = ?")
            .bind(photo_id.to_string())
            .fetch_one(&pool)
            .await
            .expect("photo count should query");
        let activity_count: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM activity_logs WHERE gathering_id = ? AND action = 'photo_uploaded'",
        )
        .bind(gathering_id.to_string())
        .fetch_one(&pool)
        .await
        .expect("activity count should query");
        assert_eq!(photo_count.0, 0);
        assert_eq!(activity_count.0, 0);
    }
}

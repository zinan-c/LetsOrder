use chrono::Utc;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    db::DbPool,
    errors::{AppError, AppResult},
    models::{
        CreateGatheringRequest, CreateGatheringResponse, Gathering, GatheringListItem,
        GatheringListItemRow, GatheringRow, Participant, ParticipantRow, UpdateGatheringRequest,
        User,
    },
};

use super::common::{
    ensure_user_can_manage, get_gathering_by_id, get_gathering_by_id_tx, get_participant_by_id,
    insert_activity_log_tx, invite_code_candidates, is_invite_code_conflict,
};

pub async fn create_gathering(
    pool: &DbPool,
    payload: CreateGatheringRequest,
) -> AppResult<CreateGatheringResponse> {
    if payload.title.trim().is_empty() {
        return Err(AppError::Validation("title is required".to_string()));
    }

    if payload.host_name.trim().is_empty() {
        return Err(AppError::Validation("host_name is required".to_string()));
    }

    if payload.host_name.trim() == "suite-admin" {
        return Err(AppError::Validation(
            "这是系统管理员账号名称，请使用系统管理员账号及密码登陆".to_string(),
        ));
    }

    let now = Utc::now();
    let gathering_id = Uuid::new_v4();
    let host_id = Uuid::new_v4();
    let access_token = Uuid::new_v4().to_string();

    for invite_code in invite_code_candidates(&payload.title) {
        let mut transaction = pool.begin().await?;

        let gathering_insert = sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, description, invite_code, status, is_locked, starts_at, expires_at, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, 'active', false, $5, $6, $7, $8)
            "#,
        )
        .bind(gathering_id.to_string())
        .bind(payload.title.trim())
        .bind(payload.description.as_deref().map(str::trim))
        .bind(&invite_code)
        .bind(payload.starts_at)
        .bind(payload.expires_at)
        .bind(now)
        .bind(now)
        .execute(&mut *transaction)
        .await;

        match gathering_insert {
            Ok(_) => {}
            Err(error) if is_invite_code_conflict(&error) => {
                transaction.rollback().await?;
                continue;
            }
            Err(error) => return Err(error.into()),
        }

        sqlx::query(
            r#"
            INSERT INTO participants (
                id, gathering_id, display_name, role, access_token_hash, joined_at, created_at, updated_at
            )
            VALUES ($1, $2, $3, 'host', $4, $5, $6, $7)
            "#,
        )
        .bind(host_id.to_string())
        .bind(gathering_id.to_string())
        .bind(payload.host_name.trim())
        .bind(hash_host_claim_token(&access_token))
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&mut *transaction)
        .await?;

        insert_activity_log_tx(
            &mut transaction,
            gathering_id,
            Some(host_id),
            "gathering_created",
            "gathering",
            Some(gathering_id),
            None,
        )
        .await?;

        transaction.commit().await?;

        let gathering = get_gathering_by_id(pool, gathering_id).await?;
        let host = get_participant_by_id(pool, host_id).await?;

        return Ok(CreateGatheringResponse {
            gathering,
            host,
            access_token,
        });
    }

    Err(AppError::Conflict(serde_json::json!({
        "error": "could not allocate a unique invite code"
    })))
}

pub async fn claim_host(
    pool: &DbPool,
    gathering_id: Uuid,
    user: &User,
    claim_token: &str,
) -> AppResult<Participant> {
    if user.role == "admin" || claim_token.trim().is_empty() {
        return Err(AppError::Forbidden);
    }

    let mut transaction = pool.begin().await?;
    let host_row: Option<(String,)> = sqlx::query_as(
        r#"
        SELECT id
        FROM participants
        WHERE gathering_id = $1
          AND role = 'host'
          AND user_id IS NULL
          AND access_token_hash = $2
        "#,
    )
    .bind(gathering_id.to_string())
    .bind(hash_host_claim_token(claim_token))
    .fetch_optional(&mut *transaction)
    .await?;
    let Some((host_id,)) = host_row else {
        return Err(AppError::Conflict(serde_json::json!({
            "error": "host claim token is invalid or already used"
        })));
    };

    let existing_participant: Option<(String,)> =
        sqlx::query_as("SELECT id FROM participants WHERE gathering_id = $1 AND user_id = $2")
            .bind(gathering_id.to_string())
            .bind(user.id.to_string())
            .fetch_optional(&mut *transaction)
            .await?;

    if let Some((participant_id,)) = existing_participant {
        let participant_uuid = Uuid::parse_str(&participant_id)
            .map_err(|error| AppError::Validation(format!("invalid participant id: {error}")))?;
        let now = Utc::now();
        sqlx::query(
            "UPDATE participants SET role = 'host', display_name = $1, updated_at = $2 WHERE id = $3",
        )
        .bind(&user.display_name)
        .bind(now)
        .bind(&participant_id)
        .execute(&mut *transaction)
        .await?;

        sqlx::query("UPDATE activity_logs SET actor_id = $1 WHERE actor_id = $2")
            .bind(&participant_id)
            .bind(&host_id)
            .execute(&mut *transaction)
            .await?;

        let delete_result = sqlx::query(
            r#"
            DELETE FROM participants
            WHERE id = $1
              AND gathering_id = $2
              AND role = 'host'
              AND user_id IS NULL
              AND access_token_hash = $3
            "#,
        )
        .bind(&host_id)
        .bind(gathering_id.to_string())
        .bind(hash_host_claim_token(claim_token))
        .execute(&mut *transaction)
        .await?;
        if delete_result.rows_affected() == 0 {
            return Err(AppError::Conflict(serde_json::json!({
                "error": "host claim token is invalid or already used"
            })));
        }

        insert_activity_log_tx(
            &mut transaction,
            gathering_id,
            Some(participant_uuid),
            "host_claimed",
            "participant",
            Some(participant_uuid),
            Some(serde_json::json!({ "consumed_host_participant_id": host_id }).to_string()),
        )
        .await?;

        transaction.commit().await?;
        return get_participant_by_id(pool, participant_uuid).await;
    }

    let host_uuid = Uuid::parse_str(&host_id)
        .map_err(|error| AppError::Validation(format!("invalid participant id: {error}")))?;
    let result = sqlx::query(
        r#"
        UPDATE participants
        SET user_id = $1, display_name = $2, access_token_hash = '', updated_at = $3
        WHERE gathering_id = $4
          AND role = 'host'
          AND user_id IS NULL
          AND access_token_hash = $5
        "#,
    )
    .bind(user.id.to_string())
    .bind(&user.display_name)
    .bind(Utc::now())
    .bind(gathering_id.to_string())
    .bind(hash_host_claim_token(claim_token))
    .execute(&mut *transaction)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::Conflict(serde_json::json!({
            "error": "host claim token is invalid or already used"
        })));
    }

    insert_activity_log_tx(
        &mut transaction,
        gathering_id,
        Some(host_uuid),
        "host_claimed",
        "participant",
        Some(host_uuid),
        None,
    )
    .await?;

    transaction.commit().await?;
    get_participant_by_id(pool, host_uuid).await
}

fn hash_host_claim_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub async fn get_gathering_by_invite_code(
    pool: &DbPool,
    invite_code: &str,
) -> AppResult<Gathering> {
    let row = sqlx::query_as::<_, GatheringRow>(
        r#"
        SELECT id, title, description, invite_code, status, starts_at, expires_at,
               is_locked, locked_at, archived_at, created_at, updated_at
        FROM gatherings
        WHERE invite_code = $1
        "#,
    )
    .bind(invite_code)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;

    row.try_into()
}

pub async fn list_gatherings(pool: &DbPool) -> AppResult<Vec<GatheringListItem>> {
    let rows = sqlx::query_as::<_, GatheringListItemRow>(
        r#"
        SELECT
            g.id,
            g.title,
            g.description,
            g.invite_code,
            g.status,
            g.is_locked,
            g.expires_at,
            COUNT(DISTINCT m.id) AS item_count,
            COUNT(DISTINCT CASE WHEN m.status = 'prepared' THEN m.id END) AS prepared_count,
            COUNT(DISTINCT p.id) AS participant_count,
            g.created_at,
            g.updated_at
        FROM gatherings g
        LEFT JOIN menu_items m ON m.gathering_id = g.id
        LEFT JOIN participants p ON p.gathering_id = g.id
        WHERE g.status != 'archived'
        GROUP BY g.id
        ORDER BY g.created_at DESC
        "#,
    )
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(TryInto::try_into).collect()
}

pub async fn list_active_gatherings(pool: &DbPool) -> AppResult<Vec<GatheringListItem>> {
    let rows = sqlx::query_as::<_, GatheringListItemRow>(
        r#"
        SELECT
            g.id,
            g.title,
            g.description,
            g.invite_code,
            g.status,
            g.is_locked,
            g.expires_at,
            COUNT(DISTINCT m.id) AS item_count,
            COUNT(DISTINCT CASE WHEN m.status = 'prepared' THEN m.id END) AS prepared_count,
            COUNT(DISTINCT p.id) AS participant_count,
            g.created_at,
            g.updated_at
        FROM gatherings g
        LEFT JOIN menu_items m ON m.gathering_id = g.id
        LEFT JOIN participants p ON p.gathering_id = g.id
        WHERE g.status = 'active'
          AND g.is_locked = false
          AND g.expires_at > $1
        GROUP BY g.id
        ORDER BY g.expires_at ASC, g.created_at DESC
        "#,
    )
    .bind(Utc::now())
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(TryInto::try_into).collect()
}

pub async fn list_gatherings_for_user(
    pool: &DbPool,
    user_id: Uuid,
) -> AppResult<Vec<GatheringListItem>> {
    let rows = sqlx::query_as::<_, GatheringListItemRow>(
        r#"
        SELECT
            g.id,
            g.title,
            g.description,
            g.invite_code,
            g.status,
            g.is_locked,
            g.expires_at,
            COUNT(DISTINCT m.id) AS item_count,
            COUNT(DISTINCT CASE WHEN m.status = 'prepared' THEN m.id END) AS prepared_count,
            COUNT(DISTINCT p.id) AS participant_count,
            g.created_at,
            g.updated_at
        FROM gatherings g
        LEFT JOIN menu_items m ON m.gathering_id = g.id
        LEFT JOIN participants p ON p.gathering_id = g.id
        WHERE g.status != 'archived'
          AND EXISTS (
              SELECT 1
              FROM participants current_participant
              WHERE current_participant.gathering_id = g.id
                AND current_participant.user_id = $1
          )
        GROUP BY g.id
        ORDER BY g.created_at DESC
        "#,
    )
    .bind(user_id.to_string())
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(TryInto::try_into).collect()
}

pub async fn archive_gathering(
    pool: &DbPool,
    gathering_id: Uuid,
    actor: &User,
) -> AppResult<Gathering> {
    ensure_user_can_manage(pool, gathering_id, actor).await?;

    let now = Utc::now();
    let mut transaction = pool.begin().await?;

    let result = sqlx::query(
        r#"
        UPDATE gatherings
        SET status = 'archived',
            archived_at = COALESCE(archived_at, $1),
            updated_at = $2
        WHERE id = $3
        "#,
    )
    .bind(now)
    .bind(now)
    .bind(gathering_id.to_string())
    .execute(&mut *transaction)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }

    insert_activity_log_tx(
        &mut transaction,
        gathering_id,
        None,
        "gathering_archived",
        "gathering",
        Some(gathering_id),
        None,
    )
    .await?;

    let gathering = get_gathering_by_id_tx(&mut transaction, gathering_id).await?;
    transaction.commit().await?;
    Ok(gathering)
}

pub async fn update_gathering_deadline(
    pool: &DbPool,
    gathering_id: Uuid,
    payload: UpdateGatheringRequest,
    actor: &User,
) -> AppResult<Gathering> {
    ensure_user_can_manage(pool, gathering_id, actor).await?;
    let mut transaction = pool.begin().await?;
    let current = get_gathering_by_id_tx(&mut transaction, gathering_id).await?;
    if current.status == "archived" {
        return Err(AppError::Conflict(serde_json::json!({
            "error": "archived gatherings cannot be reopened"
        })));
    }

    let now = Utc::now();
    let should_lock = payload.expires_at <= now;

    sqlx::query(
        r#"
        UPDATE gatherings
        SET expires_at = $1,
            status = CASE WHEN $2 THEN 'locked' ELSE 'active' END,
            is_locked = CASE WHEN $3 THEN true ELSE false END,
            locked_at = CASE WHEN $4 THEN COALESCE(locked_at, $5) ELSE NULL END,
            updated_at = $6
        WHERE id = $7 AND status != 'archived'
        "#,
    )
    .bind(payload.expires_at)
    .bind(should_lock)
    .bind(should_lock)
    .bind(should_lock)
    .bind(now)
    .bind(now)
    .bind(gathering_id.to_string())
    .execute(&mut *transaction)
    .await?;

    if current.is_locked && !should_lock {
        insert_activity_log_tx(
            &mut transaction,
            gathering_id,
            None,
            "menu_reopened",
            "gathering",
            Some(gathering_id),
            Some(
                serde_json::json!({
                    "before": {
                        "expires_at": current.expires_at,
                        "status": current.status,
                        "is_locked": current.is_locked,
                    },
                    "after": {
                        "expires_at": payload.expires_at,
                        "status": "active",
                        "is_locked": false,
                    }
                })
                .to_string(),
            ),
        )
        .await?;
    }

    insert_activity_log_tx(
        &mut transaction,
        gathering_id,
        None,
        "gathering_deadline_updated",
        "gathering",
        Some(gathering_id),
        Some(
            serde_json::json!({
                "before": {
                    "expires_at": current.expires_at,
                    "status": current.status,
                    "is_locked": current.is_locked,
                },
                "after": {
                    "expires_at": payload.expires_at,
                    "status": if should_lock { "locked" } else { "active" },
                    "is_locked": should_lock,
                }
            })
            .to_string(),
        ),
    )
    .await?;

    let gathering = get_gathering_by_id_tx(&mut transaction, gathering_id).await?;
    transaction.commit().await?;
    Ok(gathering)
}

pub async fn list_participants(pool: &DbPool, gathering_id: Uuid) -> AppResult<Vec<Participant>> {
    get_gathering_by_id(pool, gathering_id).await?;

    let rows = sqlx::query_as::<_, ParticipantRow>(
        r#"
        SELECT p.id, p.gathering_id, p.user_id, p.display_name, p.role, p.last_menu_activity_at,
               p.joined_at, p.created_at, p.updated_at
        FROM participants p
        LEFT JOIN users u ON u.id = p.user_id
        WHERE p.gathering_id = $1
          AND p.display_name != 'suite-admin'
          AND COALESCE(u.role, '') != 'admin'
        ORDER BY COALESCE(last_menu_activity_at, joined_at) DESC
        "#,
    )
    .bind(gathering_id.to_string())
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(TryInto::try_into).collect()
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use uuid::Uuid;

    use crate::{
        db,
        models::{CreateGatheringRequest, User},
    };

    use super::{archive_gathering, create_gathering, update_gathering_deadline};
    use crate::models::UpdateGatheringRequest;

    fn admin_user() -> User {
        let now = Utc::now();
        User {
            id: Uuid::new_v4(),
            username: "suite-admin".to_string(),
            display_name: "suite-admin".to_string(),
            role: "admin".to_string(),
            created_at: now,
            updated_at: now,
        }
    }

    async fn insert_gathering(
        pool: &db::DbPool,
        gathering_id: Uuid,
        status: &str,
        is_locked: bool,
        expires_at: chrono::DateTime<Utc>,
    ) {
        let now = Utc::now();
        sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, invite_code, status, is_locked, expires_at, locked_at,
                created_at, updated_at
            )
            VALUES ($1, 'Transaction test', $2, $3, $4, $5, $6, $7, $8)
            "#,
        )
        .bind(gathering_id.to_string())
        .bind(format!("transaction-{}", gathering_id.simple()))
        .bind(status)
        .bind(is_locked)
        .bind(expires_at)
        .bind((is_locked).then_some(now))
        .bind(now)
        .bind(now)
        .execute(pool)
        .await
        .expect("gathering should insert");
    }

    async fn insert_invite_code(pool: &db::DbPool, invite_code: &str) {
        let now = Utc::now();
        sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, invite_code, status, is_locked, expires_at, created_at, updated_at
            )
            VALUES ($1, 'Invite code conflict test', $2, 'active', false, $3, $4, $5)
            "#,
        )
        .bind(Uuid::new_v4().to_string())
        .bind(invite_code)
        .bind(now + Duration::hours(1))
        .bind(now)
        .bind(now)
        .execute(pool)
        .await
        .expect("invite code should be reserved");
    }

    fn create_request(title: &str, host_name: &str) -> CreateGatheringRequest {
        CreateGatheringRequest {
            title: title.to_string(),
            description: Some("Invite code retry test".to_string()),
            host_name: host_name.to_string(),
            starts_at: None,
            expires_at: Utc::now() + Duration::hours(1),
        }
    }

    #[tokio::test]
    async fn create_retries_after_invite_code_unique_conflict() {
        let database_path = format!("/tmp/letsorder-gathering-invite-code-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        insert_invite_code(&pool, "same-title").await;

        let result = create_gathering(&pool, create_request("Same Title", "Retry Host")).await;
        let created = result.expect("a unique suffix should be allocated");

        assert_eq!(created.gathering.invite_code, "same-title-2");
        let gathering_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM gatherings")
            .fetch_one(&pool)
            .await
            .expect("gatherings should query");
        assert_eq!(gathering_count.0, 2);
    }

    #[tokio::test]
    async fn concurrent_creates_use_distinct_invite_codes() {
        let database_path = format!(
            "/tmp/letsorder-gathering-concurrent-invite-{}.db",
            Uuid::new_v4()
        );
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");

        let first = create_gathering(&pool, create_request("Concurrent Title", "First Host"));
        let second = create_gathering(&pool, create_request("Concurrent Title", "Second Host"));
        let (first, second) = tokio::join!(first, second);
        let first = first.expect("first concurrent gathering should succeed");
        let second = second.expect("second concurrent gathering should succeed");

        assert_ne!(first.gathering.invite_code, second.gathering.invite_code);
        assert!(
            [
                first.gathering.invite_code.as_str(),
                second.gathering.invite_code.as_str()
            ]
            .contains(&"concurrent-title")
        );
        assert!(
            [
                first.gathering.invite_code.as_str(),
                second.gathering.invite_code.as_str()
            ]
            .contains(&"concurrent-title-2")
        );
    }

    #[tokio::test]
    async fn archive_rolls_back_when_activity_log_fails() {
        let database_path = format!("/tmp/letsorder-gathering-archive-tx-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        let gathering_id = Uuid::new_v4();
        insert_gathering(
            &pool,
            gathering_id,
            "active",
            false,
            Utc::now() + Duration::hours(1),
        )
        .await;

        sqlx::query(
            r#"
            CREATE TRIGGER fail_archive_activity
            BEFORE INSERT ON activity_logs
            WHEN NEW.action = 'gathering_archived'
            BEGIN
                SELECT RAISE(ABORT, 'injected activity log failure');
            END
            "#,
        )
        .execute(&pool)
        .await
        .expect("failure trigger should create");

        let result = archive_gathering(&pool, gathering_id, &admin_user()).await;
        assert!(result.is_err());

        let state: (String, Option<chrono::DateTime<Utc>>) =
            sqlx::query_as("SELECT status, archived_at FROM gatherings WHERE id = $1")
                .bind(gathering_id.to_string())
                .fetch_one(&pool)
                .await
                .expect("gathering should query");
        assert_eq!(state, ("active".to_string(), None));

        let activity_count: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM activity_logs WHERE gathering_id = $1")
                .bind(gathering_id.to_string())
                .fetch_one(&pool)
                .await
                .expect("activity logs should query");
        assert_eq!(activity_count.0, 0);
    }

    #[tokio::test]
    async fn deadline_update_rolls_back_when_activity_log_fails() {
        let database_path = format!("/tmp/letsorder-gathering-deadline-tx-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        let gathering_id = Uuid::new_v4();
        let previous_expires_at = Utc::now() - Duration::hours(1);
        insert_gathering(&pool, gathering_id, "locked", true, previous_expires_at).await;

        sqlx::query(
            r#"
            CREATE TRIGGER fail_deadline_activity
            BEFORE INSERT ON activity_logs
            WHEN NEW.action = 'gathering_deadline_updated'
            BEGIN
                SELECT RAISE(ABORT, 'injected activity log failure');
            END
            "#,
        )
        .execute(&pool)
        .await
        .expect("failure trigger should create");

        let requested_expires_at = Utc::now() + Duration::hours(1);
        let result = update_gathering_deadline(
            &pool,
            gathering_id,
            UpdateGatheringRequest {
                expires_at: requested_expires_at,
            },
            &admin_user(),
        )
        .await;
        assert!(result.is_err());

        let state: (String, bool, chrono::DateTime<Utc>) =
            sqlx::query_as("SELECT status, is_locked, expires_at FROM gatherings WHERE id = $1")
                .bind(gathering_id.to_string())
                .fetch_one(&pool)
                .await
                .expect("gathering should query");
        assert_eq!(state.0, "locked");
        assert!(state.1);
        assert_eq!(state.2, previous_expires_at);

        let activity_count: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM activity_logs WHERE gathering_id = $1")
                .bind(gathering_id.to_string())
                .fetch_one(&pool)
                .await
                .expect("activity logs should query");
        assert_eq!(activity_count.0, 0);
    }
}

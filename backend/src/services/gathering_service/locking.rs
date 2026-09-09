use chrono::Utc;
use uuid::Uuid;

use crate::{
    db::DbPool,
    errors::{AppError, AppResult},
    models::{Gathering, User},
};

use super::common::{ensure_user_can_manage, get_gathering_by_id, insert_activity_log};

pub async fn lock_gathering(
    pool: &DbPool,
    gathering_id: Uuid,
    actor: &User,
) -> AppResult<Gathering> {
    ensure_user_can_manage(pool, gathering_id, actor).await?;
    let current = get_gathering_by_id(pool, gathering_id).await?;
    if current.status == "archived" {
        return Err(AppError::Conflict(serde_json::json!({
            "error": "archived gatherings cannot be locked"
        })));
    }

    let now = Utc::now();

    let result = sqlx::query(
        r#"
        UPDATE gatherings
        SET status = 'locked',
            is_locked = 1,
            expires_at = ?,
            locked_at = ?,
            updated_at = ?
        WHERE id = ? AND status = 'active' AND is_locked = 0
        "#,
    )
    .bind(now)
    .bind(now)
    .bind(now)
    .bind(gathering_id.to_string())
    .execute(pool)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::Conflict(serde_json::json!({
            "error": "only active gatherings can be locked"
        })));
    }

    insert_activity_log(
        pool,
        gathering_id,
        None,
        "gathering_locked",
        "gathering",
        Some(gathering_id),
        None,
    )
    .await?;

    get_gathering_by_id(pool, gathering_id).await
}

pub async fn lock_expired_gatherings(pool: &DbPool, limit: i64) -> AppResult<Vec<Gathering>> {
    let now = Utc::now();
    let candidates = sqlx::query_as::<_, (String,)>(
        r#"
        SELECT id
        FROM gatherings
        WHERE status = 'active'
          AND is_locked = 0
          AND expires_at <= ?
        ORDER BY expires_at ASC
        LIMIT ?
        "#,
    )
    .bind(now)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    let mut locked_gatherings = Vec::new();

    for (gathering_id,) in candidates {
        let gathering_id = super::common::parse_uuid(&gathering_id)?;
        if lock_expired_gathering_candidate(pool, gathering_id, now).await? {
            insert_activity_log(
                pool,
                gathering_id,
                None,
                "gathering_auto_locked",
                "gathering",
                Some(gathering_id),
                Some(format!("auto locked at {now}")),
            )
            .await?;
            locked_gatherings.push(get_gathering_by_id(pool, gathering_id).await?);
        }
    }

    Ok(locked_gatherings)
}

async fn lock_expired_gathering_candidate(
    pool: &DbPool,
    gathering_id: Uuid,
    now: chrono::DateTime<Utc>,
) -> AppResult<bool> {
    let result = sqlx::query(
        r#"
        UPDATE gatherings
        SET status = 'locked',
            is_locked = 1,
            locked_at = COALESCE(locked_at, ?),
            updated_at = ?
        WHERE id = ?
          AND status = 'active'
          AND is_locked = 0
          AND expires_at <= ?
        "#,
    )
    .bind(now)
    .bind(now)
    .bind(gathering_id.to_string())
    .bind(now)
    .execute(pool)
    .await?;

    Ok(result.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use uuid::Uuid;

    use crate::db;

    use super::{get_gathering_by_id, lock_expired_gathering_candidate};

    #[tokio::test]
    async fn stale_background_candidate_does_not_override_a_deadline_extension() {
        let database_path = format!("/tmp/letsorder-locking-test-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        let gathering_id = Uuid::new_v4();
        let candidate_time = Utc::now();
        let expired_at = candidate_time - Duration::minutes(1);
        let extended_until = candidate_time + Duration::hours(1);

        sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, invite_code, status, is_locked, expires_at, created_at, updated_at
            )
            VALUES (?, 'Background expiry race', ?, 'active', 0, ?, ?, ?)
            "#,
        )
        .bind(gathering_id.to_string())
        .bind(format!("lock-{}", gathering_id.simple()))
        .bind(expired_at)
        .bind(Utc::now())
        .bind(Utc::now())
        .execute(&pool)
        .await
        .expect("gathering should insert");

        let selected: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM gatherings WHERE id = ? AND expires_at <= ?",
        )
        .bind(gathering_id.to_string())
        .bind(candidate_time)
        .fetch_one(&pool)
        .await
        .expect("candidate should query");
        assert_eq!(selected.0, 1);

        sqlx::query("UPDATE gatherings SET expires_at = ?, updated_at = ? WHERE id = ?")
            .bind(extended_until)
            .bind(Utc::now())
            .bind(gathering_id.to_string())
            .execute(&pool)
            .await
            .expect("deadline should extend");

        let locked = lock_expired_gathering_candidate(&pool, gathering_id, candidate_time)
            .await
            .expect("candidate lock should succeed");
        assert!(!locked);
        let current = get_gathering_by_id(&pool, gathering_id)
            .await
            .expect("gathering should load");
        assert_eq!(current.status, "active");
        assert!(!current.is_locked);
        assert_eq!(current.expires_at, extended_until);
    }
}

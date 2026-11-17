use chrono::Utc;
use uuid::Uuid;

use crate::{
    db::DbPool,
    errors::{AppError, AppResult},
    models::{Gathering, User},
};

use super::common::{
    ensure_user_can_manage, get_gathering_by_id, get_gathering_by_id_tx, insert_activity_log_tx,
};

pub struct LockOutcome {
    pub gathering: Gathering,
    pub transitioned: bool,
}

#[derive(Clone, Copy)]
enum LockCause {
    Manual,
    Deadline,
}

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

    let outcome =
        transition_gathering_to_locked(pool, gathering_id, LockCause::Manual, Utc::now()).await?;

    if !outcome.transitioned {
        return Err(AppError::Conflict(serde_json::json!({
            "error": "only active gatherings can be locked"
        })));
    }

    Ok(outcome.gathering)
}

pub async fn sync_expired_gathering(pool: &DbPool, gathering: Gathering) -> AppResult<LockOutcome> {
    if gathering.status != "active" || gathering.is_locked || gathering.expires_at > Utc::now() {
        return Ok(LockOutcome {
            gathering,
            transitioned: false,
        });
    }

    transition_gathering_to_locked(pool, gathering.id, LockCause::Deadline, Utc::now()).await
}

pub async fn lock_expired_gatherings(pool: &DbPool, limit: i64) -> AppResult<Vec<Gathering>> {
    let now = Utc::now();
    let candidates = sqlx::query_as::<_, (String,)>(
        r#"
        SELECT id
        FROM gatherings
        WHERE status = 'active'
          AND is_locked = false
          AND expires_at <= $1
        ORDER BY expires_at ASC
        LIMIT $2
        "#,
    )
    .bind(now)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    let mut locked_gatherings = Vec::new();

    for (gathering_id,) in candidates {
        let gathering_id = super::common::parse_uuid(&gathering_id)?;
        let outcome =
            transition_gathering_to_locked(pool, gathering_id, LockCause::Deadline, now).await?;
        if outcome.transitioned {
            locked_gatherings.push(outcome.gathering);
        }
    }

    Ok(locked_gatherings)
}

async fn transition_gathering_to_locked(
    pool: &DbPool,
    gathering_id: Uuid,
    cause: LockCause,
    now: chrono::DateTime<Utc>,
) -> AppResult<LockOutcome> {
    let mut transaction = pool.begin().await?;
    let result = match cause {
        LockCause::Manual => {
            sqlx::query(
                r#"
                UPDATE gatherings
                SET status = 'locked',
                    is_locked = true,
                    expires_at = $1,
                    locked_at = $2,
                    updated_at = $3
                WHERE id = $4 AND status = 'active' AND is_locked = false
                "#,
            )
            .bind(now)
            .bind(now)
            .bind(now)
            .bind(gathering_id.to_string())
            .execute(&mut *transaction)
            .await?
        }
        LockCause::Deadline => {
            sqlx::query(
                r#"
                UPDATE gatherings
                SET status = 'locked',
                    is_locked = true,
                    locked_at = COALESCE(locked_at, $1),
                    updated_at = $2
                WHERE id = $3
                  AND status = 'active'
                  AND is_locked = false
                  AND expires_at <= $4
                "#,
            )
            .bind(now)
            .bind(now)
            .bind(gathering_id.to_string())
            .bind(now)
            .execute(&mut *transaction)
            .await?
        }
    };
    let transitioned = result.rows_affected() > 0;

    if transitioned {
        let (action, detail) = match cause {
            LockCause::Manual => ("gathering_locked", None),
            LockCause::Deadline => (
                "gathering_auto_locked",
                Some(format!("auto locked at {now}")),
            ),
        };
        insert_activity_log_tx(
            &mut transaction,
            gathering_id,
            None,
            action,
            "gathering",
            Some(gathering_id),
            detail,
        )
        .await?;
    }

    let gathering = get_gathering_by_id_tx(&mut transaction, gathering_id).await?;
    transaction.commit().await?;
    Ok(LockOutcome {
        gathering,
        transitioned,
    })
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use uuid::Uuid;

    use crate::db;

    use super::{
        LockCause, get_gathering_by_id, sync_expired_gathering, transition_gathering_to_locked,
    };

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
            VALUES ($1, 'Background expiry race', $2, 'active', false, $3, $4, $5)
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

        let selected: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM gatherings WHERE id = $1 AND expires_at <= $2")
                .bind(gathering_id.to_string())
                .bind(candidate_time)
                .fetch_one(&pool)
                .await
                .expect("candidate should query");
        assert_eq!(selected.0, 1);

        sqlx::query("UPDATE gatherings SET expires_at = $1, updated_at = $2 WHERE id = $3")
            .bind(extended_until)
            .bind(Utc::now())
            .bind(gathering_id.to_string())
            .execute(&pool)
            .await
            .expect("deadline should extend");

        let outcome = transition_gathering_to_locked(
            &pool,
            gathering_id,
            LockCause::Deadline,
            candidate_time,
        )
        .await
        .expect("candidate lock should succeed");
        assert!(!outcome.transitioned);
        let current = get_gathering_by_id(&pool, gathering_id)
            .await
            .expect("gathering should load");
        assert_eq!(current.status, "active");
        assert!(!current.is_locked);
        assert_eq!(current.expires_at, extended_until);
    }

    #[tokio::test]
    async fn stale_request_expiry_does_not_override_a_deadline_extension() {
        let database_path = format!("/tmp/letsorder-request-locking-test-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        let gathering_id = Uuid::new_v4();
        let expired_at = Utc::now() - Duration::minutes(1);
        let extended_until = Utc::now() + Duration::hours(1);

        sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, invite_code, status, is_locked, expires_at, created_at, updated_at
            )
            VALUES ($1, 'Request expiry race', $2, 'active', false, $3, $4, $5)
            "#,
        )
        .bind(gathering_id.to_string())
        .bind(format!("request-expiry-{}", gathering_id.simple()))
        .bind(expired_at)
        .bind(Utc::now())
        .bind(Utc::now())
        .execute(&pool)
        .await
        .expect("gathering should insert");

        let stale = get_gathering_by_id(&pool, gathering_id)
            .await
            .expect("stale gathering should load");
        sqlx::query("UPDATE gatherings SET expires_at = $1, updated_at = $2 WHERE id = $3")
            .bind(extended_until)
            .bind(Utc::now())
            .bind(gathering_id.to_string())
            .execute(&pool)
            .await
            .expect("deadline should extend");

        let outcome = sync_expired_gathering(&pool, stale)
            .await
            .expect("expiry synchronization should succeed");
        assert!(!outcome.transitioned);
        assert_eq!(outcome.gathering.status, "active");
        assert!(!outcome.gathering.is_locked);
        assert_eq!(outcome.gathering.expires_at, extended_until);
    }
}

use chrono::Utc;
use uuid::Uuid;

use crate::{
    db::DbPool,
    errors::{AppError, AppResult},
    models::{Gathering, MenuItemRatingSummary, MenuItemRatingSummaryRow, RateMenuItemRequest},
};

use super::common::{get_gathering_by_id_tx, insert_activity_log_tx};

pub async fn list_menu_ratings(
    pool: &DbPool,
    gathering_id: Uuid,
    participant_id: Option<Uuid>,
) -> AppResult<Vec<MenuItemRatingSummary>> {
    let mut transaction = pool.begin().await?;
    let gathering = get_gathering_by_id_tx(&mut transaction, gathering_id).await?;
    ensure_rating_summaries_visible(&gathering)?;

    let rows = sqlx::query_as::<_, MenuItemRatingSummaryRow>(
        r#"
        SELECT
            m.id AS menu_item_id,
            AVG(r.rating)::double precision AS average_rating,
            COUNT(r.id) AS rating_count,
            MAX(CASE WHEN r.participant_id = $1 THEN r.rating ELSE NULL END) AS my_rating
        FROM menu_items m
        LEFT JOIN menu_item_ratings r ON r.menu_item_id = m.id
        WHERE m.gathering_id = $2
        GROUP BY m.id
        ORDER BY m.created_at ASC
        "#,
    )
    .bind(participant_id.map(|id| id.to_string()))
    .bind(gathering_id.to_string())
    .fetch_all(&mut *transaction)
    .await?;
    transaction.commit().await?;

    rows.into_iter().map(TryInto::try_into).collect()
}

fn ensure_rating_summaries_visible(gathering: &Gathering) -> AppResult<()> {
    let visible =
        gathering.status == "archived" || (gathering.status == "locked" && gathering.is_locked);
    if visible {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

pub async fn rate_menu_item(
    pool: &DbPool,
    menu_item_id: Uuid,
    participant_id: Uuid,
    payload: RateMenuItemRequest,
) -> AppResult<MenuItemRatingSummary> {
    validate_rating(payload.rating)?;

    let (gathering_id,) = sqlx::query_as::<_, (String,)>(
        r#"
        SELECT gathering_id
        FROM menu_items
        WHERE id = $1
        "#,
    )
    .bind(menu_item_id.to_string())
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;
    let gathering_id = Uuid::parse_str(&gathering_id)
        .map_err(|error| AppError::Validation(format!("invalid uuid: {error}")))?;
    let now = Utc::now();
    let mut transaction = pool.begin().await?;
    let result = sqlx::query(
        r#"
        INSERT INTO menu_item_ratings (
            id, menu_item_id, participant_id, rating, created_at, updated_at
        )
        SELECT $1, m.id, p.id, $2, $3, $4
        FROM menu_items m
        JOIN gatherings g ON g.id = m.gathering_id
        JOIN participants p ON p.id = $5 AND p.gathering_id = g.id
        WHERE m.id = $6
          AND g.status = 'locked'
          AND g.is_locked = true
        ON CONFLICT(menu_item_id, participant_id) DO UPDATE SET
            rating = excluded.rating,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(Uuid::new_v4().to_string())
    .bind(payload.rating)
    .bind(now)
    .bind(now)
    .bind(participant_id.to_string())
    .bind(menu_item_id.to_string())
    .execute(&mut *transaction)
    .await?;

    if result.rows_affected() == 0 {
        transaction.rollback().await?;
        return Err(AppError::Forbidden);
    }

    insert_activity_log_tx(
        &mut transaction,
        gathering_id,
        Some(participant_id),
        "menu_item_rated",
        "menu_item",
        Some(menu_item_id),
        Some(serde_json::json!({ "rating": payload.rating }).to_string()),
    )
    .await?;
    transaction.commit().await?;

    let mut summaries = list_menu_ratings(pool, gathering_id, Some(participant_id)).await?;
    summaries
        .drain(..)
        .find(|summary| summary.menu_item_id == menu_item_id)
        .ok_or(AppError::NotFound)
}

fn validate_rating(rating: i64) -> AppResult<()> {
    if (1..=5).contains(&rating) {
        Ok(())
    } else {
        Err(AppError::Validation(
            "rating must be between 1 and 5".to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use uuid::Uuid;

    use crate::{db, errors::AppError, models::RateMenuItemRequest};

    use super::{list_menu_ratings, rate_menu_item};

    #[tokio::test]
    async fn rating_summaries_follow_gathering_lifecycle_visibility() {
        let database_path = format!(
            "/tmp/letsorder-rating-visibility-test-{}.db",
            Uuid::new_v4()
        );
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        let gathering_id = Uuid::new_v4();
        let participant_id = Uuid::new_v4();
        let menu_item_id = Uuid::new_v4();
        let rating_id = Uuid::new_v4();
        let now = Utc::now();

        sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, invite_code, status, is_locked, expires_at, created_at, updated_at
            )
            VALUES ($1, 'Rating visibility', $2, 'active', false, $3, $4, $5)
            "#,
        )
        .bind(gathering_id.to_string())
        .bind(format!("rating-visibility-{}", gathering_id.simple()))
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
            VALUES ($1, $2, 'Rating Viewer', 'participant', '', $3, $4, $5)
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
            INSERT INTO menu_items (
                id, gathering_id, created_by, name, quantity, status, created_at, updated_at
            )
            VALUES ($1, $2, $3, 'Visibility test dish', 1, 'planned', $4, $5)
            "#,
        )
        .bind(menu_item_id.to_string())
        .bind(gathering_id.to_string())
        .bind(participant_id.to_string())
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("menu item should insert");

        let active_result = list_menu_ratings(&pool, gathering_id, Some(participant_id)).await;
        assert!(matches!(active_result, Err(AppError::Forbidden)));

        sqlx::query("UPDATE gatherings SET status = 'draft', is_locked = false WHERE id = $1")
            .bind(gathering_id.to_string())
            .execute(&pool)
            .await
            .expect("gathering should enter draft state");
        let draft_result = list_menu_ratings(&pool, gathering_id, Some(participant_id)).await;
        assert!(matches!(draft_result, Err(AppError::Forbidden)));

        sqlx::query("UPDATE gatherings SET status = 'locked', is_locked = true WHERE id = $1")
            .bind(gathering_id.to_string())
            .execute(&pool)
            .await
            .expect("gathering should lock");
        let locked_result = list_menu_ratings(&pool, gathering_id, Some(participant_id))
            .await
            .expect("locked gathering ratings should be visible");
        assert_eq!(locked_result.len(), 1);
        assert_eq!(locked_result[0].rating_count, 0);

        sqlx::query(
            r#"
            INSERT INTO menu_item_ratings (
                id, menu_item_id, participant_id, rating, created_at, updated_at
            )
            VALUES ($1, $2, $3, 4, $4, $5)
            "#,
        )
        .bind(rating_id.to_string())
        .bind(menu_item_id.to_string())
        .bind(participant_id.to_string())
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("rating should insert");

        let rated_locked_result = list_menu_ratings(&pool, gathering_id, Some(participant_id))
            .await
            .expect("locked rating summaries should include ratings");
        assert_eq!(rated_locked_result[0].rating_count, 1);
        assert_eq!(rated_locked_result[0].average_rating, Some(4.0));
        assert_eq!(rated_locked_result[0].my_rating, Some(4));

        sqlx::query(
            "UPDATE gatherings SET status = 'active', is_locked = false, locked_at = NULL WHERE id = $1",
        )
        .bind(gathering_id.to_string())
        .execute(&pool)
        .await
        .expect("gathering should reopen");
        let reopened_result = list_menu_ratings(&pool, gathering_id, Some(participant_id)).await;
        assert!(matches!(reopened_result, Err(AppError::Forbidden)));

        sqlx::query("UPDATE gatherings SET status = 'archived', is_locked = false WHERE id = $1")
            .bind(gathering_id.to_string())
            .execute(&pool)
            .await
            .expect("gathering should archive");
        let archived_result = list_menu_ratings(&pool, gathering_id, Some(participant_id))
            .await
            .expect("archived rating summaries should remain visible");
        assert_eq!(archived_result[0].rating_count, 1);
        assert_eq!(archived_result[0].average_rating, Some(4.0));
        assert_eq!(archived_result[0].my_rating, Some(4));
    }

    #[tokio::test]
    async fn rating_waiting_on_reopen_rechecks_the_locked_phase() {
        let database_path = format!("/tmp/letsorder-rating-race-test-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        let gathering_id = Uuid::new_v4();
        let participant_id = Uuid::new_v4();
        let menu_item_id = Uuid::new_v4();
        let now = Utc::now();

        sqlx::query(
            r#"
            INSERT INTO gatherings (
                id, title, invite_code, status, is_locked, expires_at, created_at, updated_at
            )
            VALUES ($1, 'Rating race', $2, 'locked', true, $3, $4, $5)
            "#,
        )
        .bind(gathering_id.to_string())
        .bind(format!("rating-{}", gathering_id.simple()))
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
            VALUES ($1, $2, 'Rating Tester', 'participant', '', $3, $4, $5)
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
            INSERT INTO menu_items (
                id, gathering_id, created_by, name, quantity, status, created_at, updated_at
            )
            VALUES ($1, $2, $3, 'Rated dish', 1, 'planned', $4, $5)
            "#,
        )
        .bind(menu_item_id.to_string())
        .bind(gathering_id.to_string())
        .bind(participant_id.to_string())
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .expect("menu item should insert");

        let mut reopen_transaction = pool.begin().await.expect("reopen should begin");
        sqlx::query(
            "UPDATE gatherings SET status = 'active', is_locked = false, locked_at = NULL WHERE id = $1",
        )
        .bind(gathering_id.to_string())
        .execute(&mut *reopen_transaction)
        .await
        .expect("gathering should reopen inside transaction");

        let rating_pool = pool.clone();
        let rating_task = tokio::spawn(async move {
            rate_menu_item(
                &rating_pool,
                menu_item_id,
                participant_id,
                RateMenuItemRequest { rating: 5 },
            )
            .await
        });

        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        reopen_transaction
            .commit()
            .await
            .expect("reopen should commit");
        let result = rating_task.await.expect("rating task should complete");
        assert!(matches!(result, Err(AppError::Forbidden)));

        let rating_count: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM menu_item_ratings WHERE menu_item_id = $1")
                .bind(menu_item_id.to_string())
                .fetch_one(&pool)
                .await
                .expect("rating count should query");
        let activity_count: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM activity_logs WHERE gathering_id = $1 AND action = 'menu_item_rated'",
        )
        .bind(gathering_id.to_string())
        .fetch_one(&pool)
        .await
        .expect("activity count should query");
        assert_eq!(rating_count.0, 0);
        assert_eq!(activity_count.0, 0);
    }
}

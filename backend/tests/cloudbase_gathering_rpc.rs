use chrono::{Duration, Utc};
use letsorder_backend::db;
use serde_json::Value;
use uuid::Uuid;

#[tokio::test]
async fn admin_creates_invite_and_member_joins_with_access_control() {
    let pool = db::connect_test_database().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL request.jwt.claims = '{\"role\":\"service_role\"}'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let _: bool = sqlx::query_scalar("SELECT public.letsorder_auth_reconcile_admin($1)")
        .bind("admin-hash")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let admin_id = "00000000-0000-0000-0000-000000000001";
    let admin_token = Uuid::new_v4().to_string();
    let _: Value = sqlx::query_scalar("SELECT public.letsorder_auth_create_session($1,$2,$3)")
        .bind(admin_id)
        .bind(&admin_token)
        .bind(Utc::now() + Duration::hours(1))
        .fetch_one(&mut *tx)
        .await
        .unwrap();

    let gathering_id = Uuid::new_v4().to_string();
    let created: Value = sqlx::query_scalar(
        "SELECT public.letsorder_gathering_create($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind(&admin_token)
    .bind(&gathering_id)
    .bind("Dinner")
    .bind(Some("A dinner"))
    .bind("dinner")
    .bind(None::<chrono::DateTime<Utc>>)
    .bind(Utc::now() + Duration::hours(2))
    .bind(Uuid::new_v4().to_string())
    .bind("Host")
    .bind("token-hash")
    .bind("host-claim-token")
    .bind(Uuid::new_v4().to_string())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(created["gathering"]["invite_code"], "dinner");
    assert_eq!(created["host"]["role"], "host");
    assert!(created["host"].get("access_token_hash").is_none());
    assert_eq!(created["access_token"], "host-claim-token");

    let user_token = Uuid::new_v4().to_string();
    let registered: Value =
        sqlx::query_scalar("SELECT public.letsorder_auth_register($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(Uuid::new_v4().to_string())
            .bind("member")
            .bind("Member")
            .bind("member-hash")
            .bind(&user_token)
            .bind(Utc::now() + Duration::hours(1))
            .bind(Uuid::new_v4().to_string())
            .bind(None::<String>)
            .bind(Some("dinner"))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(registered["participant"]["gathering_id"], gathering_id);
    let member_gathering: Value =
        sqlx::query_scalar("SELECT public.letsorder_gathering_get($1,$2)")
            .bind(&user_token)
            .bind("dinner")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(member_gathering["id"], gathering_id);
    let joined: Value = sqlx::query_scalar("SELECT public.letsorder_gathering_join($1,$2,$3)")
        .bind(&user_token)
        .bind("dinner")
        .bind(Uuid::new_v4().to_string())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(joined["participant"]["id"], registered["participant"]["id"]);
    let list: Value = sqlx::query_scalar("SELECT public.letsorder_gathering_list($1,$2)")
        .bind(&user_token)
        .bind(false)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["participant_count"], 2);

    let item_id = Uuid::new_v4().to_string();
    let item: Value = sqlx::query_scalar(
        "SELECT public.letsorder_menu_create($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind(&user_token)
    .bind(&gathering_id)
    .bind(&item_id)
    .bind("Rice")
    .bind(Some("Main"))
    .bind(2_i64)
    .bind(Some("bowls"))
    .bind(None::<String>)
    .bind(None::<String>)
    .bind(None::<String>)
    .bind("planned")
    .bind(Uuid::new_v4().to_string())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(item["revision"], 1);
    let updated: Value = sqlx::query_scalar(
        "SELECT public.letsorder_menu_update($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind(&user_token)
    .bind(&item_id)
    .bind(1_i64)
    .bind(Some("Fried Rice"))
    .bind(None::<String>)
    .bind(None::<i64>)
    .bind(None::<String>)
    .bind(None::<String>)
    .bind(None::<String>)
    .bind(None::<String>)
    .bind(Some("prepared"))
    .bind(Uuid::new_v4().to_string())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(updated["revision"], 2);
    assert_eq!(updated["name"], "Fried Rice");
    let stale: Value = sqlx::query_scalar(
        "SELECT public.letsorder_menu_update($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind(&user_token)
    .bind(&item_id)
    .bind(1_i64)
    .bind(Some("Stale Change"))
    .bind(None::<String>)
    .bind(None::<i64>)
    .bind(None::<String>)
    .bind(None::<String>)
    .bind(None::<String>)
    .bind(None::<String>)
    .bind(None::<String>)
    .bind(Uuid::new_v4().to_string())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(stale["error"], "revision_conflict");
    assert_eq!(stale["latest_menu_item"]["name"], "Fried Rice");
    let items: Value = sqlx::query_scalar("SELECT public.letsorder_menu_list($1,$2)")
        .bind(&user_token)
        .bind(&gathering_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(items[0]["revision"], 2);
    let before_lock: Value = sqlx::query_scalar("SELECT public.letsorder_rating_list($1,$2)")
        .bind(&user_token)
        .bind(&gathering_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(before_lock["error"], "forbidden");
    let locked: Value = sqlx::query_scalar("SELECT public.letsorder_gathering_lock($1,$2,$3)")
        .bind(&admin_token)
        .bind(&gathering_id)
        .bind(Uuid::new_v4().to_string())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(locked["status"], "locked");
    let rating: Value = sqlx::query_scalar("SELECT public.letsorder_rating_rate($1,$2,$3,$4,$5)")
        .bind(&user_token)
        .bind(&item_id)
        .bind(4_i64)
        .bind(Uuid::new_v4().to_string())
        .bind(Uuid::new_v4().to_string())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(rating["average_rating"], 4.0);
    assert_eq!(rating["my_rating"], 4);
    let ratings: Value = sqlx::query_scalar("SELECT public.letsorder_rating_list($1,$2)")
        .bind(&user_token)
        .bind(&gathering_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(ratings[0]["rating_count"], 1);
    let photo_id = Uuid::new_v4().to_string();
    let file_url = format!("/resources/uploads/{}.png", Uuid::new_v4().simple());
    let photo: Value =
        sqlx::query_scalar("SELECT public.letsorder_photo_create($1,$2,$3,$4,$5,$6)")
            .bind(&user_token)
            .bind(&gathering_id)
            .bind(&photo_id)
            .bind(&file_url)
            .bind("Dinner photo")
            .bind(Uuid::new_v4().to_string())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(photo["id"], photo_id);
    let can_read: bool = sqlx::query_scalar("SELECT public.letsorder_photo_access($1,$2)")
        .bind(&user_token)
        .bind(&file_url)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(can_read);
    let photos: Value = sqlx::query_scalar("SELECT public.letsorder_photo_list($1,$2)")
        .bind(&user_token)
        .bind(&gathering_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(photos.as_array().unwrap().len(), 1);
    let caption: Value =
        sqlx::query_scalar("SELECT public.letsorder_photo_update_caption($1,$2,$3,$4)")
            .bind(&admin_token)
            .bind(&photo_id)
            .bind("New caption")
            .bind(Uuid::new_v4().to_string())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(caption["caption"], "New caption");
    let deleted: Value = sqlx::query_scalar("SELECT public.letsorder_photo_delete($1,$2,$3)")
        .bind(&admin_token)
        .bind(&photo_id)
        .bind(Uuid::new_v4().to_string())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(deleted["id"], photo_id);
    let no_access: bool = sqlx::query_scalar("SELECT public.letsorder_photo_access($1,$2)")
        .bind(&user_token)
        .bind(&file_url)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(!no_access);
    let deleted_files: Value =
        sqlx::query_scalar("SELECT public.letsorder_photo_deleted_files($1)")
            .bind(20_i32)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(deleted_files[0]["id"], photo_id);
    let purged: bool = sqlx::query_scalar("SELECT public.letsorder_photo_purge_deleted($1)")
        .bind(&photo_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(purged);
    let participants: Value =
        sqlx::query_scalar("SELECT public.letsorder_gathering_participants($1,$2)")
            .bind(&user_token)
            .bind(&gathering_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(participants.as_array().unwrap().len(), 2);
    let logs: Value = sqlx::query_scalar("SELECT public.letsorder_gathering_activity_logs($1,$2)")
        .bind(&user_token)
        .bind(&gathering_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(logs.as_array().unwrap().len() >= 4);
    let claimed: Value =
        sqlx::query_scalar("SELECT public.letsorder_gathering_claim_host($1,$2,$3,$4)")
            .bind(&user_token)
            .bind(&gathering_id)
            .bind("token-hash")
            .bind(Uuid::new_v4().to_string())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(claimed["role"], "host");
    assert_eq!(claimed["id"], registered["participant"]["id"]);
    let repeat_claim: Value =
        sqlx::query_scalar("SELECT public.letsorder_gathering_claim_host($1,$2,$3,$4)")
            .bind(&user_token)
            .bind(&gathering_id)
            .bind("token-hash")
            .bind(Uuid::new_v4().to_string())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(repeat_claim["error"], "invalid_claim");
    let reopened: Value =
        sqlx::query_scalar("SELECT public.letsorder_gathering_update_deadline($1,$2,$3,$4,$5)")
            .bind(&user_token)
            .bind(&gathering_id)
            .bind(Utc::now() + Duration::hours(3))
            .bind(Uuid::new_v4().to_string())
            .bind(Uuid::new_v4().to_string())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(reopened["status"], "active");
    let archived: Value = sqlx::query_scalar("SELECT public.letsorder_gathering_archive($1,$2,$3)")
        .bind(&user_token)
        .bind(&gathering_id)
        .bind(Uuid::new_v4().to_string())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(archived["status"], "archived");
    let after_archive: Value =
        sqlx::query_scalar("SELECT public.letsorder_gathering_update_deadline($1,$2,$3,$4,$5)")
            .bind(&user_token)
            .bind(&gathering_id)
            .bind(Utc::now() + Duration::hours(4))
            .bind(Uuid::new_v4().to_string())
            .bind(Uuid::new_v4().to_string())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(after_archive["error"], "archived_gathering");
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn expired_gathering_is_locked_once() {
    let pool = db::connect_test_database().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL request.jwt.claims = '{\"role\":\"service_role\"}'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let gathering_id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO gatherings (id,title,invite_code,status,expires_at) VALUES ($1,$2,$3,'active',$4)")
        .bind(&gathering_id)
        .bind("Expired")
        .bind("expired")
        .bind(Utc::now() - Duration::minutes(1))
        .execute(&mut *tx)
        .await
        .unwrap();
    let first: i32 = sqlx::query_scalar("SELECT public.letsorder_gathering_lock_expired($1)")
        .bind(10_i32)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let second: i32 = sqlx::query_scalar("SELECT public.letsorder_gathering_lock_expired($1)")
        .bind(10_i32)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!((first, second), (1, 0));
    let status: String = sqlx::query_scalar("SELECT status FROM gatherings WHERE id = $1")
        .bind(&gathering_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(status, "locked");
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn reading_expired_gathering_locks_it_once() {
    let pool = db::connect_test_database().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL request.jwt.claims = '{\"role\":\"service_role\"}'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let _: bool = sqlx::query_scalar("SELECT public.letsorder_auth_reconcile_admin($1)")
        .bind("hash")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let token = Uuid::new_v4().to_string();
    let _: Value = sqlx::query_scalar("SELECT public.letsorder_auth_create_session($1,$2,$3)")
        .bind("00000000-0000-0000-0000-000000000001")
        .bind(&token)
        .bind(Utc::now() + Duration::hours(1))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO gatherings (id,title,invite_code,status,expires_at) VALUES ($1,'Expired','expired','active',$2)")
        .bind(&id)
        .bind(Utc::now() - Duration::minutes(1))
        .execute(&mut *tx)
        .await
        .unwrap();
    let first: Value =
        sqlx::query_scalar("SELECT public.letsorder_gathering_sync_expired($1,$2,$3,$4)")
            .bind(&token)
            .bind("expired")
            .bind(false)
            .bind(Uuid::new_v4().to_string())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(first["status"], "locked");
    let second: Value =
        sqlx::query_scalar("SELECT public.letsorder_gathering_sync_expired($1,$2,$3,$4)")
            .bind(&token)
            .bind(&id)
            .bind(true)
            .bind(Uuid::new_v4().to_string())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(second["status"], "locked");
    let logs: i64 = sqlx::query_scalar("SELECT count(*) FROM activity_logs WHERE gathering_id=$1")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(logs, 1);
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn gathering_creation_requires_admin_and_service_role() {
    let pool = db::connect_test_database().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL request.jwt.claims = '{\"role\":\"service_role\"}'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let result: Value = sqlx::query_scalar(
        "SELECT public.letsorder_gathering_create($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind("invalid-token")
    .bind(Uuid::new_v4().to_string())
    .bind("Unwanted")
    .bind(None::<String>)
    .bind("unwanted")
    .bind(None::<chrono::DateTime<Utc>>)
    .bind(Utc::now() + Duration::hours(1))
    .bind(Uuid::new_v4().to_string())
    .bind("Host")
    .bind("hash")
    .bind("token")
    .bind(Uuid::new_v4().to_string())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(result["error"], "forbidden");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM gatherings")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(count, 0);
    tx.rollback().await.unwrap();
}

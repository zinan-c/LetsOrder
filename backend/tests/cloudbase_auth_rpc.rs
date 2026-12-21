use chrono::{Duration, Utc};
use letsorder_backend::db;
use serde_json::Value;
use uuid::Uuid;

#[tokio::test]
async fn auth_rpc_registers_and_reads_session_atomically() {
    let pool = db::connect_test_database().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL request.jwt.claims = '{\"role\":\"service_role\"}'")
        .execute(&mut *tx)
        .await
        .unwrap();

    let user_id = Uuid::new_v4().to_string();
    let participant_id = Uuid::new_v4().to_string();
    let token = Uuid::new_v4().to_string();
    let result: Value =
        sqlx::query_scalar("SELECT public.letsorder_auth_register($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(&user_id)
            .bind("test-person")
            .bind("Test Person")
            .bind("test-hash")
            .bind(&token)
            .bind(Utc::now() + Duration::hours(48))
            .bind(&participant_id)
            .bind(None::<String>)
            .bind(None::<String>)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(result["user"]["id"], user_id);
    assert_eq!(result["token"], token);
    assert!(result["participant"].is_null());

    let lookup: Value = sqlx::query_scalar("SELECT public.letsorder_auth_lookup($1)")
        .bind("test-person")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(lookup["password_hash"], "test-hash");
    let session_user: Value =
        sqlx::query_scalar("SELECT public.letsorder_auth_user_from_token($1)")
            .bind(&token)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(session_user["id"], user_id);
    assert!(session_user.get("password_hash").is_none());

    let _: bool = sqlx::query_scalar("SELECT public.letsorder_auth_logout($1)")
        .bind(&token)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let after_logout: Option<Value> =
        sqlx::query_scalar("SELECT public.letsorder_auth_user_from_token($1)")
            .bind(&token)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(after_logout.is_none());
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn auth_rpc_rejects_non_service_role() {
    let pool = db::connect_test_database().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL request.jwt.claims = '{\"role\":\"anon\"}'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let result: Result<Value, _> = sqlx::query_scalar("SELECT public.letsorder_auth_lookup($1)")
        .bind("suite-admin")
        .fetch_one(&mut *tx)
        .await;
    assert!(result.is_err());
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn registration_failure_rolls_back_user_and_session() {
    let pool = db::connect_test_database().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL request.jwt.claims = '{\"role\":\"service_role\"}'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let result: Value =
        sqlx::query_scalar("SELECT public.letsorder_auth_register($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(Uuid::new_v4().to_string())
            .bind("missing-gathering")
            .bind("Missing Gathering")
            .bind("test-hash")
            .bind(Uuid::new_v4().to_string())
            .bind(Utc::now() + Duration::hours(48))
            .bind(Uuid::new_v4().to_string())
            .bind(None::<String>)
            .bind(Some("does-not-exist"))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(result["error"], "gathering_not_found");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(count, 0);
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn admin_reconcile_rotates_sessions_only_when_requested() {
    let pool = db::connect_test_database().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL request.jwt.claims = '{\"role\":\"service_role\"}'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let rotated: bool = sqlx::query_scalar("SELECT public.letsorder_auth_reconcile_admin($1)")
        .bind("first-hash")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(!rotated);
    let admin: Value = sqlx::query_scalar("SELECT public.letsorder_auth_lookup($1)")
        .bind("suite-admin")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(admin["password_hash"], "first-hash");
    let token = Uuid::new_v4().to_string();
    let _: Value = sqlx::query_scalar("SELECT public.letsorder_auth_create_session($1,$2,$3)")
        .bind(admin["id"].as_str().unwrap())
        .bind(&token)
        .bind(Utc::now() + Duration::hours(1))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let rotated: bool = sqlx::query_scalar("SELECT public.letsorder_auth_reconcile_admin($1)")
        .bind("second-hash")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(rotated);
    let old_session: Option<Value> =
        sqlx::query_scalar("SELECT public.letsorder_auth_user_from_token($1)")
            .bind(&token)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(old_session.is_none());
    tx.rollback().await.unwrap();
}

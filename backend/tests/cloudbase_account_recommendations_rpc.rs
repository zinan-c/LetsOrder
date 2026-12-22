use letsorder_backend::db;
use serde_json::Value;
use uuid::Uuid;

#[tokio::test]
async fn account_members_and_recommendations_enforce_session_permissions() {
    let pool = db::connect_test_database().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL request.jwt.claims = '{\"role\":\"service_role\"}'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let admin = Uuid::new_v4().to_string();
    let alice = Uuid::new_v4().to_string();
    let bob = Uuid::new_v4().to_string();
    for (id, username, role) in [
        (&admin, "admin", "admin"),
        (&alice, "alice", "user"),
        (&bob, "bob", "user"),
    ] {
        sqlx::query("INSERT INTO users(id,username,display_name,password_hash,role) VALUES ($1,$2,$2,'old-hash',$3)")
            .bind(id).bind(username).bind(role).execute(&mut *tx).await.unwrap();
    }
    for (token, user_id) in [
        ("admin-token", &admin),
        ("alice-token", &alice),
        ("alice-old", &alice),
        ("bob-token", &bob),
    ] {
        sqlx::query("INSERT INTO auth_sessions(token,user_id,expires_at) VALUES ($1,$2,now()+interval '1 day')")
            .bind(token).bind(user_id).execute(&mut *tx).await.unwrap();
    }
    let gathering = Uuid::new_v4().to_string();
    let private_gathering = Uuid::new_v4().to_string();
    for (id, code) in [
        (&gathering, "public-dinner"),
        (&private_gathering, "private-dinner"),
    ] {
        sqlx::query("INSERT INTO gatherings(id,title,invite_code,status,expires_at) VALUES ($1,'Dinner',$2,'active',now()+interval '1 day')")
            .bind(id).bind(code).execute(&mut *tx).await.unwrap();
    }
    let alice_participant = Uuid::new_v4().to_string();
    let bob_participant = Uuid::new_v4().to_string();
    for (id, gathering_id, user_id, name) in [
        (&alice_participant, &gathering, &alice, "alice"),
        (&bob_participant, &private_gathering, &bob, "bob"),
    ] {
        sqlx::query("INSERT INTO participants(id,gathering_id,user_id,display_name,role,access_token_hash) VALUES ($1,$2,$3,$4,'participant','hash')")
            .bind(id).bind(gathering_id).bind(user_id).bind(name).execute(&mut *tx).await.unwrap();
    }
    for (id, gathering_id, participant_id, name) in [
        (
            Uuid::new_v4().to_string(),
            &gathering,
            &alice_participant,
            "Soup",
        ),
        (
            Uuid::new_v4().to_string(),
            &private_gathering,
            &bob_participant,
            "Secret pie",
        ),
    ] {
        sqlx::query("INSERT INTO menu_items(id,gathering_id,created_by,name,quantity,owner_name,status) VALUES ($1,$2,$3,$4,2,'Chef','done')")
            .bind(id).bind(gathering_id).bind(participant_id).bind(name).execute(&mut *tx).await.unwrap();
    }

    let forbidden: Value = sqlx::query_scalar("SELECT letsorder_auth_list_members('alice-token')")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(forbidden["error"], "forbidden");
    let members: Value = sqlx::query_scalar("SELECT letsorder_auth_list_members('admin-token')")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(members.as_array().unwrap().len(), 3);
    assert!(members[0].get("password_hash").is_none());
    let denied: Value =
        sqlx::query_scalar("SELECT letsorder_auth_update_member('alice-token',$1,'Hacked',NULL)")
            .bind(&bob)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(denied["error"], "forbidden");

    let updated: Value = sqlx::query_scalar(
        "SELECT letsorder_auth_update_account('alice-token','Alice New','new-hash')",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(updated["display_name"], "Alice New");
    assert!(updated.get("password_hash").is_none());
    let old_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM auth_sessions WHERE token='alice-old'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(old_count, 0);
    let participant_name: String =
        sqlx::query_scalar("SELECT display_name FROM participants WHERE id=$1")
            .bind(&alice_participant)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(participant_name, "Alice New");

    let changed: Value = sqlx::query_scalar(
        "SELECT letsorder_auth_update_member('admin-token',$1,'Bob New','next-hash')",
    )
    .bind(&bob)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(changed["display_name"], "Bob New");
    let bob_sessions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM auth_sessions WHERE user_id=$1")
            .bind(&bob)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(bob_sessions, 0);

    let visible: Value =
        sqlx::query_scalar("SELECT letsorder_chef_recommendations('alice-token','Chef',8)")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(visible.as_array().unwrap().len(), 1);
    assert_eq!(visible[0]["name"], "Soup");
    let all: Value =
        sqlx::query_scalar("SELECT letsorder_chef_recommendations('admin-token','Chef',8)")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(all.as_array().unwrap().len(), 2);
    let missing: Value =
        sqlx::query_scalar("SELECT letsorder_chef_recommendations('missing','Chef',8)")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(missing["error"], "forbidden");
    tx.rollback().await.unwrap();
}

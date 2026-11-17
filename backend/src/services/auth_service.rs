use argon2::{
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
    password_hash::{SaltString, rand_core::OsRng},
};
use chrono::{Duration, Utc};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use std::sync::{Arc, LazyLock};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::{
    db::DbPool,
    errors::{AppError, AppResult},
    models::{
        AuthResponse, LoginRequest, Participant, ParticipantRow, RegisterRequest,
        UpdateAccountRequest, UpdateMemberRequest, User, UserRow,
    },
};

const PASSWORD_SALT: &str = "letsorder-auth-v1";
const SYSTEM_ADMIN_ID: &str = "00000000-0000-0000-0000-000000000001";
const SYSTEM_ADMIN_USERNAME: &str = "suite-admin";
const SESSION_TTL_HOURS: i64 = 48;
const HASH_SCHEME_SHA256: &str = "sha256";
const MAX_CONCURRENT_PASSWORD_OPERATIONS: usize = 4;

static PASSWORD_CRYPTO_SLOTS: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(MAX_CONCURRENT_PASSWORD_OPERATIONS)));

pub async fn login(pool: &DbPool, payload: LoginRequest) -> AppResult<AuthResponse> {
    let username = payload.username.trim();
    if username.is_empty() || payload.password.is_empty() {
        return Err(AppError::Validation(
            "username and password are required".to_string(),
        ));
    }

    let row: Option<(String, String)> = sqlx::query_as(
        r#"
        SELECT id, password_hash
        FROM users
        WHERE username = $1
        "#,
    )
    .bind(username)
    .fetch_optional(pool)
    .await?;

    let Some((user_id, password_hash)) = row else {
        return Err(AppError::Forbidden);
    };
    let user_id = parse_uuid(&user_id)?;

    if !verify_password(&payload.password, &password_hash).await? {
        return Err(AppError::Forbidden);
    }

    if !password_hash.starts_with("$argon2") {
        sqlx::query("UPDATE users SET password_hash = $1, updated_at = $2 WHERE id = $3")
            .bind(hash_password(&payload.password).await?)
            .bind(Utc::now())
            .bind(user_id.to_string())
            .execute(pool)
            .await?;
    }

    let token = create_session(pool, user_id).await?;
    let user = get_user_by_id(pool, user_id).await?;

    Ok(AuthResponse {
        user,
        token,
        generated_password: None,
        participant: None,
    })
}

pub async fn reconcile_system_admin_credential(
    pool: &DbPool,
    admin_password: &str,
) -> AppResult<bool> {
    let default_user_id = Uuid::parse_str(SYSTEM_ADMIN_ID)
        .map_err(|error| AppError::Validation(format!("invalid system admin id: {error}")))?;
    let mut transaction = pool.begin().await?;
    let existing: Option<(String, String)> = sqlx::query_as(
        r#"
        SELECT id, password_hash
        FROM users
        WHERE username = $1
        "#,
    )
    .bind(SYSTEM_ADMIN_USERNAME)
    .fetch_optional(&mut *transaction)
    .await?;
    let now = Utc::now();

    let (user_id, credential_rotated) = match existing {
        Some((user_id, stored_hash)) => {
            let user_id = parse_uuid(&user_id)?;
            let credential_matches = verify_password(admin_password, &stored_hash).await?;
            let should_rehash = !stored_hash.starts_with("$argon2");

            if !credential_matches || should_rehash {
                sqlx::query(
                    r#"
                    UPDATE users
                    SET display_name = $1, password_hash = $2, role = 'admin', updated_at = $3
                    WHERE id = $4
                    "#,
                )
                .bind(SYSTEM_ADMIN_USERNAME)
                .bind(hash_password(admin_password).await?)
                .bind(now)
                .bind(user_id.to_string())
                .execute(&mut *transaction)
                .await?;
            }

            (user_id, !credential_matches)
        }
        None => {
            sqlx::query(
                r#"
                INSERT INTO users (
                    id, username, display_name, password_hash, role, created_at, updated_at
                )
                VALUES ($1, $2, $3, $4, 'admin', $5, $6)
                "#,
            )
            .bind(default_user_id.to_string())
            .bind(SYSTEM_ADMIN_USERNAME)
            .bind(SYSTEM_ADMIN_USERNAME)
            .bind(hash_password(admin_password).await?)
            .bind(now)
            .bind(now)
            .execute(&mut *transaction)
            .await?;

            (default_user_id, false)
        }
    };

    if credential_rotated {
        sqlx::query("DELETE FROM auth_sessions WHERE user_id = $1")
            .bind(user_id.to_string())
            .execute(&mut *transaction)
            .await?;
    }

    transaction.commit().await?;
    Ok(credential_rotated)
}

pub async fn register(pool: &DbPool, payload: RegisterRequest) -> AppResult<AuthResponse> {
    let display_name = payload.display_name.trim();
    if display_name.is_empty() {
        return Err(AppError::Validation("display_name is required".to_string()));
    }
    validate_display_name(display_name)?;

    let generated_password = random_password();
    let gathering_id = if let Some(gathering_id) = payload.gathering_id {
        Some(gathering_id)
    } else if let Some(invite_code) = payload.invite_code.as_deref() {
        Some(gathering_id_by_invite_code(pool, invite_code).await?)
    } else {
        None
    };
    let password_hash = hash_password(&generated_password).await?;
    loop {
        let username = unique_username(pool, display_name).await?;
        let user_id = Uuid::new_v4();
        let now = Utc::now();
        let mut transaction = pool.begin().await?;

        let insert_result = sqlx::query(
            r#"
            INSERT INTO users (
                id, username, display_name, password_hash, role, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, 'user', $5, $6)
            ON CONFLICT(username) DO NOTHING
            "#,
        )
        .bind(user_id.to_string())
        .bind(&username)
        .bind(display_name)
        .bind(&password_hash)
        .bind(now)
        .bind(now)
        .execute(&mut *transaction)
        .await?;

        if insert_result.rows_affected() == 0 {
            continue;
        }

        let participant_id = if let Some(gathering_id) = gathering_id {
            Some(
                ensure_participant_for_user_tx(
                    &mut transaction,
                    gathering_id,
                    user_id,
                    display_name,
                )
                .await?,
            )
        } else {
            None
        };
        let token = create_session_tx(&mut transaction, user_id).await?;
        transaction.commit().await?;
        let participant = if let Some(participant_id) = participant_id {
            Some(get_participant_by_id(pool, participant_id).await?)
        } else {
            None
        };
        let user = get_user_by_id(pool, user_id).await?;

        return Ok(AuthResponse {
            user,
            token,
            generated_password: Some(generated_password.clone()),
            participant,
        });
    }
}

pub async fn me(pool: &DbPool, token: &str) -> AppResult<User> {
    let user = user_from_token(pool, token).await?;
    Ok(user)
}

pub async fn logout(pool: &DbPool, token: &str) -> AppResult<()> {
    sqlx::query(
        r#"
        DELETE FROM auth_sessions
        WHERE token = $1
        "#,
    )
    .bind(token.trim())
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn create_websocket_ticket(pool: &DbPool, token: &str) -> AppResult<String> {
    let user = user_from_token(pool, token).await?;
    let ticket = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO websocket_tickets (ticket, user_id, expires_at) VALUES ($1, $2, $3)")
        .bind(&ticket)
        .bind(user.id.to_string())
        .bind(Utc::now() + Duration::minutes(1))
        .execute(pool)
        .await?;
    Ok(ticket)
}

pub async fn consume_websocket_ticket(pool: &DbPool, ticket: &str) -> AppResult<User> {
    let Some((user_id,)) = sqlx::query_as::<_, (String,)>(
        r#"
        DELETE FROM websocket_tickets
        WHERE ticket = $1 AND expires_at > $2
        RETURNING user_id
        "#,
    )
    .bind(ticket.trim())
    .bind(Utc::now())
    .fetch_optional(pool)
    .await?
    else {
        return Err(AppError::Unauthorized);
    };
    get_user_by_id(pool, parse_uuid(&user_id)?).await
}

pub async fn cleanup_expired_websocket_tickets(pool: &DbPool) -> AppResult<u64> {
    let result = sqlx::query("DELETE FROM websocket_tickets WHERE expires_at <= $1")
        .bind(Utc::now())
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

pub async fn update_account(
    pool: &DbPool,
    token: &str,
    payload: UpdateAccountRequest,
) -> AppResult<User> {
    let user = user_from_token(pool, token).await?;
    if user.username == SYSTEM_ADMIN_USERNAME {
        return Ok(user);
    }

    let display_name = payload
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(user.display_name.as_str());
    validate_display_name(display_name)?;
    if let Some(password) = payload.password.as_deref()
        && password.len() < 8
    {
        return Err(AppError::Validation(
            "password must be at least 8 characters".to_string(),
        ));
    }
    let password_hash = match payload.password.as_deref() {
        Some(password) if !password.is_empty() => Some(hash_password(password).await?),
        _ => None,
    };
    let password_changed = password_hash.is_some();
    let now = Utc::now();
    let mut transaction = pool.begin().await?;

    sqlx::query(
        r#"
        UPDATE users
        SET display_name = $1,
            password_hash = COALESCE($2, password_hash),
            updated_at = $3
        WHERE id = $4
        "#,
    )
    .bind(display_name)
    .bind(password_hash)
    .bind(now)
    .bind(user.id.to_string())
    .execute(&mut *transaction)
    .await?;

    if password_changed {
        sqlx::query("DELETE FROM auth_sessions WHERE user_id = $1 AND token != $2")
            .bind(user.id.to_string())
            .bind(token)
            .execute(&mut *transaction)
            .await?;
    }

    sqlx::query(
        r#"
        UPDATE participants
        SET display_name = $1, updated_at = $2
        WHERE user_id = $3
        "#,
    )
    .bind(display_name)
    .bind(now)
    .bind(user.id.to_string())
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;

    get_user_by_id(pool, user.id).await
}

pub async fn list_members(pool: &DbPool, token: &str) -> AppResult<Vec<User>> {
    ensure_admin_token(pool, token).await?;

    let rows = sqlx::query_as::<_, UserRow>(
        r#"
        SELECT id, username, display_name, role, created_at, updated_at
        FROM users
        ORDER BY
            CASE WHEN role = 'admin' THEN 0 ELSE 1 END,
            LOWER(display_name) ASC,
            created_at DESC
        "#,
    )
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(TryInto::try_into).collect()
}

pub async fn update_member(
    pool: &DbPool,
    token: &str,
    user_id: Uuid,
    payload: UpdateMemberRequest,
) -> AppResult<User> {
    ensure_admin_token(pool, token).await?;
    let target = get_user_by_id(pool, user_id).await?;

    if target.username == SYSTEM_ADMIN_USERNAME {
        return Ok(target);
    }

    let display_name = payload
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(target.display_name.as_str());
    validate_display_name(display_name)?;
    if let Some(password) = payload.password.as_deref()
        && password.len() < 8
    {
        return Err(AppError::Validation(
            "password must be at least 8 characters".to_string(),
        ));
    }
    let password_hash = match payload.password.as_deref() {
        Some(password) if !password.is_empty() => Some(hash_password(password).await?),
        _ => None,
    };
    let password_changed = password_hash.is_some();
    let now = Utc::now();
    let mut transaction = pool.begin().await?;

    sqlx::query(
        r#"
        UPDATE users
        SET display_name = $1,
            password_hash = COALESCE($2, password_hash),
            updated_at = $3
        WHERE id = $4
        "#,
    )
    .bind(display_name)
    .bind(password_hash)
    .bind(now)
    .bind(user_id.to_string())
    .execute(&mut *transaction)
    .await?;

    if password_changed {
        sqlx::query("DELETE FROM auth_sessions WHERE user_id = $1")
            .bind(user_id.to_string())
            .execute(&mut *transaction)
            .await?;
    }

    sqlx::query(
        r#"
        UPDATE participants
        SET display_name = $1, updated_at = $2
        WHERE user_id = $3
        "#,
    )
    .bind(display_name)
    .bind(now)
    .bind(user_id.to_string())
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;

    get_user_by_id(pool, user_id).await
}

pub async fn user_from_token(pool: &DbPool, token: &str) -> AppResult<User> {
    let token = token.trim();
    if token.is_empty() {
        return Err(AppError::Forbidden);
    }

    let session: Option<(String, Option<chrono::DateTime<Utc>>)> = sqlx::query_as(
        r#"
        SELECT user_id, expires_at
        FROM auth_sessions
        WHERE token = $1
        "#,
    )
    .bind(token)
    .fetch_optional(pool)
    .await?;

    let Some((user_id, expires_at)) = session else {
        return Err(AppError::Unauthorized);
    };
    let user_id = parse_uuid(&user_id)?;

    if expires_at.is_some_and(|value| value <= Utc::now()) {
        logout(pool, token).await?;
        return Err(AppError::Unauthorized);
    }

    get_user_by_id(pool, user_id).await
}

pub async fn ensure_participant_for_user(
    pool: &DbPool,
    gathering_id: Uuid,
    user_id: Uuid,
) -> AppResult<Participant> {
    let user = get_user_by_id(pool, user_id).await?;
    if user.role == "admin" {
        return Err(AppError::Forbidden);
    }

    let mut retries = 0;
    let participant_id = loop {
        let mut transaction = pool.begin().await?;
        match ensure_participant_for_user_tx(
            &mut transaction,
            gathering_id,
            user_id,
            &user.display_name,
        )
        .await
        {
            Ok(participant_id) => match transaction.commit().await {
                Ok(()) => break participant_id,
                Err(error) if is_retryable_postgres_transaction(&error) => {
                    if retries >= 2 {
                        return Err(AppError::Database(error));
                    }
                    retries += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                }
                Err(error) => return Err(AppError::Database(error)),
            },
            Err(AppError::Database(error)) if is_retryable_postgres_transaction(&error) => {
                if retries >= 2 {
                    return Err(AppError::Database(error));
                }
                retries += 1;
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            Err(error) => return Err(error),
        }
    };
    get_participant_by_id(pool, participant_id).await
}

fn is_retryable_postgres_transaction(error: &sqlx::Error) -> bool {
    error.as_database_error().and_then(|db| db.code()).is_some_and(|code| code == "40001" || code == "40P01")
}

async fn ensure_participant_for_user_tx(
    transaction: &mut Transaction<'_, Postgres>,
    gathering_id: Uuid,
    user_id: Uuid,
    display_name: &str,
) -> AppResult<Uuid> {
    if let Some((participant_id,)) = sqlx::query_as::<_, (String,)>(
        "SELECT id FROM participants WHERE gathering_id = $1 AND user_id = $2",
    )
    .bind(gathering_id.to_string())
    .bind(user_id.to_string())
    .fetch_optional(&mut **transaction)
    .await?
    {
        return parse_uuid(&participant_id);
    }

    let participant_id = Uuid::new_v4();
    let now = Utc::now();
    let result = sqlx::query(
        r#"
        INSERT INTO participants (
            id, gathering_id, user_id, display_name, role, access_token_hash, joined_at, created_at, updated_at
        )
        VALUES ($1, $2, $3, $4, 'participant', $5, $6, $7, $8)
        ON CONFLICT (gathering_id, user_id) WHERE user_id IS NOT NULL DO NOTHING
        "#,
    )
    .bind(participant_id.to_string())
    .bind(gathering_id.to_string())
    .bind(user_id.to_string())
    .bind(display_name)
    .bind(Uuid::new_v4().to_string())
    .bind(now)
    .bind(now)
    .bind(now)
    .execute(&mut **transaction)
    .await?;

    if result.rows_affected() == 0 {
        let existing = sqlx::query_as::<_, (String,)>(
            "SELECT id FROM participants WHERE gathering_id = $1 AND user_id = $2",
        )
        .bind(gathering_id.to_string())
        .bind(user_id.to_string())
        .fetch_one(&mut **transaction)
        .await?;
        return parse_uuid(&existing.0);
    }

    sqlx::query(
        r#"
        INSERT INTO activity_logs (
            id, gathering_id, actor_id, action, target_type, target_id, detail, created_at
        )
        VALUES ($1, $2, $3, 'participant_joined', 'participant', $4, NULL, $5)
        "#,
    )
    .bind(Uuid::new_v4().to_string())
    .bind(gathering_id.to_string())
    .bind(participant_id.to_string())
    .bind(participant_id.to_string())
    .bind(now)
    .execute(&mut **transaction)
    .await?;

    Ok(participant_id)
}

pub async fn participant_for_user(
    pool: &DbPool,
    gathering_id: Uuid,
    user_id: Uuid,
) -> AppResult<Option<Participant>> {
    let participant_id = sqlx::query_as::<_, (String,)>(
        r#"
        SELECT id
        FROM participants
        WHERE gathering_id = $1 AND user_id = $2
        "#,
    )
    .bind(gathering_id.to_string())
    .bind(user_id.to_string())
    .fetch_optional(pool)
    .await?
    .map(|(participant_id,)| participant_id);

    match participant_id {
        Some(participant_id) => get_participant_by_id(pool, parse_uuid(&participant_id)?)
            .await
            .map(Some),
        None => Ok(None),
    }
}

async fn create_session(pool: &DbPool, user_id: Uuid) -> AppResult<String> {
    let mut transaction = pool.begin().await?;
    let token = create_session_tx(&mut transaction, user_id).await?;
    transaction.commit().await?;
    Ok(token)
}

async fn create_session_tx(
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> AppResult<String> {
    let token = Uuid::new_v4().to_string();
    let now = Utc::now();
    let expires_at = now + Duration::hours(SESSION_TTL_HOURS);
    sqlx::query(
        r#"
        INSERT INTO auth_sessions (token, user_id, created_at, expires_at)
        VALUES ($1, $2, $3, $4)
        "#,
    )
    .bind(&token)
    .bind(user_id.to_string())
    .bind(now)
    .bind(expires_at)
    .execute(&mut **transaction)
    .await?;

    Ok(token)
}

async fn ensure_admin_token(pool: &DbPool, token: &str) -> AppResult<User> {
    let user = user_from_token(pool, token).await?;

    if user.role == "admin" {
        Ok(user)
    } else {
        Err(AppError::Forbidden)
    }
}

async fn gathering_id_by_invite_code(pool: &DbPool, invite_code: &str) -> AppResult<Uuid> {
    let invite_code = invite_code.trim();
    if invite_code.is_empty() {
        return Err(AppError::Validation("invite_code is required".to_string()));
    }

    sqlx::query_as::<_, (String,)>(
        r#"
        SELECT id
        FROM gatherings
        WHERE invite_code = $1
        "#,
    )
    .bind(invite_code)
    .fetch_optional(pool)
    .await?
    .map(|(gathering_id,)| parse_uuid(&gathering_id))
    .transpose()?
    .ok_or(AppError::NotFound)
}

async fn get_user_by_id(pool: &DbPool, user_id: Uuid) -> AppResult<User> {
    let row = sqlx::query_as::<_, UserRow>(
        r#"
        SELECT id, username, display_name, role, created_at, updated_at
        FROM users
        WHERE id = $1
        "#,
    )
    .bind(user_id.to_string())
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;

    row.try_into()
}

async fn get_participant_by_id(pool: &DbPool, participant_id: Uuid) -> AppResult<Participant> {
    let row = sqlx::query_as::<_, ParticipantRow>(
        r#"
        SELECT id, gathering_id, user_id, display_name, role, last_menu_activity_at,
               joined_at, created_at, updated_at
        FROM participants
        WHERE id = $1
        "#,
    )
    .bind(participant_id.to_string())
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;

    row.try_into()
}

async fn unique_username(pool: &DbPool, display_name: &str) -> AppResult<String> {
    let base = slugify_username(display_name);
    let mut candidate = base.clone();
    let mut suffix = 2;

    loop {
        let exists: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE username = $1")
            .bind(&candidate)
            .fetch_one(pool)
            .await?;

        if exists.0 == 0 {
            return Ok(candidate);
        }

        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
}

fn slugify_username(display_name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;

    for character in display_name.trim().to_lowercase().chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }

    while slug.ends_with('-') {
        slug.pop();
    }

    if slug.is_empty() {
        format!("user-{}", &Uuid::new_v4().simple().to_string()[..8])
    } else {
        slug
    }
}

fn random_password() -> String {
    Uuid::new_v4().simple().to_string()[..12].to_string()
}

async fn hash_password(password: &str) -> AppResult<String> {
    let password = password.to_string();
    run_password_operation(move || hash_password_sync(&password)).await
}

async fn verify_password(password: &str, stored_hash: &str) -> AppResult<bool> {
    let password = password.to_string();
    let stored_hash = stored_hash.to_string();
    run_password_operation(move || verify_password_sync(&password, &stored_hash)).await
}

async fn run_password_operation<T, F>(operation: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let permit = PASSWORD_CRYPTO_SLOTS
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| password_worker_error())?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        operation()
    })
    .await
    .map_err(|_| password_worker_error())
}

fn password_worker_error() -> AppError {
    AppError::Database(sqlx::Error::Protocol(
        "password crypto worker terminated".to_string(),
    ))
}

fn hash_password_sync(password: &str) -> String {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .expect("argon2 password hashing should succeed")
        .to_string()
}

fn verify_password_sync(password: &str, stored_hash: &str) -> bool {
    if stored_hash.starts_with("$argon2") {
        return PasswordHash::new(stored_hash).ok().is_some_and(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        });
    }

    if let Some((scheme, rest)) = stored_hash.split_once('$')
        && scheme == HASH_SCHEME_SHA256
    {
        let Some((salt, _digest)) = rest.split_once('$') else {
            return false;
        };

        return salted_sha256_password(password, salt) == stored_hash;
    }

    stored_hash == legacy_hash_password(password)
}

fn salted_sha256_password(password: &str, salt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(password.as_bytes());
    let digest = hasher.finalize();

    format!("{HASH_SCHEME_SHA256}${salt}${}", encode_hex(&digest))
}

fn legacy_hash_password(password: &str) -> String {
    let input = format!("{PASSWORD_SALT}:{password}");
    let mut hash = 0xcbf29ce484222325u64;

    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }

    format!("{hash:016x}")
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);

    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }

    output
}

fn validate_display_name(display_name: &str) -> AppResult<()> {
    if display_name
        .trim()
        .eq_ignore_ascii_case(SYSTEM_ADMIN_USERNAME)
    {
        return Err(AppError::Validation(
            "这是系统管理员账号名称，请使用系统管理员账号及密码登陆".to_string(),
        ));
    }

    Ok(())
}

fn parse_uuid(value: &str) -> AppResult<Uuid> {
    Uuid::parse_str(value).map_err(|error| AppError::Validation(format!("invalid uuid: {error}")))
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use crate::{
        db,
        models::{LoginRequest, RegisterRequest, UpdateAccountRequest, UpdateMemberRequest},
    };

    use super::{
        SYSTEM_ADMIN_USERNAME, login, reconcile_system_admin_credential, register, update_account,
        update_member,
    };

    async fn test_pool() -> db::DbPool {
        let database_path = format!("/tmp/letsorder-auth-password-{}.db", Uuid::new_v4());
        let pool = db::connect(&format!("sqlite://{database_path}?mode=rwc"))
            .await
            .expect("test database should connect");
        reconcile_system_admin_credential(&pool, "Admin_1234")
            .await
            .expect("system administrator should reconcile");
        pool
    }

    #[tokio::test]
    async fn account_password_update_preserves_boundary_whitespace() {
        let pool = test_pool().await;
        let registered = register(
            &pool,
            RegisterRequest {
                display_name: "Boundary Account".to_string(),
                gathering_id: None,
                invite_code: None,
            },
        )
        .await
        .expect("account should register");
        let password = "  CurrentPassword_123  ";

        let updated = update_account(
            &pool,
            &registered.token,
            UpdateAccountRequest {
                display_name: Some(" Updated Boundary Account ".to_string()),
                password: Some(password.to_string()),
            },
        )
        .await
        .expect("account password should update");
        assert_eq!(updated.display_name, "Updated Boundary Account");

        let logged_in = login(
            &pool,
            LoginRequest {
                username: updated.username.clone(),
                password: password.to_string(),
            },
        )
        .await
        .expect("the exact password should log in");
        assert_eq!(logged_in.user.id, updated.id);

        assert!(
            login(
                &pool,
                LoginRequest {
                    username: updated.username,
                    password: password.trim().to_string(),
                },
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn admin_member_password_update_preserves_boundary_whitespace() {
        let pool = test_pool().await;
        let admin = login(
            &pool,
            LoginRequest {
                username: SYSTEM_ADMIN_USERNAME.to_string(),
                password: "Admin_1234".to_string(),
            },
        )
        .await
        .expect("system administrator should log in");
        let member = register(
            &pool,
            RegisterRequest {
                display_name: "Managed Boundary Member".to_string(),
                gathering_id: None,
                invite_code: None,
            },
        )
        .await
        .expect("member should register");
        let password = "  MemberPassword_456  ";

        let updated = update_member(
            &pool,
            &admin.token,
            member.user.id,
            UpdateMemberRequest {
                display_name: Some(" Updated Managed Member ".to_string()),
                password: Some(password.to_string()),
            },
        )
        .await
        .expect("member password should update");
        assert_eq!(updated.display_name, "Updated Managed Member");

        let logged_in = login(
            &pool,
            LoginRequest {
                username: updated.username.clone(),
                password: password.to_string(),
            },
        )
        .await
        .expect("the exact member password should log in");
        assert_eq!(logged_in.user.id, updated.id);

        assert!(
            login(
                &pool,
                LoginRequest {
                    username: updated.username,
                    password: password.trim().to_string(),
                },
            )
            .await
            .is_err()
        );
    }
}

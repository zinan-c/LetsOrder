use anyhow::Context;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::time::Duration;
use uuid::Uuid;

pub mod cloudbase_auth;
pub mod cloudbase_gatherings;
pub mod cloudbase_menu;
pub mod cloudbase_photos;
pub mod cloudbase_review;
pub mod cloudbase_rpc;

pub type DbPool = PgPool;

pub async fn connect(database_url: &str) -> anyhow::Result<DbPool> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(10))
        .connect(database_url)
        .await
        .context("failed to connect to PostgreSQL")?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("failed to run database migrations")?;

    Ok(pool)
}

/// Creates a disposable database for integration tests. The configured test
/// role must have CREATEDB (the local Compose role does).
pub async fn connect_test_database() -> anyhow::Result<DbPool> {
    let base = std::env::var("LETSORDER_TEST_DATABASE_URL")
        .context("LETSORDER_TEST_DATABASE_URL is required for database tests")?;
    let mut url = url::Url::parse(&base).context("invalid test database URL")?;
    let name = format!("letsorder_test_{}", Uuid::new_v4().simple());
    let admin = PgPool::connect(&base).await?;
    sqlx::query(&format!("CREATE DATABASE {name}"))
        .execute(&admin)
        .await?;
    admin.close().await;
    url.set_path(&format!("/{name}"));
    connect(url.as_str()).await
}

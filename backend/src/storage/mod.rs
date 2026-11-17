use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use uuid::Uuid;

pub fn upload_dir() -> PathBuf {
    let resource_dir = std::env::var("LETSORDER_RESOURCE_DIR").unwrap_or_else(|_| {
        if Path::new("backend/resources").exists() {
            "backend/resources".to_string()
        } else {
            "resources".to_string()
        }
    });
    Path::new(&resource_dir).join("uploads")
}

/// Production must have its persistent upload mount ready before serving traffic.
pub async fn validate_upload_storage() -> anyhow::Result<()> {
    if std::env::var("LETSORDER_ENV").as_deref() != Ok("production") {
        return Ok(());
    }
    let dir = upload_dir();
    if !dir.is_dir() {
        bail!("persistent upload mount is missing: {}", dir.display());
    }
    let probe = dir.join(format!(".write-probe-{}", Uuid::new_v4()));
    tokio::fs::write(&probe, b"probe")
        .await
        .with_context(|| format!("upload mount is not writable: {}", dir.display()))?;
    tokio::fs::remove_file(&probe)
        .await
        .context("failed to remove upload mount write probe")?;
    Ok(())
}

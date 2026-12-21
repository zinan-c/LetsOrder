use std::net::SocketAddr;

use anyhow::Context;
use axum::http::{HeaderValue, Method, header};
use letsorder_backend::{config, db, routes, services, storage};
use tokio::{net::TcpListener, sync::broadcast, time};
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "letsorder_backend=debug,tower_http=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = config::Config::from_env()?;
    let (realtime_tx, _) = broadcast::channel(128);

    let allowed_origins = config
        .allowed_origins
        .iter()
        .filter_map(|origin| origin.parse::<HeaderValue>().ok())
        .collect::<Vec<_>>();
    let cors = CorsLayer::new()
        .allow_origin(allowed_origins)
        .allow_methods([Method::GET, Method::POST, Method::PATCH, Method::DELETE])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);
    let app = match config.database_backend {
        config::DatabaseBackend::Tcp => {
            storage::validate_upload_storage().await?;
            let pool =
                db::connect(config.database_url.as_deref().expect("validated TCP URL")).await?;
            services::auth_service::reconcile_system_admin_credential(
                &pool,
                &config.admin_password,
            )
            .await?;
            spawn_expired_gathering_lock_job(pool.clone(), realtime_tx.clone());
            routes::router(pool, realtime_tx)
        }
        config::DatabaseBackend::CloudbaseRpc => {
            let rpc = db::cloudbase_rpc::CloudbaseRpc::from_env()?;
            let photos_enabled = matches!(
                std::env::var("LETSORDER_ENABLE_PHOTOS").as_deref(),
                Ok("1" | "true")
            );
            if photos_enabled {
                storage::validate_upload_storage().await?;
                let _: serde_json::Value = rpc
                    .call(
                        "letsorder_photo_deleted_files",
                        &serde_json::json!({ "p_limit": 0 }),
                    )
                    .await
                    .context("CloudBase photo migration is not ready")?;
            }
            let probe: serde_json::Value = rpc
                .call("letsorder_rpc_probe", &serde_json::json!({}))
                .await
                .context("CloudBase RPC probe failed")?;
            anyhow::ensure!(
                probe == serde_json::json!({ "status": "ok" }),
                "unexpected CloudBase RPC probe result"
            );
            db::cloudbase_auth::reconcile_system_admin_credential(&rpc, &config.admin_password)
                .await
                .context("CloudBase auth migration is not ready")?;
            spawn_cloudbase_expiry_job(rpc.clone());
            if photos_enabled {
                spawn_cloudbase_photo_cleanup_job(rpc.clone());
            }
            routes::cloudbase::router(rpc, photos_enabled)
        }
    }
    .layer(cors)
    .layer(TraceLayer::new_for_http());

    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind server to {addr}"))?;

    tracing::info!("LetsOrder backend listening on http://{addr}");
    axum::serve(listener, app).await.context("server failed")?;

    Ok(())
}

fn spawn_expired_gathering_lock_job(
    pool: db::DbPool,
    realtime_tx: broadcast::Sender<routes::RealtimeEvent>,
) {
    tokio::spawn(async move {
        let mut interval = time::interval(time::Duration::from_secs(600));

        loop {
            interval.tick().await;
            match services::gathering_service::lock_expired_gatherings(&pool, 10).await {
                Ok(locked_gatherings) if !locked_gatherings.is_empty() => {
                    for gathering in &locked_gatherings {
                        let _ = realtime_tx.send(routes::RealtimeEvent {
                            event: "refresh".to_string(),
                            gathering_id: Some(gathering.id),
                        });
                    }
                    let _ = realtime_tx.send(routes::RealtimeEvent {
                        event: "active_gatherings_changed".to_string(),
                        gathering_id: None,
                    });
                    tracing::info!(
                        count = locked_gatherings.len(),
                        "auto locked expired gatherings"
                    );
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(error = %error, "failed to auto lock expired gatherings");
                }
            }
            if let Err(error) =
                services::auth_service::cleanup_expired_websocket_tickets(&pool).await
            {
                tracing::warn!(error = %error, "failed to clean up websocket tickets");
            }
            if let Err(error) =
                services::gathering_service::cleanup_deleted_photo_files(&pool, 20).await
            {
                tracing::warn!(error = %error, "failed to clean up deleted photo files");
            }
        }
    });
}

fn spawn_cloudbase_expiry_job(rpc: db::cloudbase_rpc::CloudbaseRpc) {
    tokio::spawn(async move {
        let mut interval = time::interval(time::Duration::from_secs(600));
        loop {
            interval.tick().await;
            match db::cloudbase_review::lock_expired(&rpc, 10).await {
                Ok(count) if count > 0 => tracing::info!(count, "auto locked expired gatherings"),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "failed to auto lock expired gatherings"),
            }
        }
    });
}

fn spawn_cloudbase_photo_cleanup_job(rpc: db::cloudbase_rpc::CloudbaseRpc) {
    tokio::spawn(async move {
        let mut interval = time::interval(time::Duration::from_secs(600));
        loop {
            interval.tick().await;
            match db::cloudbase_photos::cleanup_deleted(&rpc, 20).await {
                Ok(count) if count > 0 => tracing::info!(count, "cleaned deleted photo files"),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "failed to clean deleted photo files"),
            }
        }
    });
}

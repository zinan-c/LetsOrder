pub mod auth;
pub mod chefs;
pub mod cloudbase;
pub mod gatherings;
pub mod health;
pub mod realtime;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{Router, routing::get};
use serde::Serialize;
use tokio::sync::broadcast;
use tower_http::services::ServeDir;
use uuid::Uuid;

use crate::db::DbPool;

#[derive(Clone)]
pub struct AppState {
    pub pool: DbPool,
    pub realtime_tx: broadcast::Sender<RealtimeEvent>,
    pub login_limiter: LoginRateLimiter,
    pub register_limiter: RegisterRateLimiter,
}

#[derive(Clone, Default)]
pub struct LoginRateLimiter {
    attempts: Arc<Mutex<HashMap<String, LoginAttempt>>>,
}

struct LoginAttempt {
    failures: u32,
    blocked_until: Option<Instant>,
    last_attempt: Instant,
}

impl LoginRateLimiter {
    const MAX_FAILURES: u32 = 5;
    const BLOCK_DURATION: Duration = Duration::from_secs(60);

    pub fn is_blocked(&self, key: &str) -> bool {
        let Ok(mut attempts) = self.attempts.lock() else {
            return false;
        };
        let now = Instant::now();
        attempts.retain(|_, attempt| attempt.last_attempt + Self::BLOCK_DURATION > now);
        attempts
            .get(key)
            .and_then(|attempt| attempt.blocked_until)
            .is_some_and(|until| until > now)
    }

    pub fn record_failure(&self, key: &str) {
        let Ok(mut attempts) = self.attempts.lock() else {
            return;
        };
        let attempt = attempts.entry(key.to_string()).or_insert(LoginAttempt {
            failures: 0,
            blocked_until: None,
            last_attempt: Instant::now(),
        });
        attempt.failures += 1;
        attempt.last_attempt = Instant::now();
        if attempt.failures >= Self::MAX_FAILURES {
            attempt.blocked_until = Some(Instant::now() + Self::BLOCK_DURATION);
        }
    }

    pub fn clear(&self, key: &str) {
        if let Ok(mut attempts) = self.attempts.lock() {
            attempts.remove(key);
        }
    }
}

#[derive(Clone, Default)]
pub struct RegisterRateLimiter {
    attempts: Arc<Mutex<HashMap<String, RegisterAttempt>>>,
}

struct RegisterAttempt {
    attempts: u32,
    window_started: Instant,
}

impl RegisterRateLimiter {
    pub const MAX_ATTEMPTS: u32 = 20;
    const GLOBAL_MAX_ATTEMPTS: u32 = 120;
    const WINDOW: Duration = Duration::from_secs(60);

    /// Atomically consume one registration attempt for `key` if its window has room.
    pub fn try_acquire(&self, key: &str) -> bool {
        let Ok(mut attempts) = self.attempts.lock() else {
            return true;
        };
        let now = Instant::now();
        attempts.retain(|_, attempt| attempt.window_started + Self::WINDOW > now);

        let client_key = format!("client:{key}");
        let global_attempts = attempts.get("global").map_or(0, |attempt| attempt.attempts);
        let client_attempts = attempts
            .get(&client_key)
            .map_or(0, |attempt| attempt.attempts);
        if global_attempts >= Self::GLOBAL_MAX_ATTEMPTS || client_attempts >= Self::MAX_ATTEMPTS {
            return false;
        }

        for limit_key in ["global".to_string(), client_key] {
            let attempt = attempts.entry(limit_key).or_insert(RegisterAttempt {
                attempts: 0,
                window_started: now,
            });
            attempt.attempts += 1;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::RegisterRateLimiter;

    #[test]
    fn registration_limiter_enforces_client_and_global_budgets() {
        let limiter = RegisterRateLimiter::default();

        for _ in 0..RegisterRateLimiter::MAX_ATTEMPTS {
            assert!(limiter.try_acquire("client-a"));
        }
        assert!(!limiter.try_acquire("client-a"));

        for client_index in 0..100 {
            assert!(limiter.try_acquire(&format!("client-{client_index}")));
        }
        assert!(!limiter.try_acquire("another-client"));
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct RealtimeEvent {
    pub event: String,
    pub gathering_id: Option<Uuid>,
}

pub fn router(pool: DbPool, realtime_tx: broadcast::Sender<RealtimeEvent>) -> Router {
    let state = AppState {
        pool,
        realtime_tx,
        login_limiter: LoginRateLimiter::default(),
        register_limiter: RegisterRateLimiter::default(),
    };

    Router::new()
        .route("/health", get(health::health_check))
        .route("/ready", get(health::readiness_check))
        .route("/api/ws", get(realtime::websocket))
        .route(
            "/resources/uploads/{filename}",
            get(gatherings::serve_photo_resource),
        )
        .nest("/api/auth", auth::router())
        .nest("/api/chefs", chefs::router())
        .nest("/api/gatherings", gatherings::router())
        .nest("/api/menu-items", gatherings::menu_item_router())
        .nest("/api/photos", gatherings::photo_router())
        .nest_service(
            "/resources/mock",
            ServeDir::new(Path::new(&resource_dir()).join("mock")),
        )
        .with_state(state)
}

fn resource_dir() -> String {
    std::env::var("LETSORDER_RESOURCE_DIR").unwrap_or_else(|_| {
        if Path::new("backend/resources").exists() {
            "backend/resources".to_string()
        } else {
            "resources".to_string()
        }
    })
}

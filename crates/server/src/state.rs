//! Shared application state.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::config::Config;
use crate::crypto::FieldCipher;
use crate::events::EventHub;
use crate::rate_limit::RateLimiter;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    /// Runtime pool connected as the application role (RLS enforced).
    pub pool: PgPool,
    /// Owner/admin pool for migrations, bootstrap and job claiming only.
    pub admin_pool: PgPool,
    pub hub: EventHub,
    pub rate_limiter: RateLimiter,
    pub cipher: Arc<FieldCipher>,
    pub http: reqwest::Client,
    pub started_at: DateTime<Utc>,
}

impl AppState {
    /// Connect pools and run pending migrations (as admin/owner).
    pub async fn connect(cfg: Config) -> Result<Self, String> {
        let admin_pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(5)
            .connect(&cfg.database_admin_url)
            .await
            .map_err(|e| format!("failed to connect admin pool: {e}"))?;
        sqlx::migrate!("./migrations")
            .run(&admin_pool)
            .await
            .map_err(|e| format!("migration failed: {e}"))?;
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(20)
            .connect(&cfg.database_url)
            .await
            .map_err(|e| format!("failed to connect app pool: {e}"))?;
        let cipher = Arc::new(FieldCipher::new(cfg.field_key));
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|e| format!("failed to build http client: {e}"))?;
        Ok(Self {
            cfg: Arc::new(cfg),
            pool,
            admin_pool,
            hub: EventHub::new(),
            rate_limiter: RateLimiter::new(),
            cipher,
            http,
            started_at: Utc::now(),
        })
    }
}

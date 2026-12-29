//! Runtime configuration loaded from environment variables.

use std::env;

#[derive(Clone, Debug)]
pub struct Config {
    /// Application role connection (NOSUPERUSER, NOBYPASSRLS) used for all tenant traffic.
    pub database_url: String,
    /// Owner/admin connection used only for migrations, bootstrap and cross-tenant job claiming.
    pub database_admin_url: String,
    /// HS256 signing key for access tokens (>= 32 characters).
    pub jwt_secret: String,
    /// 32-byte AES-256-GCM key for encrypting identity fields at rest.
    pub field_key: [u8; 32],
    pub bind_addr: String,
    /// Base URL used to build the public identity link sent by SMS.
    pub public_base_url: String,
    /// `development` enables dev-only helpers (SMS outbox endpoint, console link).
    pub app_env: String,
    pub cors_origins: Vec<String>,
    pub access_ttl_secs: i64,
    pub refresh_ttl_days: i64,
    pub rate_limit_login_per_min: u32,
    pub rate_limit_public_per_min: u32,
    pub job_poll_ms: u64,
    pub webhook_backoff_secs: Vec<u64>,
    pub cookie_secure: bool,
    /// Polling interval (ms) for the background job worker.
    pub jobs_enabled: bool,
    /// Optional path to the built web UI (`dx build --web` output). When set, the server also
    /// serves the SPA with index.html fallback (single-binary deployment).
    pub ui_dist_dir: Option<String>,
}

fn env_parse<T: std::str::FromStr>(name: &str, default: T) -> Result<T, String> {
    match env::var(name) {
        Ok(v) if !v.trim().is_empty() => v
            .trim()
            .parse::<T>()
            .map_err(|_| format!("environment variable {name} has invalid value")),
        _ => Ok(default),
    }
}

fn env_bool(name: &str, default: bool) -> Result<bool, String> {
    match env::var(name) {
        Ok(v) => match v.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Ok(true),
            "0" | "false" | "no" | "off" => Ok(false),
            _ => Err(format!("environment variable {name} must be a boolean")),
        },
        Err(_) => Ok(default),
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let database_url =
            env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is required".to_string())?;
        let database_admin_url =
            env::var("DATABASE_ADMIN_URL").unwrap_or_else(|_| database_url.clone());
        let jwt_secret =
            env::var("JWT_SECRET").map_err(|_| "JWT_SECRET is required".to_string())?;
        if jwt_secret.chars().count() < 32 {
            return Err("JWT_SECRET must be at least 32 characters".to_string());
        }
        let key_raw = env::var("FIELD_ENCRYPTION_KEY").map_err(|_| {
            "FIELD_ENCRYPTION_KEY is required (32-byte base64 or 64-char hex)".to_string()
        })?;
        let field_key = crate::crypto::parse_key_32(&key_raw)?;
        let bind_addr = env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
        let public_base_url =
            env::var("PUBLIC_BASE_URL").unwrap_or_else(|_| "http://localhost:5173".to_string());
        let app_env = env::var("APP_ENV").unwrap_or_else(|_| "development".to_string());
        let cors_origins = env::var("CORS_ORIGINS")
            .unwrap_or_else(|_| "http://localhost:5173,http://127.0.0.1:5173".to_string())
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let access_ttl_secs = env_parse("ACCESS_TOKEN_TTL_SECS", 900i64)?;
        let refresh_ttl_days = env_parse("REFRESH_TOKEN_TTL_DAYS", 30i64)?;
        let rate_limit_login_per_min = env_parse("RATE_LIMIT_LOGIN_PER_MIN", 10u32)?;
        let rate_limit_public_per_min = env_parse("RATE_LIMIT_PUBLIC_PER_MIN", 5u32)?;
        let job_poll_ms = env_parse("JOB_POLL_MS", 1000u64)?;
        let webhook_backoff_secs = env::var("WEBHOOK_BACKOFF_SECS")
            .ok()
            .map(|raw| {
                raw.split(',')
                    .filter_map(|p| p.trim().parse::<u64>().ok())
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec![10, 60, 600, 3600, 21600]);
        let cookie_secure = env_bool("COOKIE_SECURE", app_env == "production")?;
        let jobs_enabled = env_bool("JOBS_ENABLED", true)?;
        let ui_dist_dir = env::var("UI_DIST_DIR")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        Ok(Self {
            database_url,
            database_admin_url,
            jwt_secret,
            field_key,
            bind_addr,
            public_base_url,
            app_env,
            cors_origins,
            access_ttl_secs,
            refresh_ttl_days,
            rate_limit_login_per_min,
            rate_limit_public_per_min,
            job_poll_ms,
            webhook_backoff_secs,
            cookie_secure,
            jobs_enabled,
            ui_dist_dir,
        })
    }

    pub fn is_development(&self) -> bool {
        self.app_env != "production"
    }
}

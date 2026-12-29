#![allow(dead_code)]
//! Shared integration-test harness: creates a throwaway PostgreSQL database per test,
//! applies migrations, builds a real axum router and provides a cookie-aware HTTP client.

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request};
use axum::Router;
use chrono::Utc;
use null_crm_server::bootstrap::{create_tenant, create_user_with_password, issue_api_key};
use null_crm_server::build_router;
use null_crm_server::config::Config;
use null_crm_server::crypto::{hmac_sha256_hex, FieldCipher};
use null_crm_server::state::AppState;
use null_crm_shared::dto::{Role, TenantSettings};
use serde_json::{json, Value};
use sqlx::postgres::PgConnectOptions;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

pub const TEST_PASSWORD: &str = "Demo@12345";

/// Next Saturday strictly after today (Tehran) — always in the future.
pub fn next_saturday() -> chrono::NaiveDate {
    let today = null_crm_server::availability::local_date_of(Utc::now());
    let current = i64::from(null_crm_shared::jalali::weekday_index(today));
    let mut add = (7 - current).rem_euclid(7);
    add = if add == 0 { 7 } else { add };
    today + chrono::Duration::days(add)
}

/// UTC instant for a Tehran local date + HH:MM.
pub fn tehran_at(date: chrono::NaiveDate, h: u32, m: u32) -> chrono::DateTime<Utc> {
    null_crm_server::availability::local_to_utc(
        date,
        chrono::NaiveTime::from_hms_opt(h, m, 0).expect("valid time"),
    )
}

/// Replace the database and (optionally) the user in a PostgreSQL URL.
pub fn build_db_url(base: &str, db: &str, username: Option<&str>) -> String {
    let mut url = reqwest::Url::parse(base).expect("valid postgres url");
    url.set_path(&format!("/{db}"));
    if let Some(u) = username {
        url.set_username(u).expect("set username");
        let _ = url.set_password(None);
    }
    url.to_string()
}

pub fn admin_base_url() -> String {
    std::env::var("TEST_DATABASE_ADMIN_URL")
        .or_else(|_| std::env::var("DATABASE_ADMIN_URL"))
        .unwrap_or_else(|_| "postgres://postgres@127.0.0.1:55432/postgres".to_string())
}

pub struct TestApp {
    pub state: AppState,
    pub router: Router,
    pub db: PgPool,
    pub db_name: String,
    admin_opts: PgConnectOptions,
}

impl TestApp {
    pub async fn new() -> Self {
        Self::new_with(|_| {}).await
    }

    pub async fn new_with(mutate: impl FnOnce(&mut Config)) -> Self {
        // Serialize database + migration setup inside this test process: concurrent
        // CREATE DATABASE / CREATE EXTENSION / CREATE ROLE from parallel tests can collide
        // on shared catalogs.
        static SETUP_LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
        let _guard = SETUP_LOCK
            .get_or_init(|| tokio::sync::Mutex::new(()))
            .lock()
            .await;

        let admin_opts: PgConnectOptions = admin_base_url()
            .parse()
            .expect("TEST_DATABASE_ADMIN_URL must be a valid PostgreSQL URL");
        let db_name = format!("nullcrm_test_{}", Uuid::now_v7().simple());
        let maint = PgPool::connect_with(admin_opts.clone().database("postgres"))
            .await
            .expect("connect to maintenance database");
        sqlx::query(&format!("CREATE DATABASE \"{db_name}\""))
            .execute(&maint)
            .await
            .expect("create test database");
        maint.close().await;

        let admin_url = build_db_url(&admin_base_url(), &db_name, None);
        let app_url = build_db_url(&admin_base_url(), &db_name, Some("null_crm_app"));

        let mut cfg = Config {
            database_url: app_url,
            database_admin_url: admin_url,
            jwt_secret: "test-jwt-secret-0123456789abcdef-0123456789".to_string(),
            field_key: [42u8; 32],
            bind_addr: "127.0.0.1:0".to_string(),
            public_base_url: "http://localhost:5173".to_string(),
            app_env: "development".to_string(),
            cors_origins: vec!["http://localhost:5173".to_string()],
            access_ttl_secs: 900,
            refresh_ttl_days: 30,
            rate_limit_login_per_min: 10_000,
            rate_limit_public_per_min: 10_000,
            job_poll_ms: 50,
            webhook_backoff_secs: vec![1, 1, 1, 1, 1],
            cookie_secure: false,
            jobs_enabled: false,
            ui_dist_dir: None,
        };
        mutate(&mut cfg);
        let state = AppState::connect(cfg)
            .await
            .expect("connect AppState and run migrations");
        drop(_guard);
        let router = build_router(state.clone());
        let db = state.admin_pool.clone();
        Self {
            state,
            router,
            db,
            db_name,
            admin_opts,
        }
    }

    /// Access to the admin connection options of the maintenance DB (for raw DB checks).
    pub fn admin_maintenance_opts(&self) -> PgConnectOptions {
        self.admin_opts.clone().database("postgres")
    }

    pub async fn create_tenant(&self, name: &str, slug: &str, vertical: &str) -> Uuid {
        create_tenant(&self.db, name, slug, vertical, &TenantSettings::default())
            .await
            .expect("create tenant")
            .id
    }

    pub async fn create_user(
        &self,
        tenant_id: Uuid,
        full_name: &str,
        phone: &str,
        role: Role,
    ) -> Uuid {
        create_user_with_password(&self.db, tenant_id, full_name, phone, TEST_PASSWORD, role)
            .await
            .expect("create user")
    }

    pub async fn issue_key(&self, tenant_id: Uuid) -> String {
        let cipher = FieldCipher::new(self.state.cfg.field_key);
        let (_, _, raw) = issue_api_key(&self.db, &cipher, tenant_id, "voice_agent")
            .await
            .expect("issue api key");
        raw
    }

    /// Create a tenant with an owner, an API key, and a logged-in owner client.
    pub async fn setup_tenant(&self, slug: &str, phone: &str) -> TenantFixture {
        let tenant_id = self
            .create_tenant(&format!("کسب‌وکار {slug}"), slug, "clinic")
            .await;
        let owner_id = self
            .create_user(tenant_id, "مالک آزمایشی", phone, Role::Owner)
            .await;
        let api_key = self.issue_key(tenant_id).await;
        let mut owner = self.client();
        let resp = owner.login(phone, TEST_PASSWORD).await;
        assert_eq!(resp.status, 200, "owner login failed: {:?}", resp.body);
        TenantFixture {
            tenant_id,
            owner_id,
            owner_phone: phone.to_string(),
            api_key,
            owner,
        }
    }

    pub fn client(&self) -> Client {
        Client {
            router: self.router.clone(),
            token: None,
            refresh_cookie: None,
        }
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        // Best-effort cleanup: drop the throwaway database on a background thread so it does
        // not depend on the test runtime still being alive.
        let opts = self.admin_opts.clone().database("postgres");
        let db_name = self.db_name.clone();
        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                rt.block_on(async move {
                    if let Ok(pool) = PgPool::connect_with(opts).await {
                        let _ = sqlx::query(&format!(
                            "DROP DATABASE IF EXISTS \"{db_name}\" WITH (FORCE)"
                        ))
                        .execute(&pool)
                        .await;
                        pool.close().await;
                    }
                });
            }
        });
    }
}

pub struct TenantFixture {
    pub tenant_id: Uuid,
    pub owner_id: Uuid,
    pub owner_phone: String,
    pub api_key: String,
    pub owner: Client,
}

#[derive(Debug, Clone)]
pub struct TestResponse {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Value,
    pub raw: Vec<u8>,
}

impl TestResponse {
    pub fn code(&self) -> Option<&str> {
        self.body.get("code").and_then(|v| v.as_str())
    }
    pub fn json(&self) -> &Value {
        &self.body
    }
}

#[derive(Clone)]
pub struct Client {
    pub router: Router,
    pub token: Option<String>,
    pub refresh_cookie: Option<String>,
}

impl Client {
    pub fn with_token(router: Router, token: &str) -> Self {
        Self {
            router,
            token: Some(token.to_string()),
            refresh_cookie: None,
        }
    }

    pub async fn send(
        &mut self,
        method: Method,
        path: &str,
        body: Option<&[u8]>,
        extra: &[(&str, &str)],
    ) -> TestResponse {
        let mut builder = Request::builder().method(method).uri(path);
        if let Some(t) = &self.token {
            builder = builder.header("authorization", format!("Bearer {t}"));
        }
        if let Some(c) = &self.refresh_cookie {
            builder = builder.header("cookie", format!("null_refresh={c}"));
        }
        for (k, v) in extra {
            builder = builder.header(*k, *v);
        }
        let body = match body {
            Some(bytes) => {
                builder = builder.header("content-type", "application/json");
                Body::from(bytes.to_vec())
            }
            None => Body::empty(),
        };
        let req = builder.body(body).expect("build request");
        let resp = self
            .router
            .clone()
            .oneshot(req)
            .await
            .expect("router response");
        let status = resp.status().as_u16();
        let headers = resp.headers().clone();
        if let Some(sc) = headers.get("set-cookie").and_then(|v| v.to_str().ok()) {
            for part in sc.split(';') {
                let p = part.trim();
                if let Some(v) = p.strip_prefix("null_refresh=") {
                    self.refresh_cookie = if v.is_empty() {
                        None
                    } else {
                        Some(v.to_string())
                    };
                }
            }
        }
        let raw = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("read body")
            .to_vec();
        let body = serde_json::from_slice(&raw).unwrap_or(Value::Null);
        TestResponse {
            status,
            headers,
            body,
            raw,
        }
    }

    pub async fn get(&mut self, path: &str) -> TestResponse {
        self.send(Method::GET, path, None, &[]).await
    }

    pub async fn get_with(&mut self, path: &str, extra: &[(&str, &str)]) -> TestResponse {
        self.send(Method::GET, path, None, extra).await
    }

    pub async fn post(&mut self, path: &str, body: Value) -> TestResponse {
        let raw = serde_json::to_vec(&body).unwrap();
        self.send(Method::POST, path, Some(&raw), &[]).await
    }

    pub async fn post_raw(&mut self, path: &str, raw: &[u8]) -> TestResponse {
        self.send(Method::POST, path, Some(raw), &[]).await
    }

    pub async fn post_with(
        &mut self,
        path: &str,
        body: Value,
        extra: &[(&str, &str)],
    ) -> TestResponse {
        let raw = serde_json::to_vec(&body).unwrap();
        self.send(Method::POST, path, Some(&raw), extra).await
    }

    pub async fn patch(&mut self, path: &str, body: Value) -> TestResponse {
        let raw = serde_json::to_vec(&body).unwrap();
        self.send(Method::PATCH, path, Some(&raw), &[]).await
    }

    pub async fn put(&mut self, path: &str, body: Value) -> TestResponse {
        let raw = serde_json::to_vec(&body).unwrap();
        self.send(Method::PUT, path, Some(&raw), &[]).await
    }

    pub async fn delete(&mut self, path: &str) -> TestResponse {
        self.send(Method::DELETE, path, None, &[]).await
    }

    pub async fn login(&mut self, phone: &str, password: &str) -> TestResponse {
        let resp = self
            .post(
                "/api/v1/auth/login",
                json!({ "phone": phone, "password": password }),
            )
            .await;
        if let Some(t) = resp.body.get("access_token").and_then(|v| v.as_str()) {
            self.token = Some(t.to_string());
        }
        resp
    }

    /// Sign and send a POST request as the voice agent (API key + HMAC).
    pub async fn signed_post(
        &mut self,
        api_key: &str,
        path: &str,
        body: &[u8],
        extra: &[(&str, &str)],
    ) -> TestResponse {
        let ts = Utc::now().timestamp();
        let headers = signed_headers(api_key, path, body, ts);
        let mut all: Vec<(&str, &str)> = headers
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        all.extend_from_slice(extra);
        // Service auth must not carry a staff bearer token.
        let saved = self.token.take();
        let resp = self.send(Method::POST, path, Some(body), &all).await;
        self.token = saved;
        resp
    }

    /// Send a signed POST with custom timestamp / signature overrides (for negative tests).
    pub async fn signed_post_custom(
        &mut self,
        api_key: &str,
        path: &str,
        body: &[u8],
        ts: i64,
        signature: Option<&str>,
    ) -> TestResponse {
        let headers = signed_headers(api_key, path, body, ts);
        let sig = signature
            .map(str::to_string)
            .unwrap_or_else(|| headers[2].1.clone());
        let all: Vec<(&str, &str)> = vec![
            ("x-api-key", api_key),
            ("x-null-timestamp", &headers[1].1),
            ("x-null-signature", &sig),
        ];
        let saved = self.token.take();
        let resp = self.send(Method::POST, path, Some(body), &all).await;
        self.token = saved;
        resp
    }
}

/// Returns [("x-api-key", key), ("x-null-timestamp", ts), ("x-null-signature", sig)].
pub fn signed_headers(api_key: &str, path: &str, body: &[u8], ts: i64) -> Vec<(String, String)> {
    let ts_str = ts.to_string();
    let canonical = null_crm_server::auth::canonical_signature("POST", path, &ts_str, body);
    let sig = hmac_sha256_hex(api_key.as_bytes(), canonical.as_bytes());
    vec![
        ("x-api-key".to_string(), api_key.to_string()),
        ("x-null-timestamp".to_string(), ts_str),
        ("x-null-signature".to_string(), sig),
    ]
}

/// Catalog fixture created through the API (services + resources + hours).
pub struct Catalog {
    pub checkup: Uuid,
    pub cleaning: Uuid,
    pub dr: Uuid,
    pub room: Uuid,
}

/// Create two services and two resources (with business hours: Sat-Wed 09:00-13:00 & 15:00-19:00,
/// Thu 09:00-13:00, Fri closed). Uses the owner client (must be owner/manager).
pub async fn seed_catalog(client: &mut Client) -> Catalog {
    let resp = client
        .post(
            "/api/v1/services",
            json!({ "name": "معاینه عمومی", "duration_min": 20, "buffer_min": 0 }),
        )
        .await;
    assert_eq!(resp.status, 201, "create service failed: {:?}", resp.body);
    let checkup = Uuid::parse_str(resp.body["id"].as_str().unwrap()).unwrap();

    let resp = client
        .post(
            "/api/v1/services",
            json!({ "name": "جرم‌گیری", "duration_min": 30, "buffer_min": 10 }),
        )
        .await;
    assert_eq!(resp.status, 201, "create service failed: {:?}", resp.body);
    let cleaning = Uuid::parse_str(resp.body["id"].as_str().unwrap()).unwrap();

    let resp = client
        .post(
            "/api/v1/resources",
            json!({ "name": "دکتر رضایی", "kind": "person", "service_ids": [checkup, cleaning] }),
        )
        .await;
    assert_eq!(resp.status, 201, "create resource failed: {:?}", resp.body);
    let dr = Uuid::parse_str(resp.body["id"].as_str().unwrap()).unwrap();

    let resp = client
        .post(
            "/api/v1/resources",
            json!({ "name": "اتاق درمان", "kind": "room", "service_ids": [cleaning] }),
        )
        .await;
    assert_eq!(resp.status, 201, "create resource failed: {:?}", resp.body);
    let room = Uuid::parse_str(resp.body["id"].as_str().unwrap()).unwrap();

    let hours = json!([
        { "weekday": 0, "start_local": "09:00", "end_local": "13:00", "is_closed": false },
        { "weekday": 0, "start_local": "15:00", "end_local": "19:00", "is_closed": false },
        { "weekday": 1, "start_local": "09:00", "end_local": "13:00", "is_closed": false },
        { "weekday": 2, "start_local": "09:00", "end_local": "13:00", "is_closed": false },
        { "weekday": 3, "start_local": "09:00", "end_local": "13:00", "is_closed": false },
        { "weekday": 4, "start_local": "09:00", "end_local": "13:00", "is_closed": false },
        { "weekday": 5, "start_local": "09:00", "end_local": "13:00", "is_closed": false },
        { "weekday": 6, "start_local": "09:00", "end_local": "13:00", "is_closed": true }
    ]);
    for rid in [dr, room] {
        let resp = client
            .put(&format!("/api/v1/resources/{rid}/hours"), hours.clone())
            .await;
        assert_eq!(resp.status, 200, "set hours failed: {:?}", resp.body);
    }

    Catalog {
        checkup,
        cleaning,
        dr,
        room,
    }
}

//! Null CRM API server library.
//!
//! `result_large_err` is allowed because `ApiError` carries the structured
//! problem details (title/detail/extra fields) used by every handler, and
//! `type_complexity` is allowed for the SQLx row tuples.
#![allow(clippy::result_large_err, clippy::type_complexity)]

pub mod audit;
pub mod auth;
pub mod availability;
pub mod bootstrap;
pub mod config;
pub mod crypto;
pub mod db;
pub mod error;
pub mod events;
pub mod idempotency;
pub mod jobs;
pub mod jwt;
pub mod password;
pub mod rate_limit;
pub mod routes;
pub mod sms;
pub mod state;
pub mod trace;

use axum::extract::{Request, State};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::config::Config;
use crate::state::AppState;

/// Build a CORS layer from the configured UI origins (credentials enabled for refresh cookie).
pub fn build_cors(cfg: &Config) -> CorsLayer {
    let origins: Vec<HeaderValue> = cfg
        .cors_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    CorsLayer::new()
        .allow_origin(origins)
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::ACCEPT,
            HeaderName::from_static("idempotency-key"),
            HeaderName::from_static("x-api-key"),
            HeaderName::from_static("x-null-timestamp"),
            HeaderName::from_static("x-null-signature"),
        ])
        .expose_headers([
            header::RETRY_AFTER,
            header::SET_COOKIE,
            HeaderName::from_static("x-trace-id"),
        ])
}

async fn trace_middleware(req: Request, next: Next) -> Response {
    let trace_id = req
        .headers()
        .get("x-trace-id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let started = std::time::Instant::now();
    let mut response = trace::scope(trace_id.clone(), next.run(req)).await;
    if let Ok(v) = HeaderValue::from_str(&trace_id) {
        response.headers_mut().insert("x-trace-id", v);
    }
    tracing::info!(
        trace_id = %trace_id,
        method = %method,
        path = %path,
        status = response.status().as_u16(),
        duration_ms = started.elapsed().as_millis() as u64,
        "http request"
    );
    response
}

async fn healthz() -> impl IntoResponse {
    (StatusCode::OK, "ok")
}

async fn readyz(State(state): State<AppState>) -> Response {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
    {
        Ok(_) => (StatusCode::OK, "ready").into_response(),
        Err(e) => {
            tracing::error!(error = %e, "readiness check failed");
            (StatusCode::SERVICE_UNAVAILABLE, "not ready").into_response()
        }
    }
}

/// Build the full HTTP application (health endpoints + `/api/v1`, plus optional built UI).
pub fn build_router(state: AppState) -> Router {
    let cors = build_cors(&state.cfg);
    let api = routes::api_router();
    let mut router = Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/v1/healthz", get(healthz))
        .route("/api/v1/readyz", get(readyz))
        .nest("/api/v1", api)
        .layer(middleware::from_fn(trace_middleware))
        .layer(cors);

    // Optional: serve the built Dioxus web UI from the same origin (SPA fallback to index.html).
    if let Some(dir) = state.cfg.ui_dist_dir.clone() {
        let index = std::path::Path::new(&dir).join("index.html");
        if index.is_file() {
            // `.fallback` (not `.not_found_service`) keeps index.html at 200 for SPA routes.
            router = router.fallback_service(ServeDir::new(&dir).fallback(ServeFile::new(index)));
        } else {
            tracing::warn!(dir = %dir, "UI_DIST_DIR is set but index.html was not found; UI not served");
        }
    }

    router.with_state(state)
}

//! HTTP routing and handler helpers.

pub mod appointments;
pub mod audit;
pub mod auth;
pub mod calls;
pub mod catalog;
pub mod events;
pub mod insights;
pub mod leads;
pub mod public;
pub mod tenant;
pub mod users;
pub mod webhooks;

use axum::body::Bytes;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::de::DeserializeOwned;
use serde::Serialize;
use uuid::Uuid;

use crate::error::ApiError;
use crate::state::AppState;

/// Build the JSON API router mounted under `/api/v1`.
pub fn api_router() -> axum::Router<AppState> {
    use axum::routing::{delete, get, patch, post, put};
    use axum::Router;

    Router::new()
        // Auth
        .route("/auth/login", post(auth::login))
        .route("/auth/refresh", post(auth::refresh))
        .route("/auth/logout", post(auth::logout))
        .route("/me", get(auth::me))
        // Tenant
        .route("/tenant", get(tenant::get_tenant))
        .route("/tenant", patch(tenant::update_tenant))
        // Users
        .route("/users", get(users::list_users))
        .route("/users", post(users::create_user))
        .route("/users/{id}/role", patch(users::update_role))
        // Leads
        .route("/leads", get(leads::list_leads))
        .route("/leads", post(leads::create_lead))
        .route("/leads/{id}", get(leads::get_lead))
        .route("/leads/{id}", patch(leads::update_lead))
        .route("/leads/{id}/stage", post(leads::move_lead_stage))
        .route("/leads/{id}/notes", post(leads::add_lead_note))
        .route("/leads/{id}/timeline", get(leads::lead_timeline))
        // Catalog
        .route("/services", get(catalog::list_services))
        .route("/services", post(catalog::create_service))
        .route("/services/{id}", patch(catalog::update_service))
        .route("/services/{id}", delete(catalog::deactivate_service))
        .route("/resources", get(catalog::list_resources))
        .route("/resources", post(catalog::create_resource))
        .route("/resources/{id}", patch(catalog::update_resource))
        .route("/resources/{id}/hours", get(catalog::get_business_hours))
        .route("/resources/{id}/hours", put(catalog::set_business_hours))
        // Availability + appointments
        .route("/availability", get(appointments::get_availability))
        .route("/appointments", get(appointments::list_appointments))
        .route("/appointments", post(appointments::create_appointment))
        .route("/appointments/{id}", get(appointments::get_appointment))
        .route(
            "/appointments/{id}",
            patch(appointments::reschedule_appointment),
        )
        .route(
            "/appointments/{id}/cancel",
            post(appointments::cancel_appointment),
        )
        .route(
            "/appointments/{id}/status",
            post(appointments::set_appointment_status),
        )
        .route(
            "/appointments/{id}/identity-link",
            post(appointments::resend_identity_link),
        )
        // Public identity form
        .route(
            "/public/identity/{token}",
            get(public::get_identity).post(public::submit_identity),
        )
        // Calls (voice agent ingest + staff listing)
        .route("/calls", post(calls::ingest_call))
        .route("/calls", get(calls::list_calls))
        .route("/calls/{id}", get(calls::get_call))
        // Events
        .route("/events", get(events::sse_events))
        // Insights
        .route("/stats/overview", get(insights::stats_overview))
        .route("/audit", get(audit::list_audit))
        // Webhooks
        .route("/webhooks", get(webhooks::list_webhooks))
        .route("/webhooks", post(webhooks::create_webhook))
        .route("/webhooks/{id}", delete(webhooks::delete_webhook))
        // Dev-only helpers (return 404 unless APP_ENV=development)
        .route("/dev/sms-outbox", get(public::dev_sms_outbox))
}

/// Serialize a `serde_json::Value` with a status code.
pub fn json_response(status: StatusCode, body: &serde_json::Value) -> Response {
    (status, Json(body.clone())).into_response()
}

/// 200 with any serializable payload.
pub fn ok<T: Serialize>(value: T) -> Result<Response, ApiError> {
    Ok((StatusCode::OK, Json(value)).into_response())
}

/// 201 with any serializable payload.
pub fn created<T: Serialize>(value: T) -> Result<Response, ApiError> {
    Ok((StatusCode::CREATED, Json(value)).into_response())
}

/// Parse a request body as JSON, mapping errors to problem+json validation errors.
pub fn parse_json<T: DeserializeOwned>(body: &Bytes) -> Result<T, ApiError> {
    serde_json::from_slice::<T>(body)
        .map_err(|_| ApiError::validation("ساختار JSON درخواست نامعتبر است"))
}

/// Parse a UUID path/query parameter.
pub fn parse_uuid(raw: &str, field: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw.trim())
        .map_err(|_| ApiError::validation(format!("شناسه {field} باید UUID معتبر باشد")))
}

/// Parse an optional UUID query parameter.
pub fn parse_opt_uuid(raw: Option<&String>, field: &str) -> Result<Option<Uuid>, ApiError> {
    match raw.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => Ok(Some(parse_uuid(s, field)?)),
    }
}

/// Parse `limit` query parameter (1..=100, default 25).
pub fn parse_limit(raw: Option<&String>) -> Result<i64, ApiError> {
    match raw.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        None => Ok(25),
        Some(s) => {
            let v: i64 = s
                .parse()
                .map_err(|_| ApiError::validation("مقدار limit باید عدد صحیح باشد"))?;
            if !(1..=100).contains(&v) {
                return Err(ApiError::validation("مقدار limit باید بین ۱ و ۱۰۰ باشد"));
            }
            Ok(v)
        }
    }
}

/// Parse an optional `NaiveDate` (`YYYY-MM-DD`).
pub fn parse_opt_date(
    raw: Option<&String>,
    field: &str,
) -> Result<Option<chrono::NaiveDate>, ApiError> {
    match raw.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| ApiError::validation(format!("قالب {field} باید YYYY-MM-DD باشد"))),
    }
}

//! Idempotency-Key support for POST /appointments, /leads, /calls.
//!
//! The first successful response is cached for 24h. Replaying the same key with the
//! same body returns the cached response; a different body yields 422 validation_error.

use axum::http::StatusCode;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::crypto::sha256_bytes;
use crate::error::ApiError;

pub const IDEMPOTENCY_TTL_HOURS: i64 = 24;

/// Validate an optional Idempotency-Key header value (max 64 chars).
pub fn parse_idempotency_key(value: Option<&str>) -> Result<Option<String>, ApiError> {
    match value {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            if trimmed.chars().count() > 64 {
                return Err(ApiError::validation(
                    "Idempotency-Key حداکثر ۶۴ کاراکتر می‌تواند باشد",
                ));
            }
            Ok(Some(trimmed.to_string()))
        }
    }
}

/// Serialize concurrent requests carrying the same key.
pub async fn lock_key(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: Uuid,
    endpoint: &str,
    key: &str,
) -> Result<(), ApiError> {
    let lock_id = format!("idem:{tenant_id}:{endpoint}:{key}");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(lock_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Look up a cached response. Returns `Some((status, body))` on a replay.
pub async fn lookup(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: Uuid,
    endpoint: &str,
    key: &str,
    body_hash: &[u8],
) -> Result<Option<(StatusCode, Value)>, ApiError> {
    let row: Option<(Vec<u8>, i32, Value)> = sqlx::query_as(
        "SELECT request_hash, response_status, response_body FROM idempotency_keys \
         WHERE tenant_id = $1 AND key = $2 AND endpoint = $3 AND expires_at > now()",
    )
    .bind(tenant_id)
    .bind(key)
    .bind(endpoint)
    .fetch_optional(&mut **tx)
    .await?;

    match row {
        None => Ok(None),
        Some((stored_hash, status, body)) => {
            if stored_hash != body_hash {
                return Err(ApiError::validation(
                    "این Idempotency-Key قبلاً با بدنه متفاوتی استفاده شده است",
                ));
            }
            let status = StatusCode::from_u16(status as u16).unwrap_or(StatusCode::OK);
            Ok(Some((status, body)))
        }
    }
}

/// Store the first response for a key.
#[allow(clippy::too_many_arguments)]
pub async fn store(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: Uuid,
    endpoint: &str,
    key: &str,
    body_hash: &[u8],
    status: StatusCode,
    body: &Value,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO idempotency_keys \
         (id, tenant_id, key, endpoint, request_hash, response_status, response_body, expires_at, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, now() + make_interval(hours => $8), now()) \
         ON CONFLICT (tenant_id, key, endpoint) DO UPDATE \
         SET request_hash = EXCLUDED.request_hash, response_status = EXCLUDED.response_status, \
             response_body = EXCLUDED.response_body, expires_at = EXCLUDED.expires_at, created_at = now()",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(key)
    .bind(endpoint)
    .bind(body_hash)
    .bind(i32::from(status.as_u16()))
    .bind(body)
    .bind(IDEMPOTENCY_TTL_HOURS as i32)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub fn body_hash(body: &[u8]) -> Vec<u8> {
    sha256_bytes(body)
}

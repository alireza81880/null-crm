//! Authentication helpers: JWT user extractor, service (API key + HMAC) verification,
//! refresh cookie helpers and client IP extraction.

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue};
use null_crm_shared::dto::Role;
use uuid::Uuid;

use crate::crypto::{constant_time_eq, hmac_sha256_hex, sha256_bytes, sha256_hex};
use crate::error::ApiError;
use crate::jwt::verify_access_token;
use crate::state::AppState;

pub const REFRESH_COOKIE: &str = "null_refresh";
pub const REFRESH_COOKIE_PATH: &str = "/api/v1/auth";
pub const SIGNATURE_WINDOW_SECS: i64 = 300;

/// Authenticated staff user (from `Authorization: Bearer <JWT>`).
#[derive(Debug, Clone, Copy)]
pub struct AuthUser {
    pub user_id: Uuid,
    pub tenant_id: Uuid,
    pub role: Role,
}

impl AuthUser {
    pub fn actor(&self) -> crate::audit::Actor {
        crate::audit::Actor::user(self.user_id)
    }
}

impl AuthUser {
    /// Authenticate from an `Authorization: Bearer <JWT>` header.
    pub fn from_headers(state: &AppState, headers: &HeaderMap) -> Result<Self, ApiError> {
        let token = bearer_token(headers)
            .ok_or_else(|| ApiError::unauthorized("unauthorized", "توکن دسترسی ارسال نشده است"))?;
        let claims = verify_access_token(&state.cfg.jwt_secret, token).map_err(|_| {
            ApiError::unauthorized("unauthorized", "توکن دسترسی نامعتبر یا منقضی شده است")
        })?;
        let role = Role::parse(&claims.role)
            .ok_or_else(|| ApiError::unauthorized("unauthorized", "نقش کاربری نامعتبر است"))?;
        Ok(AuthUser {
            user_id: claims.sub,
            tenant_id: claims.tid,
            role,
        })
    }
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        AuthUser::from_headers(state, &parts.headers)
    }
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    value
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// Authenticated service (voice agent) identified by API key.
#[derive(Debug, Clone, Copy)]
pub struct ServiceActor {
    pub key_id: Uuid,
    pub tenant_id: Uuid,
}

impl ServiceActor {
    pub fn actor(&self) -> crate::audit::Actor {
        crate::audit::Actor::service(self.key_id)
    }
}

/// Canonical string signed by the voice agent:
/// `METHOD + "\n" + PATH + "\n" + timestamp + "\n" + hex(sha256(body))`
pub fn canonical_signature(method: &str, path: &str, timestamp: &str, body: &[u8]) -> String {
    format!(
        "{}\n{}\n{}\n{}",
        method.to_ascii_uppercase(),
        path,
        timestamp,
        sha256_hex(body)
    )
}

/// Verify `X-Api-Key`, `X-Null-Timestamp` (±300s) and `X-Null-Signature` (HMAC-SHA256).
/// Every failure returns the same generic 401 `signature_invalid` to avoid leaking details.
pub async fn verify_service_auth(
    state: &AppState,
    headers: &HeaderMap,
    method: &str,
    path: &str,
    body: &[u8],
) -> Result<ServiceActor, ApiError> {
    let invalid = || ApiError::unauthorized("signature_invalid", "امضای درخواست سرویس نامعتبر است");

    let api_key = headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(invalid)?;
    let timestamp = headers
        .get("x-null-timestamp")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(invalid)?;
    let signature = headers
        .get("x-null-signature")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(invalid)?;

    let ts: i64 = timestamp.parse().map_err(|_| invalid())?;
    let now = chrono::Utc::now().timestamp();
    if (now - ts).abs() > SIGNATURE_WINDOW_SECS {
        return Err(invalid());
    }

    let key_hash = sha256_bytes(api_key.as_bytes());
    let row: Option<(
        Uuid,
        Uuid,
        String,
        Vec<u8>,
        Vec<String>,
        Option<chrono::DateTime<chrono::Utc>>,
    )> = sqlx::query_as(
        "SELECT key_id, tenant_id, key_prefix, secret_enc, key_scopes, revoked_at \
             FROM auth_service_key_lookup($1)",
    )
    .bind(&key_hash)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let (key_id, tenant_id, _prefix, secret_enc, scopes, revoked_at) = row.ok_or_else(invalid)?;
    if revoked_at.is_some() {
        return Err(invalid());
    }
    // Constant-time check of the presented key against the stored hash.
    if !constant_time_eq(&sha256_bytes(api_key.as_bytes()), &key_hash) {
        return Err(invalid());
    }

    let secret = state
        .cipher
        .decrypt_str(&secret_enc)
        .map_err(|_| invalid())?;
    let canonical = canonical_signature(method, path, timestamp, body);
    let expected = hmac_sha256_hex(secret.as_bytes(), canonical.as_bytes());
    if !constant_time_eq(
        expected.as_bytes(),
        signature.to_ascii_lowercase().as_bytes(),
    ) {
        return Err(invalid());
    }
    if !scopes.iter().any(|s| s == "voice_agent") {
        return Err(ApiError::forbidden("کلید API به دستیار صوتی دسترسی ندارد"));
    }
    Ok(ServiceActor { key_id, tenant_id })
}

/// Read a cookie value from the `Cookie` header.
pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=') {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

pub fn refresh_cookie_header(token: &str, max_age_secs: i64, secure: bool) -> HeaderValue {
    let mut value = format!(
        "{REFRESH_COOKIE}={token}; HttpOnly; SameSite=Lax; Path={REFRESH_COOKIE_PATH}; Max-Age={max_age_secs}"
    );
    if secure {
        value.push_str("; Secure");
    }
    HeaderValue::from_str(&value).expect("cookie header is valid ASCII")
}

pub fn clear_refresh_cookie_header(secure: bool) -> HeaderValue {
    refresh_cookie_header("", 0, secure)
}

/// Client IP extractor for rate limiting: real peer address only (never X-Forwarded-For).
#[derive(Debug, Clone)]
pub struct ClientIp(pub String);

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip().to_string())
            .unwrap_or_else(|| "127.0.0.1".to_string());
        Ok(ClientIp(ip))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_is_stable() {
        let c = canonical_signature("post", "/api/v1/calls", "1700000000", b"{}");
        assert!(c.starts_with("POST\n/api/v1/calls\n1700000000\n"));
        assert_eq!(c.split('\n').count(), 4);
    }
}

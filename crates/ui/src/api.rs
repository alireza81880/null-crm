//! API client (fetch via gloo-net) with automatic refresh-cookie rehydration.

use std::cell::RefCell;

use dioxus::prelude::WritableExt;
use futures_util::future::{LocalBoxFuture, Shared};
use futures_util::FutureExt;
use gloo_net::http::Request;
use null_crm_shared::dto::{Slot, Tenant, TokenPair, User};
use serde_json::Value;
use web_sys::RequestCredentials;

use crate::state::AppCtx;

type RefreshFuture = Shared<LocalBoxFuture<'static, Result<Tenant, ApiError>>>;

thread_local! {
    /// The single in-flight refresh shared by every concurrent caller in this tab.
    static REFRESH_IN_FLIGHT: RefCell<Option<RefreshFuture>> = const { RefCell::new(None) };
}

pub const API_BASE: &str = match option_env!("NULL_CRM_API_BASE") {
    Some(v) => v,
    None => "http://localhost:8080/api/v1",
};

#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub existing_lead_id: Option<String>,
    pub alternatives: Vec<Slot>,
}

impl ApiError {
    pub fn network() -> Self {
        Self {
            status: 0,
            code: "network_error".to_string(),
            message: "ارتباط با سرور برقرار نشد. اتصال شبکه را بررسی کنید و دوباره تلاش کنید."
                .to_string(),
            existing_lead_id: None,
            alternatives: vec![],
        }
    }

    pub fn from_response(status: u16, body: &Value) -> Self {
        let code = body
            .get("code")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let detail = body
            .get("detail")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .filter(|s| !s.is_empty());
        let title = body
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let message = match (&detail, title.is_empty()) {
            (Some(d), _) => d.clone(),
            (None, false) => title,
            (None, true) => format!("خطای سرور ({status})"),
        };
        let alternatives: Vec<Slot> = body
            .get("alternatives")
            .and_then(|v| serde_json::from_value::<Vec<Slot>>(v.clone()).ok())
            .unwrap_or_default();
        Self {
            status,
            code,
            message,
            existing_lead_id: body
                .get("existing_lead_id")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            alternatives,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ApiResponse {
    pub status: u16,
    pub body: Value,
}

async fn raw_call(
    method: &str,
    path: &str,
    body: Option<&Value>,
    token: Option<&str>,
) -> Result<ApiResponse, ApiError> {
    let url = format!("{API_BASE}{path}");
    let builder = match method {
        "GET" => Request::get(&url),
        "POST" => Request::post(&url),
        "PATCH" => Request::patch(&url),
        "PUT" => Request::put(&url),
        "DELETE" => Request::delete(&url),
        _ => Request::get(&url),
    };
    let mut builder = builder
        .credentials(RequestCredentials::Include)
        .header("Accept", "application/json");
    if let Some(t) = token {
        builder = builder.header("Authorization", &format!("Bearer {t}"));
    }
    let resp = match body {
        Some(b) => {
            let request = builder
                .header("Content-Type", "application/json")
                .body(b.to_string())
                .map_err(|_| ApiError::network())?;
            request.send().await.map_err(|_| ApiError::network())?
        }
        None => builder.send().await.map_err(|_| ApiError::network())?,
    };
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    Ok(ApiResponse { status, body })
}

fn apply_token_pair(mut ctx: AppCtx, pair: &TokenPair) {
    let mut session = ctx.session.write();
    session.token = Some(pair.access_token.clone());
    session.user = Some(pair.user.clone());
}

async fn do_refresh(mut ctx: AppCtx) -> Result<Tenant, ApiError> {
    let resp = raw_call("POST", "/auth/refresh", Some(&serde_json::json!({})), None).await?;
    if resp.status != 200 {
        return Err(ApiError::from_response(resp.status, &resp.body));
    }
    let pair: TokenPair =
        serde_json::from_value(resp.body.clone()).map_err(|_| ApiError::network())?;
    apply_token_pair(ctx, &pair);
    // Fetch the tenant directly with raw_call to avoid a recursive async cycle
    // (api() -> try_refresh() -> fetch_tenant() -> api()).
    let token = pair.access_token.clone();
    let tenant_resp = raw_call("GET", "/tenant", None, Some(&token)).await?;
    if tenant_resp.status >= 400 {
        return Err(ApiError::from_response(
            tenant_resp.status,
            &tenant_resp.body,
        ));
    }
    let tenant: Tenant =
        serde_json::from_value(tenant_resp.body).map_err(|_| ApiError::network())?;
    {
        let mut session = ctx.session.write();
        session.tenant = Some(tenant.clone());
        session.initialized = true;
    }
    Ok(tenant)
}

/// Refresh the access token using the httpOnly refresh cookie. Updates the session on success.
///
/// Single-flight: every concurrent caller in the tab awaits the same HTTP request. Without
/// this, parallel 401s would present the same rotating refresh token more than once and the
/// server would (correctly) revoke the whole token family as a reuse attack.
pub async fn try_refresh(ctx: AppCtx) -> Result<Tenant, ApiError> {
    if let Some(in_flight) = REFRESH_IN_FLIGHT.with(|cell| cell.borrow().clone()) {
        return in_flight.await;
    }
    let shared = do_refresh(ctx).boxed_local().shared();
    REFRESH_IN_FLIGHT.with(|cell| *cell.borrow_mut() = Some(shared.clone()));
    let result = shared.await;
    REFRESH_IN_FLIGHT.with(|cell| *cell.borrow_mut() = None);
    result
}

/// Called once at startup: tries to restore the session from the refresh cookie.
pub async fn initialize_session(mut ctx: AppCtx) {
    let result = try_refresh(ctx).await;
    if result.is_err() {
        let mut session = ctx.session.write();
        session.token = None;
        session.user = None;
        session.tenant = None;
        session.initialized = true;
    }
}

pub async fn logout(mut ctx: AppCtx) {
    let _ = api(ctx, "POST", "/auth/logout", Some(serde_json::json!({}))).await;
    let mut session = ctx.session.write();
    session.token = None;
    session.user = None;
    session.tenant = None;
}

/// Authenticated API call with one automatic refresh-and-retry on 401.
pub async fn api(
    ctx: AppCtx,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Result<ApiResponse, ApiError> {
    let token = ctx.token();
    let resp = raw_call(method, path, body.as_ref(), token.as_deref()).await?;
    if resp.status == 401
        && !path.starts_with("/auth/")
        && token.is_some()
        && try_refresh(ctx).await.is_ok()
    {
        let new_token = ctx.token();
        let retry = raw_call(method, path, body.as_ref(), new_token.as_deref()).await?;
        if retry.status >= 400 {
            return Err(ApiError::from_response(retry.status, &retry.body));
        }
        return Ok(retry);
    }
    if resp.status >= 400 {
        return Err(ApiError::from_response(resp.status, &resp.body));
    }
    Ok(resp)
}

pub async fn get(ctx: AppCtx, path: &str) -> Result<Value, ApiError> {
    Ok(api(ctx, "GET", path, None).await?.body)
}

pub async fn post(ctx: AppCtx, path: &str, body: Value) -> Result<Value, ApiError> {
    Ok(api(ctx, "POST", path, Some(body)).await?.body)
}

pub async fn patch(ctx: AppCtx, path: &str, body: Value) -> Result<Value, ApiError> {
    Ok(api(ctx, "PATCH", path, Some(body)).await?.body)
}

pub async fn put(ctx: AppCtx, path: &str, body: Value) -> Result<Value, ApiError> {
    Ok(api(ctx, "PUT", path, Some(body)).await?.body)
}

pub async fn delete(ctx: AppCtx, path: &str) -> Result<Value, ApiError> {
    Ok(api(ctx, "DELETE", path, None).await?.body)
}

/// Unauthenticated GET (public identity form, no bearer token, no refresh).
pub async fn public_get(path: &str) -> Result<ApiResponse, ApiError> {
    raw_call("GET", path, None, None).await
}

/// Unauthenticated POST (public identity form, no bearer token, no refresh).
pub async fn public_post(path: &str, body: Value) -> Result<ApiResponse, ApiError> {
    raw_call("POST", path, Some(&body), None).await
}

/// Unauthenticated login. On success sets the session token/user.
pub async fn login(mut ctx: AppCtx, phone: &str, password: &str) -> Result<User, ApiError> {
    let resp = raw_call(
        "POST",
        "/auth/login",
        Some(&serde_json::json!({ "phone": phone, "password": password })),
        None,
    )
    .await?;
    if resp.status >= 400 {
        return Err(ApiError::from_response(resp.status, &resp.body));
    }
    let pair: TokenPair =
        serde_json::from_value(resp.body.clone()).map_err(|_| ApiError::network())?;
    // Fetch the tenant with the fresh token before exposing the session, so a route change
    // triggered by `user` can never cancel the request half-way and leave `tenant` empty.
    let tenant_resp = raw_call("GET", "/tenant", None, Some(&pair.access_token)).await?;
    if tenant_resp.status >= 400 {
        return Err(ApiError::from_response(
            tenant_resp.status,
            &tenant_resp.body,
        ));
    }
    let tenant: Tenant =
        serde_json::from_value(tenant_resp.body).map_err(|_| ApiError::network())?;
    {
        let mut session = ctx.session.write();
        session.token = Some(pair.access_token.clone());
        session.user = Some(pair.user.clone());
        session.tenant = Some(tenant);
        session.initialized = true;
    }
    Ok(pair.user)
}

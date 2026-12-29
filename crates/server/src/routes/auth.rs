//! Auth routes: login (5 failures -> 15 min lock), refresh rotation with reuse detection,
//! logout, and current user.

use std::sync::OnceLock;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use null_crm_shared::dto::{LoginRequest, Role, TokenPair, User};
use null_crm_shared::is_valid_phone;
use uuid::Uuid;

use crate::auth::{
    clear_refresh_cookie_header, cookie_value, refresh_cookie_header, AuthUser, ClientIp,
    REFRESH_COOKIE,
};
use crate::crypto::{random_b64, sha256_bytes};
use crate::db;
use crate::error::ApiError;
use crate::jwt::issue_access_token;
use crate::password::verify_password;
use crate::state::AppState;

pub const MAX_FAILED_LOGINS: i32 = 5;
pub const LOCK_MINUTES: i32 = 15;

fn dummy_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| {
        crate::password::hash_password("timing-equalization-only").expect("argon2 hash")
    })
}

fn invalid_credentials() -> ApiError {
    ApiError::unauthorized("unauthorized", "شماره موبایل یا رمز عبور نادرست است")
}

type CandidateRow = (
    Uuid,
    Uuid,
    String,
    String,
    bool,
    String,
    Option<DateTime<Utc>>,
    i32,
);

pub async fn login(
    State(state): State<AppState>,
    ci: ClientIp,
    body: Bytes,
) -> Result<Response, ApiError> {
    let input: LoginRequest = crate::routes::parse_json(&body)?;
    if !is_valid_phone(&input.phone)
        || input.password.chars().count() < 8
        || input.password.chars().count() > 128
    {
        return Err(ApiError::validation(
            "شماره موبایل باید با ۰۹ شروع شود و رمز عبور حداقل ۸ کاراکتر باشد",
        ));
    }

    let ip = ci.0;
    if let Err(retry) = state.rate_limiter.check(
        &format!("login:{ip}"),
        state.cfg.rate_limit_login_per_min,
        Duration::from_secs(60),
    ) {
        return Err(ApiError::too_many(
            retry,
            "تعداد تلاش‌های ورود بیش از حد مجاز است؛ کمی بعد دوباره تلاش کنید",
        ));
    }

    let candidates: Vec<CandidateRow> = sqlx::query_as(
        "SELECT user_id, tenant_id, full_name, user_role, user_active, password_hash, \
                locked_until, failed_login_count \
         FROM auth_find_users($1)",
    )
    .bind(&input.phone)
    .fetch_all(&state.pool)
    .await?;

    if candidates.is_empty() {
        // Equalize timing with a real Argon2 verification.
        let _ = verify_password(dummy_hash(), &input.password);
        return Err(invalid_credentials());
    }

    let now = Utc::now();
    let mut locked_until: Option<DateTime<Utc>> = None;
    let mut matched: Option<(Uuid, Uuid, String, Role)> = None;
    let mut inactive_match = false;

    for (user_id, tenant_id, full_name, role, active, hash, locked, _failed) in &candidates {
        if let Some(lu) = locked {
            if *lu > now {
                locked_until = Some(*lu);
                continue;
            }
        }
        if verify_password(hash, &input.password) {
            if *active {
                let parsed = Role::parse(role).ok_or_else(|| {
                    ApiError::unauthorized("unauthorized", "نقش کاربری نامعتبر است")
                })?;
                matched = Some((*user_id, *tenant_id, full_name.clone(), parsed));
            } else {
                inactive_match = true;
            }
            break;
        }
    }

    if matched.is_none() {
        if inactive_match {
            return Err(ApiError::unauthorized(
                "unauthorized",
                "حساب کاربری غیرفعال است",
            ));
        }
        if let Some(lu) = locked_until {
            let retry = (lu - now).num_seconds().max(1) as u64;
            return Err(ApiError::too_many(
                retry,
                "به دلیل تلاش‌های ناموفق، ورود موقتاً قفل شده است",
            ));
        }
        // Record a failed attempt for every candidate account with this phone.
        for (user_id, tenant_id, _, _, _, _, _, _) in &candidates {
            let mut tx = db::begin_tenant(&state.pool, *tenant_id).await?;
            sqlx::query(
                "UPDATE users SET \
                    failed_login_count = failed_login_count + 1, \
                    locked_until = CASE WHEN failed_login_count + 1 >= $2 \
                        THEN now() + make_interval(mins => $3) ELSE locked_until END \
                 WHERE id = $1",
            )
            .bind(user_id)
            .bind(MAX_FAILED_LOGINS)
            .bind(LOCK_MINUTES)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
        }
        return Err(invalid_credentials());
    }

    let (user_id, tenant_id, full_name, role) = matched.expect("checked above");
    let raw_refresh = random_b64(48);
    let refresh_hash = sha256_bytes(raw_refresh.as_bytes());

    let mut tx = db::begin_tenant(&state.pool, tenant_id).await?;
    sqlx::query(
        "UPDATE users SET failed_login_count = 0, locked_until = NULL, last_login_at = now() WHERE id = $1",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO refresh_tokens \
            (id, tenant_id, user_id, family_id, token_hash, expires_at, created_at) \
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(days => $6), now())",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(user_id)
    .bind(Uuid::now_v7())
    .bind(&refresh_hash)
    .bind(state.cfg.refresh_ttl_days as i32)
    .execute(&mut *tx)
    .await?;
    let created_at: DateTime<Utc> =
        sqlx::query_scalar("SELECT created_at FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;

    let (access_token, expires_in) = issue_access_token(
        &state.cfg.jwt_secret,
        user_id,
        tenant_id,
        role,
        state.cfg.access_ttl_secs,
    )
    .map_err(ApiError::internal)?;

    let user = User {
        id: user_id,
        tenant_id,
        full_name,
        phone: input.phone,
        role,
        active: true,
        created_at,
    };
    let pair = TokenPair {
        access_token,
        expires_in,
        token_type: "Bearer".to_string(),
        user,
    };
    let cookie = refresh_cookie_header(
        &raw_refresh,
        state.cfg.refresh_ttl_days * 86_400,
        state.cfg.cookie_secure,
    );
    Ok(([(header::SET_COOKIE, cookie)], Json(pair)).into_response())
}

type RefreshRow = (
    Uuid,
    Uuid,
    Uuid,
    Uuid,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
);

pub async fn refresh(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let unauthorized =
        || ApiError::unauthorized("unauthorized", "نشست معتبر نیست؛ دوباره وارد شوید");
    let raw = cookie_value(&headers, REFRESH_COOKIE).ok_or_else(unauthorized)?;
    if raw.is_empty() {
        return Err(unauthorized());
    }
    let hash = sha256_bytes(raw.as_bytes());

    let row: Option<RefreshRow> = sqlx::query_as(
        "SELECT token_id, tenant_id, user_id, family_id, expires_at, used_at, revoked_at \
         FROM auth_refresh_lookup($1)",
    )
    .bind(&hash)
    .fetch_optional(&state.pool)
    .await?;
    let (token_id, tenant_id, user_id, family_id, expires_at, used_at, revoked_at) =
        row.ok_or_else(unauthorized)?;

    if revoked_at.is_some() {
        return Err(unauthorized());
    }
    if used_at.is_some() {
        // Reuse of a rotated token: revoke the whole token family.
        let mut tx = db::begin_tenant(&state.pool, tenant_id).await?;
        sqlx::query(
            "UPDATE refresh_tokens SET revoked_at = now() WHERE family_id = $1 AND revoked_at IS NULL",
        )
        .bind(family_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Err(ApiError::unauthorized(
            "unauthorized",
            "نشست به دلیل استفاده مجدد از توکن باطل شد؛ دوباره وارد شوید",
        ));
    }
    if expires_at <= Utc::now() {
        return Err(unauthorized());
    }

    let mut tx = db::begin_tenant(&state.pool, tenant_id).await?;
    let marked = sqlx::query(
        "UPDATE refresh_tokens SET used_at = now() \
         WHERE id = $1 AND used_at IS NULL AND revoked_at IS NULL",
    )
    .bind(token_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if marked == 0 {
        tx.rollback().await.ok();
        return Err(unauthorized());
    }

    let user_row: Option<(String, String, String, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT full_name, phone, role, active, created_at FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (full_name, phone, role_raw, active, created_at) = user_row.ok_or_else(unauthorized)?;
    if !active {
        tx.rollback().await.ok();
        return Err(unauthorized());
    }
    let role = Role::parse(&role_raw).ok_or_else(unauthorized)?;

    let new_raw = random_b64(48);
    let new_hash = sha256_bytes(new_raw.as_bytes());
    sqlx::query(
        "INSERT INTO refresh_tokens \
            (id, tenant_id, user_id, family_id, token_hash, expires_at, created_at) \
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(days => $6), now())",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(user_id)
    .bind(family_id)
    .bind(&new_hash)
    .bind(state.cfg.refresh_ttl_days as i32)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let (access_token, expires_in) = issue_access_token(
        &state.cfg.jwt_secret,
        user_id,
        tenant_id,
        role,
        state.cfg.access_ttl_secs,
    )
    .map_err(ApiError::internal)?;
    let user = User {
        id: user_id,
        tenant_id,
        full_name,
        phone,
        role,
        active: true,
        created_at,
    };
    let pair = TokenPair {
        access_token,
        expires_in,
        token_type: "Bearer".to_string(),
        user,
    };
    let cookie = refresh_cookie_header(
        &new_raw,
        state.cfg.refresh_ttl_days * 86_400,
        state.cfg.cookie_secure,
    );
    Ok(([(header::SET_COOKIE, cookie)], Json(pair)).into_response())
}

pub async fn logout(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if let Some(raw) = cookie_value(&headers, REFRESH_COOKIE) {
        if !raw.is_empty() {
            let hash = sha256_bytes(raw.as_bytes());
            let row: Option<(
                Uuid,
                Uuid,
                Uuid,
                Uuid,
                DateTime<Utc>,
                Option<DateTime<Utc>>,
                Option<DateTime<Utc>>,
            )> = sqlx::query_as(
                "SELECT token_id, tenant_id, user_id, family_id, expires_at, used_at, revoked_at \
                     FROM auth_refresh_lookup($1)",
            )
            .bind(&hash)
            .fetch_optional(&state.pool)
            .await?;
            if let Some((_, tenant_id, _, family_id, _, _, _)) = row {
                // Only revoke the family when it belongs to the authenticated tenant.
                if tenant_id == user.tenant_id {
                    let mut tx = db::begin_tenant(&state.pool, tenant_id).await?;
                    sqlx::query(
                        "UPDATE refresh_tokens SET revoked_at = now() WHERE family_id = $1 AND revoked_at IS NULL",
                    )
                    .bind(family_id)
                    .execute(&mut *tx)
                    .await?;
                    tx.commit().await?;
                }
            }
        }
    }
    let clear = clear_refresh_cookie_header(state.cfg.cookie_secure);
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, clear)]).into_response())
}

pub async fn me(State(state): State<AppState>, user: AuthUser) -> Result<Response, ApiError> {
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let row: Option<(Uuid, Uuid, String, String, String, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, tenant_id, full_name, phone, role, active, created_at FROM users WHERE id = $1",
    )
    .bind(user.user_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let (id, tenant_id, full_name, phone, role_raw, active, created_at) =
        row.ok_or_else(|| ApiError::not_found("کاربر یافت نشد"))?;
    let role = Role::parse(&role_raw)
        .ok_or_else(|| ApiError::unauthorized("unauthorized", "نقش کاربری نامعتبر است"))?;
    crate::routes::ok(User {
        id,
        tenant_id,
        full_name,
        phone,
        role,
        active,
        created_at,
    })
}

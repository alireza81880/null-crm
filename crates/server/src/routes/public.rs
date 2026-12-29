//! Public identity form (magic link from SMS) + dev SMS outbox.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::Response;
use chrono::{DateTime, Utc};
use null_crm_shared::dto::{AppointmentStatus, IdentitySubmit, PublicIdentityInfo};
use null_crm_shared::jalali::format_jalali_persian;
use null_crm_shared::national_id;
use uuid::Uuid;

use crate::audit::write_actor;
use crate::auth::ClientIp;
use crate::availability::{local_hhmm, utc_to_local};
use crate::crypto::sha256_bytes;
use crate::db;
use crate::error::ApiError;
use crate::events::{emit, event_data};
use crate::state::AppState;

pub const MAX_IDENTITY_ATTEMPTS: i32 = 3;

type PublicTokenRow = (Uuid, Uuid, Uuid, DateTime<Utc>, Option<DateTime<Utc>>, i32);

async fn lookup_token(
    state: &AppState,
    raw_token: &str,
) -> Result<Option<PublicTokenRow>, ApiError> {
    let hash = sha256_bytes(raw_token.as_bytes());
    let row: Option<PublicTokenRow> = sqlx::query_as(
        "SELECT token_id, tenant_id, appointment_id, expires_at, used_at, failed_attempts \
         FROM public_identity_lookup($1)",
    )
    .bind(&hash)
    .fetch_optional(&state.pool)
    .await?;
    Ok(row)
}

pub async fn get_identity(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Response, ApiError> {
    let (_, tenant_id, appointment_id, expires_at, used_at, failed_attempts) =
        lookup_token(&state, &token).await?.ok_or_else(|| {
            ApiError::gone("token_expired", "این لینک معتبر نیست یا منقضی شده است")
        })?;
    if used_at.is_some() {
        return Err(ApiError::gone("token_used", "این لینک قبلاً استفاده شده است"));
    }
    if expires_at <= Utc::now() {
        return Err(ApiError::gone(
            "token_expired",
            "اعتبار این لینک به پایان رسیده است",
        ));
    }
    if failed_attempts >= MAX_IDENTITY_ATTEMPTS {
        return Err(ApiError::gone(
            "token_expired",
            "این لینک به دلیل تلاش‌های ناموفق قفل شده است",
        ));
    }

    let mut tx = db::begin_tenant(&state.pool, tenant_id).await?;
    let business_name: Option<String> =
        sqlx::query_scalar("SELECT name FROM tenants WHERE id = $1")
            .bind(tenant_id)
            .fetch_optional(&mut *tx)
            .await?;
    let appt: Option<(String, DateTime<Utc>, String, Option<String>)> = sqlx::query_as(
        "SELECT s.name, lower(a.slot), a.status, a.customer_first_name \
         FROM appointments a JOIN services s ON s.id = a.service_id WHERE a.id = $1",
    )
    .bind(appointment_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;

    let (service_name, start_at, status_raw, first_name) =
        appt.ok_or_else(|| ApiError::gone("token_expired", "نوبت مرتبط با این لینک یافت نشد"))?;
    if status_raw != "pending_identity" {
        return Err(ApiError::gone("token_used", "این نوبت قبلاً تأیید شده است"));
    }
    let status = AppointmentStatus::parse(&status_raw)
        .ok_or_else(|| ApiError::internal("invalid appointment status"))?;

    crate::routes::ok(PublicIdentityInfo {
        business_name: business_name.unwrap_or_default(),
        service_name,
        jalali_date: format_jalali_persian(utc_to_local(start_at).date_naive()),
        time_local: local_hhmm(start_at),
        first_name,
        status,
    })
}

pub async fn submit_identity(
    State(state): State<AppState>,
    ci: ClientIp,
    Path(token): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let ip = ci.0;
    if let Err(retry) = state.rate_limiter.check(
        &format!("public_identity:{ip}"),
        state.cfg.rate_limit_public_per_min,
        Duration::from_secs(60),
    ) {
        return Err(ApiError::too_many(
            retry,
            "تعداد درخواست‌ها بیش از حد مجاز است؛ کمی بعد دوباره تلاش کنید",
        ));
    }

    let input: IdentitySubmit = crate::routes::parse_json(&body)?;
    let last_name = input.last_name.trim().to_string();
    if !(2..=64).contains(&last_name.chars().count()) {
        return Err(ApiError::validation(
            "نام خانوادگی باید بین ۲ تا ۶۴ کاراکتر باشد",
        ));
    }
    if !input.consent {
        return Err(ApiError::validation(
            "رضایت برای پردازش اطلاعات هویتی الزامی است",
        ));
    }

    let (token_id, tenant_id, appointment_id, expires_at, used_at, failed_attempts) =
        lookup_token(&state, &token).await?.ok_or_else(|| {
            ApiError::gone("token_expired", "این لینک معتبر نیست یا منقضی شده است")
        })?;
    if used_at.is_some() {
        return Err(ApiError::gone("token_used", "این لینک قبلاً استفاده شده است"));
    }
    if expires_at <= Utc::now() {
        return Err(ApiError::gone(
            "token_expired",
            "اعتبار این لینک به پایان رسیده است",
        ));
    }
    if failed_attempts >= MAX_IDENTITY_ATTEMPTS {
        return Err(ApiError::too_many(
            900,
            "این لینک به دلیل تلاش‌های ناموفق قفل شده است",
        ));
    }

    let mut tx = db::begin_tenant(&state.pool, tenant_id).await?;
    // Re-check inside the tenant transaction with a row lock to avoid double submission.
    let locked: Option<(Option<DateTime<Utc>>, DateTime<Utc>, i32)> = sqlx::query_as(
        "SELECT used_at, expires_at, failed_attempts FROM identity_tokens WHERE id = $1 FOR UPDATE",
    )
    .bind(token_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (locked_used, locked_expires, locked_failed) =
        locked.ok_or_else(|| ApiError::gone("token_expired", "این لینک معتبر نیست"))?;
    if locked_used.is_some() {
        return Err(ApiError::gone("token_used", "این لینک قبلاً استفاده شده است"));
    }
    if locked_expires <= Utc::now() {
        return Err(ApiError::gone(
            "token_expired",
            "اعتبار این لینک به پایان رسیده است",
        ));
    }
    if locked_failed >= MAX_IDENTITY_ATTEMPTS {
        return Err(ApiError::too_many(
            900,
            "این لینک به دلیل تلاش‌های ناموفق قفل شده است",
        ));
    }

    if !national_id::is_valid(&input.national_id) {
        sqlx::query(
            "UPDATE identity_tokens SET failed_attempts = failed_attempts + 1 WHERE id = $1",
        )
        .bind(token_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Err(ApiError::unprocessable(
            "invalid_national_id",
            "کد ملی واردشده معتبر نیست",
        ));
    }

    // Confirm the appointment (only while still pending_identity).
    let start_at: Option<DateTime<Utc>> = sqlx::query_scalar(
        "UPDATE appointments SET \
            customer_last_name_enc = $2, \
            national_id_enc = $3, \
            national_id_last4 = $4, \
            status = 'confirmed', \
            identity_completed_at = now(), \
            version = version + 1, \
            updated_at = now() \
         WHERE id = $1 AND status = 'pending_identity' \
         RETURNING lower(slot)",
    )
    .bind(appointment_id)
    .bind(state.cipher.encrypt_str(&last_name))
    .bind(state.cipher.encrypt_str(&input.national_id))
    .bind(&input.national_id[6..10])
    .fetch_optional(&mut *tx)
    .await?;

    let start_at = match start_at {
        Some(s) => s,
        None => {
            tx.rollback().await.ok();
            return Err(ApiError::gone(
                "token_used",
                "این نوبت دیگر در انتظار تکمیل اطلاعات نیست",
            ));
        }
    };

    sqlx::query("UPDATE identity_tokens SET used_at = now() WHERE id = $1")
        .bind(token_id)
        .execute(&mut *tx)
        .await?;

    write_actor(
        &mut tx,
        tenant_id,
        crate::audit::Actor::system(),
        "identity.submit",
        "appointment",
        Some(appointment_id),
        Some(serde_json::json!({
            "status": { "from": "pending_identity", "to": "confirmed" },
            "national_id_masked": format!("******{}", &input.national_id[6..10]),
            "last_name_completed": true,
            "consent": true,
        })),
    )
    .await?;

    emit(
        &mut tx,
        &state.hub,
        tenant_id,
        "appointment.confirmed",
        event_data(&[
            ("id", serde_json::json!(appointment_id)),
            ("status", serde_json::json!("confirmed")),
        ]),
    )
    .await?;
    tx.commit().await?;

    let local_date = utc_to_local(start_at).date_naive();
    #[derive(serde::Serialize)]
    struct Confirmed {
        status: &'static str,
        jalali_date: String,
        time_local: String,
    }
    crate::routes::ok(Confirmed {
        status: "confirmed",
        jalali_date: format_jalali_persian(local_date),
        time_local: local_hhmm(start_at),
    })
}

/// Development-only: latest SMS outbox entries for the current tenant (to open the magic link
/// in the demo without a real SMS provider). Returns 404 outside development.
pub async fn dev_sms_outbox(
    State(state): State<AppState>,
    user: crate::auth::AuthUser,
) -> Result<Response, ApiError> {
    if !state.cfg.is_development() {
        return Err(ApiError::not_found("مورد یافت نشد"));
    }
    let _ = user;
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let rows: Vec<(
        Uuid,
        String,
        String,
        String,
        String,
        DateTime<Utc>,
        Option<DateTime<Utc>>,
    )> = sqlx::query_as(
        "SELECT id, phone, body, kind, status, created_at, sent_at FROM sms_outbox \
             ORDER BY created_at DESC, id DESC LIMIT 20",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let data: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, phone, body, kind, status, created_at, sent_at)| {
            serde_json::json!({
                "id": id,
                "phone": phone,
                "body": body,
                "kind": kind,
                "status": status,
                "created_at": created_at,
                "sent_at": sent_at,
            })
        })
        .collect();
    crate::routes::ok(data)
}

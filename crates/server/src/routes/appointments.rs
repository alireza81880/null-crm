//! Availability query and appointment lifecycle (book, reschedule, cancel, status, identity link).

use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{OriginalUri, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Duration, Timelike, Utc};
use null_crm_shared::dto::{
    Appointment, AppointmentCreate, AppointmentPage, AppointmentStatus, AppointmentUpdate, Role,
};
use null_crm_shared::jalali::parse_jalali;
use null_crm_shared::national_id;
use null_crm_shared::{encode_cursor, is_valid_phone};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::audit::write_actor;
use crate::auth::{verify_service_auth, AuthUser, ServiceActor};
use crate::availability::{
    compute_availability, load_service, local_to_utc, next_available_slots, pick_resource,
    slot_conflicts_excl, tehran_day_start,
};
use crate::crypto::{random_b64, sha256_bytes};
use crate::db;
use crate::error::ApiError;
use crate::events::{emit, event_data};
use crate::idempotency;
use crate::sms::enqueue_sms;
use crate::state::AppState;

pub const APPT_COLS: &str = "id, service_id, resource_id, customer_phone, customer_first_name, \
     customer_last_name_enc, national_id_last4, lower(slot) AS start_at, upper(slot) AS end_at, \
     status, source, notes, version, identity_completed_at, created_at";

pub type AppointmentRow = (
    Uuid,
    Uuid,
    Uuid,
    String,
    Option<String>,
    Option<Vec<u8>>,
    Option<String>,
    DateTime<Utc>,
    DateTime<Utc>,
    String,
    String,
    Option<String>,
    i32,
    Option<DateTime<Utc>>,
    DateTime<Utc>,
);

pub fn appointment_from_row(
    row: AppointmentRow,
    can_view_last_name: bool,
    cipher: &crate::crypto::FieldCipher,
) -> Result<Appointment, ApiError> {
    let (
        id,
        service_id,
        resource_id,
        customer_phone,
        customer_first_name,
        last_name_enc,
        national_id_last4,
        start_at,
        end_at,
        status_raw,
        source,
        notes,
        version,
        identity_completed_at,
        created_at,
    ) = row;
    let status = AppointmentStatus::parse(&status_raw)
        .ok_or_else(|| ApiError::internal("invalid appointment status"))?;
    let customer_last_name = if can_view_last_name {
        last_name_enc
            .as_ref()
            .and_then(|enc| cipher.decrypt_str(enc).ok())
    } else {
        None
    };
    let national_id_masked = national_id_last4
        .filter(|s| s.len() == 4)
        .map(|last4| format!("******{last4}"));
    Ok(Appointment {
        id,
        service_id,
        resource_id,
        customer_phone,
        customer_first_name,
        customer_last_name,
        national_id_masked,
        start_at,
        end_at,
        status,
        source,
        notes,
        version,
        identity_completed_at,
        created_at,
    })
}

/// Create a one-time identity token (15 min) and queue the SMS containing the public link.
pub async fn create_identity_token_and_sms(
    tx: &mut Transaction<'_, Postgres>,
    cfg: &crate::config::Config,
    tenant_id: Uuid,
    appointment_id: Uuid,
    phone: &str,
) -> Result<(), ApiError> {
    let raw_token = random_b64(32);
    let token_hash = sha256_bytes(raw_token.as_bytes());
    sqlx::query(
        "INSERT INTO identity_tokens (id, tenant_id, appointment_id, token_hash, expires_at, created_at) \
         VALUES ($1, $2, $3, $4, now() + interval '15 minutes', now())",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(appointment_id)
    .bind(&token_hash)
    .execute(&mut **tx)
    .await?;
    let link = format!(
        "{}/identity/{}",
        cfg.public_base_url.trim_end_matches('/'),
        raw_token
    );
    let body = format!(
        "Null CRM: برای تکمیل اطلاعات نوبت خود این لینک را باز کنید (۱۵ دقیقه اعتبار دارد): {link}"
    );
    enqueue_sms(tx, tenant_id, phone, &body, "identity_link").await?;
    Ok(())
}

fn validate_optional_identity(
    first_name: Option<&str>,
    last_name: Option<&str>,
    national_id: Option<&str>,
    notes: Option<&str>,
    is_service: bool,
) -> Result<(), ApiError> {
    if let Some(n) = first_name {
        if n.chars().count() > 60 {
            return Err(ApiError::validation("نام حداکثر ۶۰ کاراکتر است"));
        }
    }
    if let Some(n) = notes {
        if n.chars().count() > 1000 {
            return Err(ApiError::validation("یادداشت حداکثر ۱۰۰۰ کاراکتر است"));
        }
    }
    if is_service && (last_name.is_some() || national_id.is_some()) {
        return Err(ApiError::validation(
            "ثبت نام خانوادگی و کد ملی فقط توسط پذیرش با هویت کامل امکان‌پذیر است",
        ));
    }
    if let Some(ln) = last_name {
        let len = ln.trim().chars().count();
        if !(2..=64).contains(&len) {
            return Err(ApiError::validation(
                "نام خانوادگی باید بین ۲ تا ۶۴ کاراکتر باشد",
            ));
        }
    }
    if let Some(nid) = national_id {
        if !national_id::is_valid(nid) {
            return Err(ApiError::unprocessable(
                "invalid_national_id",
                "کد ملی واردشده معتبر نیست",
            ));
        }
    }
    Ok(())
}

/// Resolve start_at from either `start_at` or `jalali_date` + `time_local`.
fn resolve_start(input: &AppointmentCreate) -> Result<DateTime<Utc>, ApiError> {
    let chosen = match (
        input.start_at,
        input.jalali_date.as_deref(),
        input.time_local.as_deref(),
    ) {
        (Some(start), _, _) => start,
        (None, Some(jalali), Some(time)) => {
            if jalali.is_empty() || time.is_empty() {
                return Err(ApiError::validation("تاریخ یا ساعت شمسی ناقص است"));
            }
            let date = parse_jalali(jalali.trim())
                .ok_or_else(|| ApiError::validation("تاریخ شمسی نامعتبر است (مثال: 1405-10-12)"))?;
            let t = crate::availability::parse_hhmm(time.trim())
                .ok_or_else(|| ApiError::validation("ساعت باید به قالب HH:MM باشد"))?;
            local_to_utc(date, t)
        }
        _ => {
            return Err(ApiError::validation(
                "زمان نوبت باید با start_at یا جفت jalali_date و time_local مشخص شود",
            ));
        }
    };
    if chosen.second() != 0 || chosen.nanosecond() != 0 {
        return Err(ApiError::validation("زمان نوبت باید مضرب دقیقه باشد"));
    }
    Ok(chosen)
}

enum Caller {
    User(AuthUser),
    Service(ServiceActor),
}

// ---------------------------------------------------------------------------
// GET /availability
// ---------------------------------------------------------------------------

pub async fn get_availability(
    State(state): State<AppState>,
    user: AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let service_id_raw = params
        .get("service_id")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::validation("پارامتر service_id الزامی است"))?;
    let service_id = crate::routes::parse_uuid(service_id_raw, "service_id")?;
    let resource_filter = crate::routes::parse_opt_uuid(params.get("resource_id"), "resource_id")?;

    let date_param = params
        .get("date")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let jalali_param = params
        .get("jalali_date")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let date = match (date_param, jalali_param) {
        (Some(d), None) => chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d")
            .map_err(|_| ApiError::validation("قالب تاریخ باید YYYY-MM-DD باشد"))?,
        (None, Some(j)) => parse_jalali(j)
            .ok_or_else(|| ApiError::validation("تاریخ شمسی نامعتبر است (مثال: 1405-10-12)"))?,
        _ => {
            return Err(ApiError::validation(
                "یکی از پارامترهای date یا jalali_date الزامی است",
            ));
        }
    };
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let service = load_service(&mut tx, service_id)
        .await?
        .ok_or_else(|| ApiError::validation("خدمت یافت نشد"))?;
    if !service.active {
        return Err(ApiError::validation("خدمت غیرفعال است"));
    }
    if let Some(rid) = resource_filter {
        let candidates =
            crate::availability::candidate_resources(&mut tx, service_id, Some(rid)).await?;
        if candidates.is_empty() {
            return Err(ApiError::validation(
                "منبع انتخاب‌شده برای این خدمت تعریف نشده است",
            ));
        }
    }
    let resp = compute_availability(&mut tx, &service, resource_filter, date, Utc::now()).await?;
    tx.commit().await?;
    crate::routes::ok(resp)
}

// ---------------------------------------------------------------------------
// GET /appointments
// ---------------------------------------------------------------------------

pub async fn list_appointments(
    State(state): State<AppState>,
    user: AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let date_from = crate::routes::parse_opt_date(params.get("date_from"), "date_from")?;
    let date_to = crate::routes::parse_opt_date(params.get("date_to"), "date_to")?;
    if let (Some(f), Some(t)) = (date_from, date_to) {
        if t < f {
            return Err(ApiError::validation("date_to نباید قبل از date_from باشد"));
        }
    }
    let resource_id = crate::routes::parse_opt_uuid(params.get("resource_id"), "resource_id")?;
    let status = match params
        .get("status")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s) => Some(
            AppointmentStatus::parse(s)
                .ok_or_else(|| ApiError::validation("وضعیت نوبت نامعتبر است"))?
                .as_str(),
        ),
    };
    let limit = crate::routes::parse_limit(params.get("limit"))?;
    let cursor = match params
        .get("cursor")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(c) => Some(
            null_crm_shared::decode_cursor(c)
                .ok_or_else(|| ApiError::validation("cursor نامعتبر است"))?,
        ),
    };

    let from_ts = date_from.map(tehran_day_start);
    let to_ts = date_to.map(|d| tehran_day_start(d + Duration::days(1)));

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let sql = format!(
        "SELECT {APPT_COLS} FROM appointments \
         WHERE tenant_id = $1 \
           AND ($2::timestamptz IS NULL OR lower(slot) >= $2) \
           AND ($3::timestamptz IS NULL OR lower(slot) < $3) \
           AND ($4::uuid IS NULL OR resource_id = $4) \
           AND ($5::text IS NULL OR status = $5) \
           AND ($6::timestamptz IS NULL OR (lower(slot), id) > ($6, $7)) \
         ORDER BY lower(slot) ASC, id ASC LIMIT $8"
    );
    let rows: Vec<AppointmentRow> = sqlx::query_as(&sql)
        .bind(user.tenant_id)
        .bind(from_ts)
        .bind(to_ts)
        .bind(resource_id)
        .bind(status)
        .bind(cursor.map(|c| c.0))
        .bind(cursor.map(|c| c.1))
        .bind(limit + 1)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;

    let can_view_last_name = user.role == Role::Owner;
    let mut data: Vec<Appointment> = rows
        .into_iter()
        .map(|r| appointment_from_row(r, can_view_last_name, &state.cipher))
        .collect::<Result<Vec<_>, _>>()?;
    let has_more = data.len() as i64 > limit;
    if has_more {
        data.truncate(limit as usize);
    }
    let next_cursor = if has_more {
        data.last().map(|a| encode_cursor(a.start_at, a.id))
    } else {
        None
    };
    crate::routes::ok(AppointmentPage { data, next_cursor })
}

// ---------------------------------------------------------------------------
// POST /appointments
// ---------------------------------------------------------------------------

pub async fn create_appointment(
    State(state): State<AppState>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    body: Bytes,
) -> Result<Response, ApiError> {
    let caller = if headers.contains_key(header::AUTHORIZATION) {
        Caller::User(AuthUser::from_headers(&state, &headers)?)
    } else {
        Caller::Service(verify_service_auth(&state, &headers, "POST", uri.path(), &body).await?)
    };
    let (tenant_id, actor, is_service, can_view_last_name) = match &caller {
        Caller::User(u) => {
            if !u.role.can_write() {
                return Err(ApiError::forbidden("نقش شما اجازه ثبت نوبت را ندارد"));
            }
            (u.tenant_id, u.actor(), false, u.role == Role::Owner)
        }
        Caller::Service(s) => (s.tenant_id, s.actor(), true, false),
    };

    let input: AppointmentCreate = crate::routes::parse_json(&body)?;
    if !is_valid_phone(&input.customer_phone) {
        return Err(ApiError::validation(
            "شماره موبایل مشتری باید ۱۱ رقم و با ۰۹ شروع شود",
        ));
    }
    validate_optional_identity(
        input.customer_first_name.as_deref(),
        input.customer_last_name.as_deref(),
        input.national_id.as_deref(),
        input.notes.as_deref(),
        is_service,
    )?;
    let start_at = resolve_start(&input)?;

    let key = idempotency::parse_idempotency_key(
        headers.get("idempotency-key").and_then(|v| v.to_str().ok()),
    )?;
    let body_hash = idempotency::body_hash(&body);
    let endpoint = "appointments.create";

    let mut tx = db::begin_tenant(&state.pool, tenant_id).await?;
    if let Some(k) = &key {
        idempotency::lock_key(&mut tx, tenant_id, endpoint, k).await?;
        if let Some((status, cached)) =
            idempotency::lookup(&mut tx, tenant_id, endpoint, k, &body_hash).await?
        {
            tx.commit().await?;
            return Ok(crate::routes::json_response(status, &cached));
        }
    }

    let service = load_service(&mut tx, input.service_id)
        .await?
        .ok_or_else(|| ApiError::validation("خدمت یافت نشد"))?;
    if !service.active {
        return Err(ApiError::validation("خدمت غیرفعال است"));
    }
    let end_at = start_at + Duration::minutes(i64::from(service.duration_min));

    // If an explicit resource is given, it must be offered for this service.
    if let Some(rid) = input.resource_id {
        let candidates =
            crate::availability::candidate_resources(&mut tx, service.id, Some(rid)).await?;
        if candidates.is_empty() {
            return Err(ApiError::validation(
                "منبع انتخاب‌شده برای این خدمت تعریف نشده است",
            ));
        }
    }

    let chosen_resource =
        pick_resource(&mut tx, &service, input.resource_id, start_at, end_at).await?;

    let resource_id = match chosen_resource {
        Some(rid) => rid,
        None => {
            tx.rollback().await.ok();
            let alternatives = next_available_slots(
                &state.pool,
                tenant_id,
                service.id,
                input.resource_id,
                start_at,
                3,
            )
            .await
            .unwrap_or_default();
            return Err(ApiError::conflict(
                "slot_taken",
                "این زمان قابل رزرو نیست یا قبلاً رزرو شده است",
            )
            .with_extra("alternatives", serde_json::to_value(&alternatives)?));
        }
    };

    let status = if is_service {
        AppointmentStatus::PendingIdentity
    } else {
        AppointmentStatus::Confirmed
    };
    let last_name_enc = input
        .customer_last_name
        .as_deref()
        .map(|v| state.cipher.encrypt_str(v.trim()));
    let national_id_enc = input
        .national_id
        .as_deref()
        .map(|v| state.cipher.encrypt_str(v));
    let last4 = input
        .national_id
        .as_deref()
        .filter(|v| v.len() == 10)
        .map(|v| v[6..10].to_string());
    let identity_completed_at = if last_name_enc.is_some() || national_id_enc.is_some() {
        Some(Utc::now())
    } else {
        None
    };
    let id = Uuid::now_v7();
    let insert_sql = format!(
        "INSERT INTO appointments (id, tenant_id, service_id, resource_id, customer_phone, \
            customer_first_name, customer_last_name_enc, national_id_enc, national_id_last4, \
            slot, status, source, notes, version, identity_completed_at, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, tstzrange($10, $11, '[)'), $12, $13, $14, 1, $15, now(), now()) \
         RETURNING {APPT_COLS}"
    );
    let insert_result = sqlx::query_as::<_, AppointmentRow>(&insert_sql)
        .bind(id)
        .bind(tenant_id)
        .bind(service.id)
        .bind(resource_id)
        .bind(&input.customer_phone)
        .bind(&input.customer_first_name)
        .bind(&last_name_enc)
        .bind(&national_id_enc)
        .bind(&last4)
        .bind(start_at)
        .bind(end_at)
        .bind(status.as_str())
        .bind(if is_service { "voice_agent" } else { "staff" })
        .bind(&input.notes)
        .bind(identity_completed_at)
        .fetch_one(&mut *tx)
        .await;

    let row = match insert_result {
        Ok(row) => row,
        Err(e) if db::is_exclusion_violation(&e) => {
            tx.rollback().await.ok();
            let alternatives = next_available_slots(
                &state.pool,
                tenant_id,
                service.id,
                input.resource_id,
                start_at,
                3,
            )
            .await
            .unwrap_or_default();
            return Err(
                ApiError::conflict("slot_taken", "این زمان هم‌اکنون رزرو شده است")
                    .with_extra("alternatives", serde_json::to_value(&alternatives)?),
            );
        }
        Err(e) => return Err(e.into()),
    };
    let appointment = appointment_from_row(row, can_view_last_name, &state.cipher)?;

    write_actor(
        &mut tx,
        tenant_id,
        actor,
        "appointment.create",
        "appointment",
        Some(appointment.id),
        Some(serde_json::json!({
            "status": appointment.status.as_str(),
            "source": appointment.source,
            "service_id": appointment.service_id,
            "resource_id": appointment.resource_id,
            "start_at": appointment.start_at,
            "end_at": appointment.end_at,
        })),
    )
    .await?;

    if is_service {
        create_identity_token_and_sms(
            &mut tx,
            &state.cfg,
            tenant_id,
            appointment.id,
            &appointment.customer_phone,
        )
        .await?;
    }

    emit(
        &mut tx,
        &state.hub,
        tenant_id,
        "appointment.created",
        event_data(&[
            ("id", serde_json::json!(appointment.id)),
            ("status", serde_json::json!(appointment.status.as_str())),
            ("start_at", serde_json::json!(appointment.start_at)),
            ("resource_id", serde_json::json!(appointment.resource_id)),
        ]),
    )
    .await?;

    let value = serde_json::to_value(&appointment)?;
    if let Some(k) = &key {
        idempotency::store(
            &mut tx,
            tenant_id,
            endpoint,
            k,
            &body_hash,
            StatusCode::CREATED,
            &value,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(crate::routes::json_response(StatusCode::CREATED, &value))
}

// ---------------------------------------------------------------------------
// GET /appointments/{id}
// ---------------------------------------------------------------------------

pub async fn get_appointment(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let appt_id = crate::routes::parse_uuid(&id, "id")?;
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let sql = format!("SELECT {APPT_COLS} FROM appointments WHERE id = $1");
    let row: Option<AppointmentRow> = sqlx::query_as(&sql)
        .bind(appt_id)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;
    let row = row.ok_or_else(|| ApiError::not_found("نوبت یافت نشد"))?;
    let appt = appointment_from_row(row, user.role == Role::Owner, &state.cipher)?;
    crate::routes::ok(appt)
}

// ---------------------------------------------------------------------------
// PATCH /appointments/{id} — reschedule with optimistic lock on `version`
// ---------------------------------------------------------------------------

pub async fn reschedule_appointment(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    if !user.role.can_write() {
        return Err(ApiError::forbidden("نقش شما اجازه ویرایش نوبت را ندارد"));
    }
    let appt_id = crate::routes::parse_uuid(&id, "id")?;
    let input: AppointmentUpdate = crate::routes::parse_json(&body)?;
    if input.version < 1 {
        return Err(ApiError::validation("نسخه نوبت نامعتبر است"));
    }
    if let Some(notes) = &input.notes {
        if notes.chars().count() > 1000 {
            return Err(ApiError::validation("یادداشت حداکثر ۱۰۰۰ کاراکتر است"));
        }
    }
    if let Some(start) = input.start_at {
        if start.second() != 0 || start.nanosecond() != 0 {
            return Err(ApiError::validation("زمان نوبت باید مضرب دقیقه باشد"));
        }
    }

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let select_sql = format!("SELECT {APPT_COLS} FROM appointments WHERE id = $1");
    let row: Option<AppointmentRow> = sqlx::query_as(&select_sql)
        .bind(appt_id)
        .fetch_optional(&mut *tx)
        .await?;
    let current = appointment_from_row(
        row.ok_or_else(|| ApiError::not_found("نوبت یافت نشد"))?,
        user.role == Role::Owner,
        &state.cipher,
    )?;
    if current.version != input.version {
        return Err(
            ApiError::conflict("version_conflict", "نوبت توسط کاربر دیگری تغییر کرده است")
                .with_extra("current_version", current.version),
        );
    }
    if current.status == AppointmentStatus::Cancelled {
        return Err(ApiError::validation("نوبت لغوشده قابل تغییر نیست"));
    }

    let service = load_service(&mut tx, current.service_id)
        .await?
        .ok_or_else(|| ApiError::internal("service of appointment is missing"))?;
    let new_start = input.start_at.unwrap_or(current.start_at);
    let new_resource = input.resource_id.unwrap_or(current.resource_id);
    let new_end = new_start + Duration::minutes(i64::from(service.duration_min));

    let candidates =
        crate::availability::candidate_resources(&mut tx, service.id, Some(new_resource)).await?;
    if candidates.is_empty() {
        return Err(ApiError::validation(
            "منبع انتخاب‌شده برای این خدمت تعریف نشده است",
        ));
    }
    if !crate::availability::within_business_hours(&mut tx, new_resource, new_start, new_end)
        .await?
    {
        return Err(ApiError::conflict(
            "slot_taken",
            "زمان انتخاب‌شده خارج از ساعات کاری منبع است",
        ));
    }
    if slot_conflicts_excl(
        &mut tx,
        new_resource,
        new_start,
        new_end,
        service.buffer_min,
        Some(appt_id),
    )
    .await?
    {
        tx.rollback().await.ok();
        let alternatives = next_available_slots(
            &state.pool,
            user.tenant_id,
            service.id,
            input.resource_id,
            new_start,
            3,
        )
        .await
        .unwrap_or_default();
        return Err(
            ApiError::conflict("slot_taken", "این زمان هم‌اکنون رزرو شده است")
                .with_extra("alternatives", serde_json::to_value(&alternatives)?),
        );
    }

    let new_notes = input.notes.clone().or_else(|| current.notes.clone());
    let update_sql = format!(
        "UPDATE appointments SET resource_id = $2, slot = tstzrange($3, $4, '[)'), notes = $5, \
            version = version + 1, updated_at = now() \
         WHERE id = $1 AND version = $6 RETURNING {APPT_COLS}"
    );
    let update_result = sqlx::query_as::<_, AppointmentRow>(&update_sql)
        .bind(appt_id)
        .bind(new_resource)
        .bind(new_start)
        .bind(new_end)
        .bind(&new_notes)
        .bind(input.version)
        .fetch_optional(&mut *tx)
        .await;
    let row = match update_result {
        Ok(Some(row)) => row,
        Ok(None) => {
            return Err(ApiError::conflict(
                "version_conflict",
                "نوبت توسط کاربر دیگری تغییر کرده است",
            ));
        }
        Err(e) if db::is_exclusion_violation(&e) => {
            tx.rollback().await.ok();
            let alternatives = next_available_slots(
                &state.pool,
                user.tenant_id,
                service.id,
                input.resource_id,
                new_start,
                3,
            )
            .await
            .unwrap_or_default();
            return Err(
                ApiError::conflict("slot_taken", "این زمان هم‌اکنون رزرو شده است")
                    .with_extra("alternatives", serde_json::to_value(&alternatives)?),
            );
        }
        Err(e) => return Err(e.into()),
    };
    let updated = appointment_from_row(row, user.role == Role::Owner, &state.cipher)?;

    let diff = serde_json::json!({
        "start_at": { "from": current.start_at, "to": updated.start_at },
        "resource_id": { "from": current.resource_id, "to": updated.resource_id },
        "notes": { "from": current.notes, "to": updated.notes },
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "appointment.update",
        "appointment",
        Some(updated.id),
        Some(diff),
    )
    .await?;
    tx.commit().await?;
    crate::routes::ok(updated)
}

// ---------------------------------------------------------------------------
// POST /appointments/{id}/cancel
// ---------------------------------------------------------------------------

pub async fn cancel_appointment(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    if !user.role.can_write() {
        return Err(ApiError::forbidden("نقش شما اجازه لغو نوبت را ندارد"));
    }
    let appt_id = crate::routes::parse_uuid(&id, "id")?;
    let reason: Option<String> = if body.iter().all(u8::is_ascii_whitespace) {
        None
    } else {
        #[derive(serde::Deserialize)]
        struct CancelInput {
            #[serde(default)]
            reason: Option<String>,
        }
        let input: CancelInput = crate::routes::parse_json(&body)?;
        match input.reason {
            Some(r) if r.chars().count() > 500 => {
                return Err(ApiError::validation("دلیل لغو حداکثر ۵۰۰ کاراکتر است"));
            }
            Some(r) if !r.trim().is_empty() => Some(r.trim().to_string()),
            _ => None,
        }
    };

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let select_sql = format!("SELECT {APPT_COLS} FROM appointments WHERE id = $1");
    let row: Option<AppointmentRow> = sqlx::query_as(&select_sql)
        .bind(appt_id)
        .fetch_optional(&mut *tx)
        .await?;
    let current = appointment_from_row(
        row.ok_or_else(|| ApiError::not_found("نوبت یافت نشد"))?,
        user.role == Role::Owner,
        &state.cipher,
    )?;
    if current.status == AppointmentStatus::Cancelled {
        tx.commit().await?;
        return crate::routes::ok(current);
    }
    if current.status == AppointmentStatus::Completed {
        return Err(ApiError::validation("نوبت انجام‌شده قابل لغو نیست"));
    }

    let update_sql = format!(
        "UPDATE appointments SET status = 'cancelled', cancel_reason = $2, \
            version = version + 1, updated_at = now() WHERE id = $1 RETURNING {APPT_COLS}"
    );
    let updated_row: AppointmentRow = sqlx::query_as(&update_sql)
        .bind(appt_id)
        .bind(&reason)
        .fetch_one(&mut *tx)
        .await?;
    let updated = appointment_from_row(updated_row, user.role == Role::Owner, &state.cipher)?;

    let diff = serde_json::json!({
        "status": { "from": current.status.as_str(), "to": "cancelled" },
        "reason": reason,
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "appointment.cancel",
        "appointment",
        Some(updated.id),
        Some(diff),
    )
    .await?;
    emit(
        &mut tx,
        &state.hub,
        user.tenant_id,
        "appointment.cancelled",
        event_data(&[
            ("id", serde_json::json!(updated.id)),
            ("status", serde_json::json!("cancelled")),
        ]),
    )
    .await?;
    tx.commit().await?;
    crate::routes::ok(updated)
}

// ---------------------------------------------------------------------------
// POST /appointments/{id}/status
// ---------------------------------------------------------------------------

pub async fn set_appointment_status(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    if !user.role.can_write() {
        return Err(ApiError::forbidden(
            "نقش شما اجازه تغییر وضعیت نوبت را ندارد",
        ));
    }
    let appt_id = crate::routes::parse_uuid(&id, "id")?;
    #[derive(serde::Deserialize)]
    struct StatusInput {
        status: AppointmentStatus,
    }
    let input: StatusInput = crate::routes::parse_json(&body)?;
    if !matches!(
        input.status,
        AppointmentStatus::Confirmed | AppointmentStatus::Completed | AppointmentStatus::NoShow
    ) {
        return Err(ApiError::validation(
            "وضعیت باید یکی از confirmed، completed یا no_show باشد",
        ));
    }

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let select_sql = format!("SELECT {APPT_COLS} FROM appointments WHERE id = $1");
    let row: Option<AppointmentRow> = sqlx::query_as(&select_sql)
        .bind(appt_id)
        .fetch_optional(&mut *tx)
        .await?;
    let current = appointment_from_row(
        row.ok_or_else(|| ApiError::not_found("نوبت یافت نشد"))?,
        user.role == Role::Owner,
        &state.cipher,
    )?;
    if current.status == AppointmentStatus::Cancelled {
        return Err(ApiError::validation("نوبت لغوشده قابل تغییر وضعیت نیست"));
    }

    let update_sql = format!(
        "UPDATE appointments SET status = $2, version = version + 1, updated_at = now() \
         WHERE id = $1 RETURNING {APPT_COLS}"
    );
    let updated_row: AppointmentRow = sqlx::query_as(&update_sql)
        .bind(appt_id)
        .bind(input.status.as_str())
        .fetch_one(&mut *tx)
        .await?;
    let updated = appointment_from_row(updated_row, user.role == Role::Owner, &state.cipher)?;

    let diff = serde_json::json!({
        "status": { "from": current.status.as_str(), "to": updated.status.as_str() },
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "appointment.status",
        "appointment",
        Some(updated.id),
        Some(diff),
    )
    .await?;
    if updated.status == AppointmentStatus::Confirmed {
        emit(
            &mut tx,
            &state.hub,
            user.tenant_id,
            "appointment.confirmed",
            event_data(&[
                ("id", serde_json::json!(updated.id)),
                ("status", serde_json::json!("confirmed")),
            ]),
        )
        .await?;
    }
    tx.commit().await?;
    crate::routes::ok(updated)
}

// ---------------------------------------------------------------------------
// POST /appointments/{id}/identity-link
// ---------------------------------------------------------------------------

pub async fn resend_identity_link(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    if !user.role.can_write() {
        return Err(ApiError::forbidden(
            "نقش شما اجازه ارسال لینک هویت را ندارد",
        ));
    }
    let appt_id = crate::routes::parse_uuid(&id, "id")?;

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let row: Option<(Uuid, String, String, Uuid)> = sqlx::query_as(
        "SELECT id, status, customer_phone, tenant_id FROM appointments WHERE id = $1",
    )
    .bind(appt_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (_, status, phone, tenant_id) = row.ok_or_else(|| ApiError::not_found("نوبت یافت نشد"))?;
    if status != "pending_identity" {
        return Err(ApiError::validation(
            "ارسال مجدد لینک فقط برای نوبت در انتظار تکمیل اطلاعات امکان‌پذیر است",
        ));
    }
    let recent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM identity_tokens \
         WHERE appointment_id = $1 AND created_at > now() - interval '1 minute'",
    )
    .bind(appt_id)
    .fetch_one(&mut *tx)
    .await?;
    if recent >= 3 {
        return Err(ApiError::too_many(
            60,
            "لینک هویت در یک دقیقه گذشته چند بار ارسال شده است؛ کمی بعد دوباره تلاش کنید",
        ));
    }
    sqlx::query(
        "UPDATE identity_tokens SET expires_at = now() \
         WHERE appointment_id = $1 AND used_at IS NULL AND expires_at > now()",
    )
    .bind(appt_id)
    .execute(&mut *tx)
    .await?;
    create_identity_token_and_sms(&mut tx, &state.cfg, tenant_id, appt_id, &phone).await?;

    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "appointment.identity_link_sent",
        "appointment",
        Some(appt_id),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::ACCEPTED,
        axum::Json(serde_json::json!({ "status": "queued" })),
    )
        .into_response())
}

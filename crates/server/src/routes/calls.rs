//! Voice-agent call ingestion (API key + HMAC) and call listing for staff.

use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{OriginalUri, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Utc};
use null_crm_shared::dto::{Call, CallCreate, CallOutcome, CallPage};
use null_crm_shared::is_valid_phone;
use uuid::Uuid;

use crate::audit::write_actor;
use crate::auth::verify_service_auth;
use crate::db;
use crate::error::ApiError;
use crate::events::{emit, event_data};
use crate::idempotency;
use crate::state::AppState;

pub const CALL_COLS: &str = "id, caller_phone, started_at, duration_sec, intent, outcome, \
     summary, agent_version, lead_id, appointment_id, created_at";

type CallRow = (
    Uuid,
    String,
    DateTime<Utc>,
    Option<i32>,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<Uuid>,
    Option<Uuid>,
    DateTime<Utc>,
);

fn call_from_row(row: CallRow) -> Result<Call, ApiError> {
    let (
        id,
        caller_phone,
        started_at,
        duration_sec,
        intent,
        outcome_raw,
        summary,
        agent_version,
        lead_id,
        appointment_id,
        created_at,
    ) = row;
    let outcome = CallOutcome::parse(&outcome_raw)
        .ok_or_else(|| ApiError::internal("invalid call outcome"))?;
    Ok(Call {
        id,
        caller_phone,
        started_at,
        duration_sec,
        intent,
        outcome,
        summary,
        agent_version,
        lead_id,
        appointment_id,
        created_at,
    })
}

pub async fn ingest_call(
    State(state): State<AppState>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    body: Bytes,
) -> Result<Response, ApiError> {
    let service = verify_service_auth(&state, &headers, "POST", uri.path(), &body).await?;
    let tenant_id = service.tenant_id;

    let input: CallCreate = crate::routes::parse_json(&body)?;
    if !is_valid_phone(&input.caller_phone) {
        return Err(ApiError::validation(
            "شماره تماس‌گیرنده باید ۱۱ رقم و با ۰۹ شروع شود",
        ));
    }
    if let Some(d) = input.duration_sec {
        if d < 0 {
            return Err(ApiError::validation("مدت تماس نمی‌تواند منفی باشد"));
        }
    }
    if let Some(intent) = &input.intent {
        if intent.chars().count() > 120 {
            return Err(ApiError::validation("نیت تماس حداکثر ۱۲۰ کاراکتر است"));
        }
    }
    if let Some(summary) = &input.summary {
        if summary.chars().count() > 2000 {
            return Err(ApiError::validation("خلاصه تماس حداکثر ۲۰۰۰ کاراکتر است"));
        }
    }

    let key = idempotency::parse_idempotency_key(
        headers.get("idempotency-key").and_then(|v| v.to_str().ok()),
    )?;
    let body_hash = idempotency::body_hash(&body);
    let endpoint = "calls.create";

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

    if let Some(lead_id) = input.lead_id {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM leads WHERE id = $1)")
            .bind(lead_id)
            .fetch_one(&mut *tx)
            .await?;
        if !exists {
            return Err(ApiError::validation("سرنخ مرتبط یافت نشد"));
        }
    }
    if let Some(appt_id) = input.appointment_id {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM appointments WHERE id = $1)")
                .bind(appt_id)
                .fetch_one(&mut *tx)
                .await?;
        if !exists {
            return Err(ApiError::validation("نوبت مرتبط یافت نشد"));
        }
    }

    let id = Uuid::now_v7();
    let sql = format!(
        "INSERT INTO calls (id, tenant_id, caller_phone, started_at, duration_sec, intent, outcome, \
            summary, agent_version, lead_id, appointment_id, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, now()) \
         RETURNING {CALL_COLS}"
    );
    let row: CallRow = sqlx::query_as(&sql)
        .bind(id)
        .bind(tenant_id)
        .bind(&input.caller_phone)
        .bind(input.started_at)
        .bind(input.duration_sec)
        .bind(&input.intent)
        .bind(input.outcome.as_str())
        .bind(&input.summary)
        .bind(&input.agent_version)
        .bind(input.lead_id)
        .bind(input.appointment_id)
        .fetch_one(&mut *tx)
        .await?;
    let call = call_from_row(row)?;

    let diff = serde_json::json!({
        "caller_phone": null_crm_shared::mask_phone(&call.caller_phone),
        "outcome": call.outcome.as_str(),
        "intent": call.intent,
        "duration_sec": call.duration_sec,
        "lead_id": call.lead_id,
        "appointment_id": call.appointment_id,
    });
    write_actor(
        &mut tx,
        tenant_id,
        service.actor(),
        "call.create",
        "call",
        Some(call.id),
        Some(diff),
    )
    .await?;
    emit(
        &mut tx,
        &state.hub,
        tenant_id,
        "call.created",
        event_data(&[
            ("id", serde_json::json!(call.id)),
            ("outcome", serde_json::json!(call.outcome.as_str())),
            ("intent", serde_json::json!(call.intent)),
            ("has_summary", serde_json::json!(call.summary.is_some())),
        ]),
    )
    .await?;

    let value = serde_json::to_value(&call)?;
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

pub async fn list_calls(
    State(state): State<AppState>,
    user: crate::auth::AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let outcome = match params
        .get("outcome")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s) => Some(
            CallOutcome::parse(s)
                .ok_or_else(|| ApiError::validation("پیامد تماس نامعتبر است"))?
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

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let sql = format!(
        "SELECT {CALL_COLS} FROM calls \
         WHERE tenant_id = $1 \
           AND ($2::text IS NULL OR outcome = $2) \
           AND ($3::timestamptz IS NULL OR (created_at, id) < ($3, $4)) \
         ORDER BY created_at DESC, id DESC LIMIT $5"
    );
    let rows: Vec<CallRow> = sqlx::query_as(&sql)
        .bind(user.tenant_id)
        .bind(outcome)
        .bind(cursor.map(|c| c.0))
        .bind(cursor.map(|c| c.1))
        .bind(limit + 1)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;

    let mut data: Vec<Call> = rows
        .into_iter()
        .map(call_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    let has_more = data.len() as i64 > limit;
    if has_more {
        data.truncate(limit as usize);
    }
    let next_cursor = if has_more {
        data.last()
            .map(|c| null_crm_shared::encode_cursor(c.created_at, c.id))
    } else {
        None
    };
    crate::routes::ok(CallPage { data, next_cursor })
}

pub async fn get_call(
    State(state): State<AppState>,
    user: crate::auth::AuthUser,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let call_id = crate::routes::parse_uuid(&id, "id")?;
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let sql = format!("SELECT {CALL_COLS} FROM calls WHERE id = $1");
    let row: Option<CallRow> = sqlx::query_as(&sql)
        .bind(call_id)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;
    let row = row.ok_or_else(|| ApiError::not_found("تماس یافت نشد"))?;
    crate::routes::ok(call_from_row(row)?)
}

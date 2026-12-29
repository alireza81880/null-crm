//! Leads: CRUD, Kanban stage moves, notes and timeline.

use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{OriginalUri, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Utc};
use null_crm_shared::dto::{
    Lead, LeadCreate, LeadPage, LeadSource, LeadStage, LeadUpdate, Note, TimelineItem,
};
use null_crm_shared::jalali::to_ascii_digits;
use null_crm_shared::{encode_cursor, is_valid_phone};
use uuid::Uuid;

use crate::audit::write_actor;
use crate::auth::{verify_service_auth, AuthUser, ServiceActor};
use crate::db;
use crate::error::ApiError;
use crate::events::{emit, event_data};
use crate::idempotency;
use crate::state::AppState;

pub const LEAD_COLS: &str = "id, contact_name, phone, stage, source, tags, value_estimate, \
     owner_user_id, call_id, appointment_id, created_at, updated_at";

type LeadRow = (
    Uuid,
    Option<String>,
    String,
    String,
    String,
    Vec<String>,
    Option<i64>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    DateTime<Utc>,
    DateTime<Utc>,
);

pub fn lead_from_row(row: LeadRow) -> Result<Lead, ApiError> {
    let (
        id,
        contact_name,
        phone,
        stage_raw,
        source_raw,
        tags,
        value_estimate,
        owner_user_id,
        call_id,
        appointment_id,
        created_at,
        updated_at,
    ) = row;
    let stage =
        LeadStage::parse(&stage_raw).ok_or_else(|| ApiError::internal("invalid lead stage"))?;
    let source =
        LeadSource::parse(&source_raw).ok_or_else(|| ApiError::internal("invalid lead source"))?;
    Ok(Lead {
        id,
        contact_name,
        phone,
        stage,
        source,
        tags,
        value_estimate,
        owner_user_id,
        call_id,
        appointment_id,
        created_at,
        updated_at,
    })
}

pub fn stage_fa(stage: &str) -> &'static str {
    match stage {
        "new" => "جدید",
        "contacted" => "در تماس",
        "qualified" => "واجد شرایط",
        "won" => "موفق",
        "lost" => "ناموفق",
        other => {
            let _ = other;
            "نامشخص"
        }
    }
}

fn escape_like(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub async fn list_leads(
    State(state): State<AppState>,
    user: AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let stage = match params
        .get("stage")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s) => Some(
            LeadStage::parse(s)
                .ok_or_else(|| ApiError::validation("مرحله سرنخ نامعتبر است"))?
                .as_str(),
        ),
    };
    let source = match params
        .get("source")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s) => Some(
            LeadSource::parse(s)
                .ok_or_else(|| ApiError::validation("منبع سرنخ نامعتبر است"))?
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
    let q_raw = params.get("q").map(|s| s.trim()).filter(|s| !s.is_empty());
    let q_name = q_raw.map(escape_like);
    let q_phone = q_raw.map(|q| escape_like(&to_ascii_digits(q)));

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let sql = format!(
        "SELECT {LEAD_COLS} FROM leads \
         WHERE tenant_id = $1 \
           AND ($2::text IS NULL OR stage = $2) \
           AND ($3::text IS NULL OR source = $3) \
           AND ($4::text IS NULL OR contact_name ILIKE '%' || $4 || '%' ESCAPE '\\' OR phone ILIKE '%' || $5 || '%') \
           AND ($6::timestamptz IS NULL OR (created_at, id) < ($6, $7)) \
         ORDER BY created_at DESC, id DESC \
         LIMIT $8"
    );
    let rows: Vec<LeadRow> = sqlx::query_as(&sql)
        .bind(user.tenant_id)
        .bind(stage)
        .bind(source)
        .bind(q_name)
        .bind(q_phone)
        .bind(cursor.map(|c| c.0))
        .bind(cursor.map(|c| c.1))
        .bind(limit + 1)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;

    let mut leads: Vec<Lead> = rows
        .into_iter()
        .map(lead_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    let has_more = leads.len() as i64 > limit;
    if has_more {
        leads.truncate(limit as usize);
    }
    let next_cursor = if has_more {
        leads.last().map(|l| encode_cursor(l.created_at, l.id))
    } else {
        None
    };
    crate::routes::ok(LeadPage {
        data: leads,
        next_cursor,
    })
}

enum Caller {
    User(AuthUser),
    Service(ServiceActor),
}

pub async fn create_lead(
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
    let (tenant_id, actor) = match &caller {
        Caller::User(u) => {
            if !u.role.can_write() {
                return Err(ApiError::forbidden("نقش شما اجازه ساخت سرنخ را ندارد"));
            }
            (u.tenant_id, u.actor())
        }
        Caller::Service(s) => (s.tenant_id, s.actor()),
    };
    let is_service = matches!(caller, Caller::Service(_));

    let input: LeadCreate = crate::routes::parse_json(&body)?;
    if !is_valid_phone(&input.phone) {
        return Err(ApiError::validation(
            "شماره موبایل باید ۱۱ رقم و با ۰۹ شروع شود",
        ));
    }
    if is_service && input.source != LeadSource::VoiceCall {
        return Err(ApiError::validation(
            "دستیار صوتی فقط می‌تواند سرنخ با منبع voice_call بسازد",
        ));
    }
    if let Some(name) = &input.contact_name {
        if name.chars().count() > 100 {
            return Err(ApiError::validation("نام مخاطب حداکثر ۱۰۰ کاراکتر است"));
        }
    }
    if input.tags.len() > 10 {
        return Err(ApiError::validation("حداکثر ۱۰ برچسب مجاز است"));
    }
    if input
        .tags
        .iter()
        .any(|t| t.trim().is_empty() || t.chars().count() > 40)
    {
        return Err(ApiError::validation(
            "هر برچسب باید بین ۱ تا ۴۰ کاراکتر باشد",
        ));
    }
    if let Some(v) = input.value_estimate {
        if v < 0 {
            return Err(ApiError::validation("ارزش تخمینی نمی‌تواند منفی باشد"));
        }
    }

    let key = idempotency::parse_idempotency_key(
        headers.get("idempotency-key").and_then(|v| v.to_str().ok()),
    )?;
    let body_hash = idempotency::body_hash(&body);
    let endpoint = "leads.create";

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

    if let Some(call_id) = input.call_id {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM calls WHERE id = $1)")
            .bind(call_id)
            .fetch_one(&mut *tx)
            .await?;
        if !exists {
            return Err(ApiError::validation("تماس مرتبط یافت نشد"));
        }
    }

    let duplicate: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM leads WHERE phone = $1 LIMIT 1")
            .bind(&input.phone)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(existing_id) = duplicate {
        return Err(ApiError::conflict(
            "duplicate_phone",
            "سرنخ دیگری با همین شماره موبایل وجود دارد",
        )
        .with_extra("existing_lead_id", existing_id.to_string()));
    }

    let owner_user_id = match &caller {
        Caller::User(u) => Some(u.user_id),
        Caller::Service(_) => None,
    };
    let id = Uuid::now_v7();
    let sql = format!(
        "INSERT INTO leads (id, tenant_id, contact_name, phone, stage, source, tags, value_estimate, \
            owner_user_id, call_id, appointment_id, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, 'new', $5, $6, $7, $8, $9, NULL, now(), now()) \
         RETURNING {LEAD_COLS}"
    );
    let insert = sqlx::query_as::<_, LeadRow>(&sql)
        .bind(id)
        .bind(tenant_id)
        .bind(&input.contact_name)
        .bind(&input.phone)
        .bind(input.source.as_str())
        .bind(&input.tags)
        .bind(input.value_estimate)
        .bind(owner_user_id)
        .bind(input.call_id)
        .fetch_one(&mut *tx)
        .await;
    let row = match insert {
        Ok(row) => row,
        Err(e) if db::is_unique_violation(&e) => {
            return Err(ApiError::conflict(
                "duplicate_phone",
                "سرنخ دیگری با همین شماره موبایل وجود دارد",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    let lead = lead_from_row(row)?;

    let diff = serde_json::json!({
        "stage": lead.stage.as_str(),
        "source": lead.source.as_str(),
        "phone": null_crm_shared::mask_phone(&lead.phone),
        "contact_name": lead.contact_name,
        "tags": lead.tags,
    });
    write_actor(
        &mut tx,
        tenant_id,
        actor,
        "lead.create",
        "lead",
        Some(lead.id),
        Some(diff),
    )
    .await?;
    emit(
        &mut tx,
        &state.hub,
        tenant_id,
        "lead.created",
        event_data(&[
            ("id", serde_json::json!(lead.id)),
            ("stage", serde_json::json!(lead.stage.as_str())),
            ("source", serde_json::json!(lead.source.as_str())),
        ]),
    )
    .await?;

    let value = serde_json::to_value(&lead)?;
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

pub async fn get_lead(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let lead_id = crate::routes::parse_uuid(&id, "id")?;
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let sql = format!("SELECT {LEAD_COLS} FROM leads WHERE id = $1");
    let row: Option<LeadRow> = sqlx::query_as(&sql)
        .bind(lead_id)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;
    let lead = lead_from_row(row.ok_or_else(|| ApiError::not_found("سرنخ یافت نشد"))?)?;
    crate::routes::ok(lead)
}

pub async fn update_lead(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    if !user.role.can_write() {
        return Err(ApiError::forbidden("نقش شما اجازه ویرایش سرنخ را ندارد"));
    }
    let lead_id = crate::routes::parse_uuid(&id, "id")?;
    let input: LeadUpdate = crate::routes::parse_json(&body)?;
    if let Some(name) = &input.contact_name {
        if name.chars().count() > 100 {
            return Err(ApiError::validation("نام مخاطب حداکثر ۱۰۰ کاراکتر است"));
        }
    }
    if let Some(tags) = &input.tags {
        if tags.len() > 10 {
            return Err(ApiError::validation("حداکثر ۱۰ برچسب مجاز است"));
        }
        if tags
            .iter()
            .any(|t| t.trim().is_empty() || t.chars().count() > 40)
        {
            return Err(ApiError::validation(
                "هر برچسب باید بین ۱ تا ۴۰ کاراکتر باشد",
            ));
        }
    }
    if let Some(v) = input.value_estimate {
        if v < 0 {
            return Err(ApiError::validation("ارزش تخمینی نمی‌تواند منفی باشد"));
        }
    }

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let select_sql = format!("SELECT {LEAD_COLS} FROM leads WHERE id = $1");
    let row: Option<LeadRow> = sqlx::query_as(&select_sql)
        .bind(lead_id)
        .fetch_optional(&mut *tx)
        .await?;
    let current = lead_from_row(row.ok_or_else(|| ApiError::not_found("سرنخ یافت نشد"))?)?;

    let new_contact_name = input.contact_name.clone().or(current.contact_name.clone());
    let new_tags = input.tags.clone().unwrap_or_else(|| current.tags.clone());
    let new_value = input.value_estimate.or(current.value_estimate);
    let new_owner = match input.owner_user_id {
        Some(v) => v,
        None => current.owner_user_id,
    };
    if let Some(owner_id) = new_owner {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
            .bind(owner_id)
            .fetch_one(&mut *tx)
            .await?;
        if !exists {
            return Err(ApiError::validation("کاربر مسئول انتخاب‌شده وجود ندارد"));
        }
    }

    let update_sql = format!(
        "UPDATE leads SET contact_name = $2, tags = $3, value_estimate = $4, owner_user_id = $5, \
            updated_at = now() WHERE id = $1 RETURNING {LEAD_COLS}"
    );
    let updated_row: LeadRow = sqlx::query_as(&update_sql)
        .bind(lead_id)
        .bind(&new_contact_name)
        .bind(&new_tags)
        .bind(new_value)
        .bind(new_owner)
        .fetch_one(&mut *tx)
        .await?;
    let updated = lead_from_row(updated_row)?;

    let diff = serde_json::json!({
        "contact_name": { "from": current.contact_name, "to": updated.contact_name },
        "tags": { "from": current.tags, "to": updated.tags },
        "value_estimate": { "from": current.value_estimate, "to": updated.value_estimate },
        "owner_user_id": { "from": current.owner_user_id, "to": updated.owner_user_id },
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "lead.update",
        "lead",
        Some(updated.id),
        Some(diff),
    )
    .await?;
    tx.commit().await?;
    crate::routes::ok(updated)
}

pub async fn move_lead_stage(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    if !user.role.can_write() {
        return Err(ApiError::forbidden("نقش شما اجازه جابه‌جایی سرنخ را ندارد"));
    }
    let lead_id = crate::routes::parse_uuid(&id, "id")?;
    #[derive(serde::Deserialize)]
    struct StageInput {
        stage: LeadStage,
    }
    let input: StageInput = crate::routes::parse_json(&body)?;

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let select_sql = format!("SELECT {LEAD_COLS} FROM leads WHERE id = $1");
    let row: Option<LeadRow> = sqlx::query_as(&select_sql)
        .bind(lead_id)
        .fetch_optional(&mut *tx)
        .await?;
    let current = lead_from_row(row.ok_or_else(|| ApiError::not_found("سرنخ یافت نشد"))?)?;
    if current.stage == input.stage {
        tx.commit().await?;
        return crate::routes::ok(current);
    }

    let update_sql = format!(
        "UPDATE leads SET stage = $2, updated_at = now() WHERE id = $1 RETURNING {LEAD_COLS}"
    );
    let updated_row: LeadRow = sqlx::query_as(&update_sql)
        .bind(lead_id)
        .bind(input.stage.as_str())
        .fetch_one(&mut *tx)
        .await?;
    let updated = lead_from_row(updated_row)?;

    let diff = serde_json::json!({
        "stage": { "from": current.stage.as_str(), "to": updated.stage.as_str() },
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "lead.stage_change",
        "lead",
        Some(updated.id),
        Some(diff),
    )
    .await?;
    emit(
        &mut tx,
        &state.hub,
        user.tenant_id,
        "lead.stage_changed",
        event_data(&[
            ("id", serde_json::json!(updated.id)),
            ("from", serde_json::json!(current.stage.as_str())),
            ("to", serde_json::json!(updated.stage.as_str())),
            ("stage", serde_json::json!(updated.stage.as_str())),
        ]),
    )
    .await?;
    tx.commit().await?;
    crate::routes::ok(updated)
}

pub async fn add_lead_note(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    if !user.role.can_write() {
        return Err(ApiError::forbidden("نقش شما اجازه ثبت یادداشت ندارد"));
    }
    let lead_id = crate::routes::parse_uuid(&id, "id")?;
    #[derive(serde::Deserialize)]
    struct NoteInput {
        body: String,
    }
    let input: NoteInput = crate::routes::parse_json(&body)?;
    let text = input.body.trim();
    if text.is_empty() || text.chars().count() > 2000 {
        return Err(ApiError::validation(
            "متن یادداشت باید بین ۱ تا ۲۰۰۰ کاراکتر باشد",
        ));
    }

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM leads WHERE id = $1)")
        .bind(lead_id)
        .fetch_one(&mut *tx)
        .await?;
    if !exists {
        return Err(ApiError::not_found("سرنخ یافت نشد"));
    }
    let note_id = Uuid::now_v7();
    let (_, _, _, created_at): (Uuid, String, Uuid, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO lead_notes (id, tenant_id, lead_id, author_user_id, body, created_at) \
         VALUES ($1, $2, $3, $4, $5, now()) \
         RETURNING id, body, author_user_id, created_at",
    )
    .bind(note_id)
    .bind(user.tenant_id)
    .bind(lead_id)
    .bind(user.user_id)
    .bind(text)
    .fetch_one(&mut *tx)
    .await?;
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "lead.note_added",
        "lead",
        Some(lead_id),
        Some(serde_json::json!({ "note_id": note_id })),
    )
    .await?;
    tx.commit().await?;
    crate::routes::created(Note {
        id: note_id,
        body: text.to_string(),
        author_user_id: user.user_id,
        created_at,
    })
}

pub async fn lead_timeline(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let lead_id = crate::routes::parse_uuid(&id, "id")?;
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let select_sql = format!("SELECT {LEAD_COLS} FROM leads WHERE id = $1");
    let row: Option<LeadRow> = sqlx::query_as(&select_sql)
        .bind(lead_id)
        .fetch_optional(&mut *tx)
        .await?;
    let lead = lead_from_row(row.ok_or_else(|| ApiError::not_found("سرنخ یافت نشد"))?)?;

    let mut items: Vec<TimelineItem> = Vec::new();

    // Notes
    let notes: Vec<(Uuid, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, body, created_at FROM lead_notes WHERE lead_id = $1 ORDER BY created_at DESC",
    )
    .bind(lead_id)
    .fetch_all(&mut *tx)
    .await?;
    for (note_id, body, at) in notes {
        items.push(TimelineItem {
            kind: "note".to_string(),
            at,
            title: body,
            ref_id: Some(note_id),
        });
    }

    // Stage changes (from audit log)
    let stage_changes: Vec<(Uuid, DateTime<Utc>, Option<serde_json::Value>)> = sqlx::query_as(
        "SELECT id, at, diff FROM audit_log \
         WHERE entity = 'lead' AND entity_id = $1 AND action = 'lead.stage_change' \
         ORDER BY at DESC, id DESC",
    )
    .bind(lead_id)
    .fetch_all(&mut *tx)
    .await?;
    for (audit_id, at, diff) in stage_changes {
        let from = diff
            .as_ref()
            .and_then(|d| d.pointer("/stage/from"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let to = diff
            .as_ref()
            .and_then(|d| d.pointer("/stage/to"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        items.push(TimelineItem {
            kind: "stage_change".to_string(),
            at,
            title: format!(
                "مرحله از «{}» به «{}» تغییر کرد",
                stage_fa(from),
                stage_fa(to)
            ),
            ref_id: Some(audit_id),
        });
    }

    // Calls linked to this lead
    let calls: Vec<(Uuid, DateTime<Utc>, String, Option<String>)> = sqlx::query_as(
        "SELECT id, started_at, outcome, summary FROM calls \
         WHERE id = $1 OR lead_id = $2 ORDER BY started_at DESC",
    )
    .bind(lead.call_id)
    .bind(lead_id)
    .fetch_all(&mut *tx)
    .await?;
    for (call_id, at, outcome, summary) in calls {
        items.push(TimelineItem {
            kind: "call".to_string(),
            at,
            title: summary.unwrap_or_else(|| format!("تماس با پیامد «{outcome}»")),
            ref_id: Some(call_id),
        });
    }

    // Linked appointment (+ identity completion)
    if let Some(appt_id) = lead.appointment_id {
        let appt: Option<(Uuid, DateTime<Utc>, String, Option<DateTime<Utc>>)> = sqlx::query_as(
            "SELECT id, lower(slot), status, identity_completed_at FROM appointments WHERE id = $1",
        )
        .bind(appt_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((aid, at, status, identity_completed_at)) = appt {
            let status_fa = match status.as_str() {
                "pending_identity" => "در انتظار تکمیل اطلاعات",
                "confirmed" => "تأییدشده",
                "completed" => "انجام‌شده",
                "cancelled" => "لغوشده",
                "no_show" => "عدم حضور",
                _ => "نامشخص",
            };
            items.push(TimelineItem {
                kind: "appointment".to_string(),
                at,
                title: format!("نوبت {status_fa}"),
                ref_id: Some(aid),
            });
            if let Some(done_at) = identity_completed_at {
                items.push(TimelineItem {
                    kind: "identity".to_string(),
                    at: done_at,
                    title: "هویت مشتری از طریق لینک پیامکی تکمیل شد".to_string(),
                    ref_id: Some(aid),
                });
            }
        }
    }

    tx.commit().await?;
    items.sort_by_key(|item| std::cmp::Reverse(item.at));
    crate::routes::ok(items)
}

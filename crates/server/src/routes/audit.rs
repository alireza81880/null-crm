//! Read-only audit log listing (owner/manager).

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::response::Response;
use chrono::{DateTime, Utc};
use null_crm_shared::dto::{AuditEntry, AuditPage};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::db;
use crate::error::ApiError;
use crate::state::AppState;

type AuditRow = (
    Uuid,
    DateTime<Utc>,
    String,
    Option<Uuid>,
    String,
    String,
    Option<Uuid>,
    Option<serde_json::Value>,
);

pub async fn list_audit(
    State(state): State<AppState>,
    user: AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    if !user.role.can_view_audit() {
        return Err(ApiError::forbidden(
            "فقط مالک یا مدیر می‌تواند ممیزی را ببیند",
        ));
    }
    let entity = params
        .get("entity")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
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
    let rows: Vec<AuditRow> = sqlx::query_as(
        "SELECT id, at, actor_type, actor_id, action, entity, entity_id, diff \
         FROM audit_log \
         WHERE tenant_id = $1 \
           AND ($2::text IS NULL OR entity = $2) \
           AND ($3::timestamptz IS NULL OR (at, id) < ($3, $4)) \
         ORDER BY at DESC, id DESC LIMIT $5",
    )
    .bind(user.tenant_id)
    .bind(&entity)
    .bind(cursor.map(|c| c.0))
    .bind(cursor.map(|c| c.1))
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    let mut data: Vec<AuditEntry> = rows
        .into_iter()
        .map(
            |(id, at, actor_type, actor_id, action, entity, entity_id, diff)| AuditEntry {
                id,
                at,
                actor_type,
                actor_id,
                action,
                entity,
                entity_id,
                diff,
            },
        )
        .collect();
    let has_more = data.len() as i64 > limit;
    if has_more {
        data.truncate(limit as usize);
    }
    let next_cursor = if has_more {
        data.last()
            .map(|e| null_crm_shared::encode_cursor(e.at, e.id))
    } else {
        None
    };
    crate::routes::ok(AuditPage { data, next_cursor })
}

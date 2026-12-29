//! Outgoing webhooks (owner only). The secret is shown exactly once, at creation.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use null_crm_shared::dto::{Role, Webhook, WebhookCreate, WEBHOOK_EVENTS};
use uuid::Uuid;

use crate::audit::write_actor;
use crate::auth::AuthUser;
use crate::crypto::random_hex;
use crate::db;
use crate::error::ApiError;
use crate::state::AppState;

fn require_owner(user: &AuthUser) -> Result<(), ApiError> {
    if user.role != Role::Owner {
        return Err(ApiError::forbidden(
            "فقط مالک کسب‌وکار می‌تواند وب‌هوک‌ها را مدیریت کند",
        ));
    }
    Ok(())
}

pub async fn list_webhooks(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, ApiError> {
    require_owner(&user)?;
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let rows: Vec<(Uuid, String, Vec<String>, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, url, events, active, created_at FROM webhooks ORDER BY created_at, id",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let list: Vec<Webhook> = rows
        .into_iter()
        .map(|(id, url, events, active, created_at)| Webhook {
            id,
            url,
            events,
            active,
            secret: None,
            created_at,
        })
        .collect();
    crate::routes::ok(list)
}

pub async fn create_webhook(
    State(state): State<AppState>,
    user: AuthUser,
    body: Bytes,
) -> Result<Response, ApiError> {
    require_owner(&user)?;
    let input: WebhookCreate = crate::routes::parse_json(&body)?;
    let url = reqwest::Url::parse(input.url.trim())
        .map_err(|_| ApiError::validation("آدرس وب‌هوک باید یک URL معتبر باشد"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(ApiError::validation(
            "آدرس وب‌هوک باید با http یا https شروع شود",
        ));
    }
    if input.url.chars().count() > 2000 {
        return Err(ApiError::validation("آدرس وب‌هوک حداکثر ۲۰۰۰ کاراکتر است"));
    }
    if input.events.is_empty() {
        return Err(ApiError::validation(
            "حداقل یک رویداد برای وب‌هوک انتخاب کنید",
        ));
    }
    let mut events: Vec<String> = Vec::new();
    for ev in &input.events {
        if !WEBHOOK_EVENTS.contains(&ev.as_str()) {
            return Err(ApiError::validation(format!(
                "رویداد «{ev}» پشتیبانی نمی‌شود"
            )));
        }
        if !events.contains(ev) {
            events.push(ev.clone());
        }
    }

    let secret = random_hex(32);
    let secret_enc = state.cipher.encrypt_str(&secret);
    let id = Uuid::now_v7();

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let row: (Uuid, String, Vec<String>, bool, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO webhooks (id, tenant_id, url, events, secret_enc, active, created_at) \
         VALUES ($1, $2, $3, $4, $5, true, now()) \
         RETURNING id, url, events, active, created_at",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(url.as_str())
    .bind(&events)
    .bind(&secret_enc)
    .fetch_one(&mut *tx)
    .await?;

    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "webhook.create",
        "webhook",
        Some(id),
        Some(serde_json::json!({ "url": row.1, "events": row.2 })),
    )
    .await?;
    tx.commit().await?;

    crate::routes::created(Webhook {
        id: row.0,
        url: row.1,
        events: row.2,
        active: row.3,
        secret: Some(secret),
        created_at: row.4,
    })
}

pub async fn delete_webhook(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    require_owner(&user)?;
    let webhook_id = crate::routes::parse_uuid(&id, "id")?;
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let affected = sqlx::query("UPDATE webhooks SET active = false WHERE id = $1")
        .bind(webhook_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(ApiError::not_found("وب‌هوک یافت نشد"));
    }
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "webhook.delete",
        "webhook",
        Some(webhook_id),
        Some(serde_json::json!({ "active": { "from": true, "to": false } })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

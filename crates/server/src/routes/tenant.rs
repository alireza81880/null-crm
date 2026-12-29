//! Tenant info/settings routes.

use axum::body::Bytes;
use axum::extract::State;
use axum::response::Response;
use chrono::{DateTime, Utc};
use null_crm_shared::dto::{Tenant, TenantSettings, TenantUpdate};
use uuid::Uuid;

use crate::audit::write_actor;
use crate::auth::AuthUser;
use crate::db;
use crate::error::ApiError;
use crate::state::AppState;

type TenantRow = (
    Uuid,
    String,
    String,
    String,
    String,
    serde_json::Value,
    DateTime<Utc>,
);

fn row_to_tenant(row: TenantRow) -> Result<Tenant, ApiError> {
    let (id, name, slug, vertical, timezone, settings, created_at) = row;
    let settings: TenantSettings = serde_json::from_value(settings).unwrap_or_default();
    Ok(Tenant {
        id,
        name,
        slug,
        vertical,
        timezone,
        settings,
        created_at,
    })
}

async fn load_tenant(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
) -> Result<Tenant, ApiError> {
    let row: Option<TenantRow> = sqlx::query_as(
        "SELECT id, name, slug, vertical, timezone, settings, created_at \
         FROM tenants WHERE id = $1",
    )
    .bind(tenant_id)
    .fetch_optional(&mut **tx)
    .await?;
    let row = row.ok_or_else(|| ApiError::not_found("کسب‌وکار یافت نشد"))?;
    row_to_tenant(row)
}

pub async fn get_tenant(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, ApiError> {
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let tenant = load_tenant(&mut tx, user.tenant_id).await?;
    tx.commit().await?;
    crate::routes::ok(tenant)
}

pub async fn update_tenant(
    State(state): State<AppState>,
    user: AuthUser,
    body: Bytes,
) -> Result<Response, ApiError> {
    if !user.role.can_manage_tenant() {
        return Err(ApiError::forbidden(
            "فقط مالک کسب‌وکار می‌تواند تنظیمات را تغییر دهد",
        ));
    }
    let input: TenantUpdate = crate::routes::parse_json(&body)?;
    if let Some(name) = &input.name {
        let len = name.trim().chars().count();
        if !(1..=120).contains(&len) {
            return Err(ApiError::validation(
                "نام کسب‌وکار باید بین ۱ تا ۱۲۰ کاراکتر باشد",
            ));
        }
    }
    if let Some(patch) = &input.settings {
        if let Some(hours) = patch.reminder_hours_before {
            if !(1..=72).contains(&hours) {
                return Err(ApiError::validation(
                    "ساعت یادآور باید بین ۱ تا ۷۲ ساعت باشد",
                ));
            }
        }
        if let Some(sender) = &patch.sms_sender {
            if sender.trim().chars().count() > 32 {
                return Err(ApiError::validation(
                    "نام فرستنده پیامک حداکثر ۳۲ کاراکتر است",
                ));
            }
        }
    }

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let current = load_tenant(&mut tx, user.tenant_id).await?;
    let mut new_name = current.name.clone();
    let mut new_settings = current.settings.clone();
    if let Some(name) = &input.name {
        new_name = name.trim().to_string();
    }
    if let Some(patch) = &input.settings {
        if let Some(sender) = &patch.sms_sender {
            let trimmed = sender.trim();
            new_settings.sms_sender = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            };
        }
        if let Some(hours) = patch.reminder_hours_before {
            new_settings.reminder_hours_before = hours;
        }
    }
    let settings_json = serde_json::to_value(&new_settings)?;
    let row: TenantRow = sqlx::query_as(
        "UPDATE tenants SET name = $2, settings = $3 WHERE id = $1 \
         RETURNING id, name, slug, vertical, timezone, settings, created_at",
    )
    .bind(user.tenant_id)
    .bind(&new_name)
    .bind(&settings_json)
    .fetch_one(&mut *tx)
    .await?;
    let updated = row_to_tenant(row)?;

    let diff = serde_json::json!({
        "name": { "from": current.name, "to": updated.name },
        "settings": { "from": current.settings, "to": updated.settings },
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "tenant.update",
        "tenant",
        Some(user.tenant_id),
        Some(diff),
    )
    .await?;
    tx.commit().await?;
    crate::routes::ok(updated)
}

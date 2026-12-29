//! Catalog: services, resources and weekly business hours.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use chrono::NaiveTime;
use null_crm_shared::dto::{
    BusinessHour, Resource, ResourceCreate, Role, Service, ServiceCreate, SERVICE_DURATIONS,
};
use uuid::Uuid;

use crate::audit::write_actor;
use crate::auth::AuthUser;
use crate::availability::parse_hhmm;
use crate::db;
use crate::error::ApiError;
use crate::state::AppState;

fn can_manage_catalog(role: Role) -> bool {
    matches!(role, Role::Owner | Role::Manager)
}

fn require_catalog_role(user: &AuthUser) -> Result<(), ApiError> {
    if !can_manage_catalog(user.role) {
        return Err(ApiError::forbidden(
            "فقط مالک یا مدیر می‌تواند خدمات و منابع را مدیریت کند",
        ));
    }
    Ok(())
}

fn validate_service(name: &str, duration_min: i32, buffer_min: i32) -> Result<String, ApiError> {
    let name = name.trim();
    if !(2..=80).contains(&name.chars().count()) {
        return Err(ApiError::validation(
            "نام خدمت باید بین ۲ تا ۸۰ کاراکتر باشد",
        ));
    }
    if !SERVICE_DURATIONS.contains(&duration_min) {
        return Err(ApiError::validation(
            "مدت خدمت باید یکی از ۱۵، ۲۰، ۳۰، ۴۵ یا ۶۰ دقیقه باشد",
        ));
    }
    if !(0..=30).contains(&buffer_min) {
        return Err(ApiError::validation(
            "بافر خدمت باید بین ۰ تا ۳۰ دقیقه باشد",
        ));
    }
    Ok(name.to_string())
}

// ---------------------------------------------------------------------------
// Services
// ---------------------------------------------------------------------------

pub async fn list_services(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, ApiError> {
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let rows: Vec<(Uuid, String, i32, i32, bool)> = sqlx::query_as(
        "SELECT id, name, duration_min, buffer_min, active FROM services \
         ORDER BY active DESC, created_at, id",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let services: Vec<Service> = rows
        .into_iter()
        .map(|(id, name, duration_min, buffer_min, active)| Service {
            id,
            name,
            duration_min,
            buffer_min,
            active,
        })
        .collect();
    crate::routes::ok(services)
}

pub async fn create_service(
    State(state): State<AppState>,
    user: AuthUser,
    body: Bytes,
) -> Result<Response, ApiError> {
    require_catalog_role(&user)?;
    let input: ServiceCreate = crate::routes::parse_json(&body)?;
    let name = validate_service(&input.name, input.duration_min, input.buffer_min)?;
    let id = Uuid::now_v7();

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let row: (Uuid, String, i32, i32, bool) = sqlx::query_as(
        "INSERT INTO services (id, tenant_id, name, duration_min, buffer_min, active, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, now()) \
         RETURNING id, name, duration_min, buffer_min, active",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(&name)
    .bind(input.duration_min)
    .bind(input.buffer_min)
    .bind(input.active)
    .fetch_one(&mut *tx)
    .await?;
    let created = Service {
        id: row.0,
        name: row.1,
        duration_min: row.2,
        buffer_min: row.3,
        active: row.4,
    };
    let diff = serde_json::json!({
        "name": created.name,
        "duration_min": created.duration_min,
        "buffer_min": created.buffer_min,
        "active": created.active,
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "service.create",
        "service",
        Some(created.id),
        Some(diff),
    )
    .await?;
    tx.commit().await?;
    crate::routes::created(created)
}

#[derive(serde::Deserialize)]
struct ServicePatch {
    name: String,
    duration_min: i32,
    #[serde(default)]
    buffer_min: Option<i32>,
    #[serde(default)]
    active: Option<bool>,
}

pub async fn update_service(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    require_catalog_role(&user)?;
    let service_id = crate::routes::parse_uuid(&id, "id")?;
    let input: ServicePatch = crate::routes::parse_json(&body)?;

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let current: Option<(Uuid, String, i32, i32, bool)> = sqlx::query_as(
        "SELECT id, name, duration_min, buffer_min, active FROM services WHERE id = $1",
    )
    .bind(service_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (_, cur_name, cur_duration, cur_buffer, cur_active) =
        current.ok_or_else(|| ApiError::not_found("خدمت یافت نشد"))?;

    let buffer_min = input.buffer_min.unwrap_or(cur_buffer);
    let active = input.active.unwrap_or(cur_active);
    let name = validate_service(&input.name, input.duration_min, buffer_min)?;

    let row: (Uuid, String, i32, i32, bool) = sqlx::query_as(
        "UPDATE services SET name = $2, duration_min = $3, buffer_min = $4, active = $5 \
         WHERE id = $1 RETURNING id, name, duration_min, buffer_min, active",
    )
    .bind(service_id)
    .bind(&name)
    .bind(input.duration_min)
    .bind(buffer_min)
    .bind(active)
    .fetch_one(&mut *tx)
    .await?;
    let updated = Service {
        id: row.0,
        name: row.1,
        duration_min: row.2,
        buffer_min: row.3,
        active: row.4,
    };
    let diff = serde_json::json!({
        "name": { "from": cur_name, "to": updated.name },
        "duration_min": { "from": cur_duration, "to": updated.duration_min },
        "buffer_min": { "from": cur_buffer, "to": updated.buffer_min },
        "active": { "from": cur_active, "to": updated.active },
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "service.update",
        "service",
        Some(updated.id),
        Some(diff),
    )
    .await?;
    tx.commit().await?;
    crate::routes::ok(updated)
}

pub async fn deactivate_service(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    require_catalog_role(&user)?;
    let service_id = crate::routes::parse_uuid(&id, "id")?;
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let affected = sqlx::query("UPDATE services SET active = false WHERE id = $1")
        .bind(service_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(ApiError::not_found("خدمت یافت نشد"));
    }
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "service.deactivate",
        "service",
        Some(service_id),
        Some(serde_json::json!({ "active": { "from": true, "to": false } })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ---------------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------------

type ResourceRow = (Uuid, String, String, Vec<Uuid>);

fn validate_resource(name: &str, kind: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ApiError::validation(
            "نام منبع باید بین ۱ تا ۸۰ کاراکتر باشد",
        ));
    }
    if !matches!(kind, "person" | "room") {
        return Err(ApiError::validation("نوع منبع باید person یا room باشد"));
    }
    Ok(name.to_string())
}

async fn ensure_services_exist(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    service_ids: &[Uuid],
) -> Result<(), ApiError> {
    let unique: Vec<Uuid> = {
        let mut v = service_ids.to_vec();
        v.sort();
        v.dedup();
        v
    };
    if unique.is_empty() {
        return Ok(());
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM services WHERE id = ANY($1)")
        .bind(&unique)
        .fetch_one(&mut **tx)
        .await?;
    if count != unique.len() as i64 {
        return Err(ApiError::validation("یک یا چند خدمت انتخاب‌شده وجود ندارد"));
    }
    Ok(())
}

fn dedupe(ids: &[Uuid]) -> Vec<Uuid> {
    let mut v = ids.to_vec();
    v.sort();
    v.dedup();
    v
}

pub async fn list_resources(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, ApiError> {
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let rows: Vec<ResourceRow> =
        sqlx::query_as("SELECT id, name, kind, service_ids FROM resources ORDER BY created_at, id")
            .fetch_all(&mut *tx)
            .await?;
    tx.commit().await?;
    let resources: Vec<Resource> = rows
        .into_iter()
        .map(|(id, name, kind, service_ids)| Resource {
            id,
            name,
            kind,
            service_ids,
        })
        .collect();
    crate::routes::ok(resources)
}

pub async fn create_resource(
    State(state): State<AppState>,
    user: AuthUser,
    body: Bytes,
) -> Result<Response, ApiError> {
    require_catalog_role(&user)?;
    let input: ResourceCreate = crate::routes::parse_json(&body)?;
    let name = validate_resource(&input.name, &input.kind)?;
    let service_ids = dedupe(&input.service_ids);
    let id = Uuid::now_v7();

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    ensure_services_exist(&mut tx, &service_ids).await?;
    let row: ResourceRow = sqlx::query_as(
        "INSERT INTO resources (id, tenant_id, name, kind, service_ids, created_at) \
         VALUES ($1, $2, $3, $4, $5, now()) RETURNING id, name, kind, service_ids",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(&name)
    .bind(&input.kind)
    .bind(&service_ids)
    .fetch_one(&mut *tx)
    .await?;
    let created = Resource {
        id: row.0,
        name: row.1,
        kind: row.2,
        service_ids: row.3,
    };
    let diff = serde_json::json!({
        "name": created.name,
        "kind": created.kind,
        "service_ids": created.service_ids,
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "resource.create",
        "resource",
        Some(created.id),
        Some(diff),
    )
    .await?;
    tx.commit().await?;
    crate::routes::created(created)
}

pub async fn update_resource(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    require_catalog_role(&user)?;
    let resource_id = crate::routes::parse_uuid(&id, "id")?;
    let input: ResourceCreate = crate::routes::parse_json(&body)?;
    let name = validate_resource(&input.name, &input.kind)?;
    let service_ids = dedupe(&input.service_ids);

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let current: Option<ResourceRow> =
        sqlx::query_as("SELECT id, name, kind, service_ids FROM resources WHERE id = $1")
            .bind(resource_id)
            .fetch_optional(&mut *tx)
            .await?;
    let current = current.ok_or_else(|| ApiError::not_found("منبع یافت نشد"))?;
    ensure_services_exist(&mut tx, &service_ids).await?;

    let row: ResourceRow = sqlx::query_as(
        "UPDATE resources SET name = $2, kind = $3, service_ids = $4 WHERE id = $1 \
         RETURNING id, name, kind, service_ids",
    )
    .bind(resource_id)
    .bind(&name)
    .bind(&input.kind)
    .bind(&service_ids)
    .fetch_one(&mut *tx)
    .await?;
    let updated = Resource {
        id: row.0,
        name: row.1,
        kind: row.2,
        service_ids: row.3,
    };
    let diff = serde_json::json!({
        "name": { "from": current.1, "to": updated.name },
        "kind": { "from": current.2, "to": updated.kind },
        "service_ids": { "from": current.3, "to": updated.service_ids },
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "resource.update",
        "resource",
        Some(updated.id),
        Some(diff),
    )
    .await?;
    tx.commit().await?;
    crate::routes::ok(updated)
}

// ---------------------------------------------------------------------------
// Business hours
// ---------------------------------------------------------------------------

/// GET /resources/{id}/hours — convenience read used by the settings UI.
pub async fn get_business_hours(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let resource_id = crate::routes::parse_uuid(&id, "id")?;
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM resources WHERE id = $1)")
        .bind(resource_id)
        .fetch_one(&mut *tx)
        .await?;
    if !exists {
        return Err(ApiError::not_found("منبع یافت نشد"));
    }
    let rows: Vec<(i16, NaiveTime, NaiveTime, bool)> = sqlx::query_as(
        "SELECT weekday, start_local, end_local, is_closed FROM business_hours \
         WHERE resource_id = $1 ORDER BY weekday, start_local, end_local",
    )
    .bind(resource_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let result: Vec<BusinessHour> = rows
        .into_iter()
        .map(|(weekday, start, end, is_closed)| BusinessHour {
            weekday: i32::from(weekday),
            start_local: start.format("%H:%M").to_string(),
            end_local: end.format("%H:%M").to_string(),
            is_closed,
        })
        .collect();
    crate::routes::ok(result)
}

pub async fn set_business_hours(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    require_catalog_role(&user)?;
    let resource_id = crate::routes::parse_uuid(&id, "id")?;
    let input: Vec<BusinessHour> = crate::routes::parse_json(&body)?;
    if input.len() > 21 {
        return Err(ApiError::validation("حداکثر ۲۱ بازه ساعتی مجاز است"));
    }

    let mut parsed: Vec<(i16, NaiveTime, NaiveTime, bool)> = Vec::with_capacity(input.len());
    for item in &input {
        if !(0..=6).contains(&item.weekday) {
            return Err(ApiError::validation(
                "شماره روز هفته باید بین ۰ (شنبه) تا ۶ (جمعه) باشد",
            ));
        }
        let start = parse_hhmm(&item.start_local)
            .ok_or_else(|| ApiError::validation("ساعت شروع باید به قالب HH:MM باشد"))?;
        let end = parse_hhmm(&item.end_local)
            .ok_or_else(|| ApiError::validation("ساعت پایان باید به قالب HH:MM باشد"))?;
        if end <= start {
            return Err(ApiError::validation(
                "ساعت پایان باید بعد از ساعت شروع باشد",
            ));
        }
        parsed.push((item.weekday as i16, start, end, item.is_closed));
    }

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM resources WHERE id = $1)")
        .bind(resource_id)
        .fetch_one(&mut *tx)
        .await?;
    if !exists {
        return Err(ApiError::not_found("منبع یافت نشد"));
    }
    let before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM business_hours WHERE resource_id = $1")
            .bind(resource_id)
            .fetch_one(&mut *tx)
            .await?;
    sqlx::query("DELETE FROM business_hours WHERE resource_id = $1")
        .bind(resource_id)
        .execute(&mut *tx)
        .await?;
    for (weekday, start, end, is_closed) in &parsed {
        sqlx::query(
            "INSERT INTO business_hours (id, tenant_id, resource_id, weekday, start_local, end_local, is_closed) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(Uuid::now_v7())
        .bind(user.tenant_id)
        .bind(resource_id)
        .bind(weekday)
        .bind(start)
        .bind(end)
        .bind(is_closed)
        .execute(&mut *tx)
        .await?;
    }

    let rows: Vec<(i16, NaiveTime, NaiveTime, bool)> = sqlx::query_as(
        "SELECT weekday, start_local, end_local, is_closed FROM business_hours \
         WHERE resource_id = $1 ORDER BY weekday, start_local, end_local",
    )
    .bind(resource_id)
    .fetch_all(&mut *tx)
    .await?;
    let result: Vec<BusinessHour> = rows
        .into_iter()
        .map(|(weekday, start, end, is_closed)| BusinessHour {
            weekday: i32::from(weekday),
            start_local: start.format("%H:%M").to_string(),
            end_local: end.format("%H:%M").to_string(),
            is_closed,
        })
        .collect();

    let diff = serde_json::json!({
        "count": { "from": before, "to": result.len() },
        "hours": result,
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "resource.hours_update",
        "resource",
        Some(resource_id),
        Some(diff),
    )
    .await?;
    tx.commit().await?;
    crate::routes::ok(result)
}

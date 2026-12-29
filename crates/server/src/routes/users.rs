//! Staff user management (owner/manager).

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::Response;
use chrono::{DateTime, Utc};
use null_crm_shared::dto::{Role, User, UserCreate};
use null_crm_shared::{is_valid_phone, mask_phone};
use uuid::Uuid;

use crate::audit::write_actor;
use crate::auth::AuthUser;
use crate::db;
use crate::error::ApiError;
use crate::password::hash_password;
use crate::state::AppState;

type UserRow = (Uuid, Uuid, String, String, String, bool, DateTime<Utc>);

fn row_to_user(row: UserRow) -> Result<User, ApiError> {
    let (id, tenant_id, full_name, phone, role_raw, active, created_at) = row;
    let role = Role::parse(&role_raw).ok_or_else(|| ApiError::internal("invalid stored role"))?;
    Ok(User {
        id,
        tenant_id,
        full_name,
        phone,
        role,
        active,
        created_at,
    })
}

pub async fn list_users(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Response, ApiError> {
    if !user.role.can_manage_users() {
        return Err(ApiError::forbidden(
            "فقط مالک یا مدیر می‌تواند کارکنان را ببیند",
        ));
    }
    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let rows: Vec<UserRow> = sqlx::query_as(
        "SELECT id, tenant_id, full_name, phone, role, active, created_at \
         FROM users ORDER BY created_at, id",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let users = rows
        .into_iter()
        .map(row_to_user)
        .collect::<Result<Vec<_>, _>>()?;
    crate::routes::ok(users)
}

pub async fn create_user(
    State(state): State<AppState>,
    user: AuthUser,
    body: Bytes,
) -> Result<Response, ApiError> {
    if !user.role.can_manage_users() {
        return Err(ApiError::forbidden("فقط مالک یا مدیر می‌تواند کاربر بسازد"));
    }
    let input: UserCreate = crate::routes::parse_json(&body)?;
    let name = input.full_name.trim();
    if !(2..=100).contains(&name.chars().count()) {
        return Err(ApiError::validation(
            "نام و نام خانوادگی باید بین ۲ تا ۱۰۰ کاراکتر باشد",
        ));
    }
    if !is_valid_phone(&input.phone) {
        return Err(ApiError::validation(
            "شماره موبایل باید ۱۱ رقم و با ۰۹ شروع شود",
        ));
    }
    if input.password.chars().count() < 8 || input.password.chars().count() > 128 {
        return Err(ApiError::validation(
            "رمز عبور باید بین ۸ تا ۱۲۸ کاراکتر باشد",
        ));
    }
    if user.role == Role::Manager && matches!(input.role, Role::Owner) {
        return Err(ApiError::forbidden("مدیر نمی‌تواند کاربر با نقش مالک بسازد"));
    }

    let password_hash = hash_password(&input.password).map_err(ApiError::internal)?;
    let id = Uuid::now_v7();

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE phone = $1)")
        .bind(&input.phone)
        .fetch_one(&mut *tx)
        .await?;
    if exists {
        return Err(ApiError::conflict(
            "duplicate_phone",
            "کاربری با این شماره موبایل از قبل وجود دارد",
        ));
    }
    let insert = sqlx::query_as::<_, UserRow>(
        "INSERT INTO users (id, tenant_id, full_name, phone, password_hash, role, active, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, true, now()) \
         RETURNING id, tenant_id, full_name, phone, role, active, created_at",
    )
    .bind(id)
    .bind(user.tenant_id)
    .bind(name)
    .bind(&input.phone)
    .bind(&password_hash)
    .bind(input.role.as_str())
    .fetch_one(&mut *tx)
    .await;

    let row = match insert {
        Ok(row) => row,
        Err(e) if db::is_unique_violation(&e) => {
            return Err(ApiError::conflict(
                "duplicate_phone",
                "کاربری با این شماره موبایل از قبل وجود دارد",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    let created = row_to_user(row)?;
    let diff = serde_json::json!({
        "full_name": created.full_name,
        "phone": mask_phone(&created.phone),
        "role": created.role.as_str(),
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "user.create",
        "user",
        Some(created.id),
        Some(diff),
    )
    .await?;
    tx.commit().await?;
    crate::routes::created(created)
}

pub async fn update_role(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, ApiError> {
    if user.role != Role::Owner {
        return Err(ApiError::forbidden(
            "فقط مالک کسب‌وکار می‌تواند نقش کاربران را تغییر دهد",
        ));
    }
    let target_id = crate::routes::parse_uuid(&id, "id")?;
    #[derive(serde::Deserialize)]
    struct RoleInput {
        role: Role,
    }
    let input: RoleInput = crate::routes::parse_json(&body)?;

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;
    let row: Option<UserRow> = sqlx::query_as(
        "SELECT id, tenant_id, full_name, phone, role, active, created_at FROM users WHERE id = $1",
    )
    .bind(target_id)
    .fetch_optional(&mut *tx)
    .await?;
    let current = row.ok_or_else(|| ApiError::not_found("کاربر یافت نشد"))?;
    let current_role =
        Role::parse(&current.4).ok_or_else(|| ApiError::internal("invalid stored role"))?;

    if current_role == Role::Owner && input.role != Role::Owner {
        let owner_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM users WHERE role = 'owner' AND active = true")
                .fetch_one(&mut *tx)
                .await?;
        if owner_count <= 1 {
            return Err(ApiError::validation(
                "آخرین مالک کسب‌وکار قابل تغییر نقش نیست",
            ));
        }
    }

    let updated_row: UserRow = sqlx::query_as(
        "UPDATE users SET role = $2 WHERE id = $1 \
         RETURNING id, tenant_id, full_name, phone, role, active, created_at",
    )
    .bind(target_id)
    .bind(input.role.as_str())
    .fetch_one(&mut *tx)
    .await?;
    let updated = row_to_user(updated_row)?;

    let diff = serde_json::json!({
        "role": { "from": current_role.as_str(), "to": updated.role.as_str() },
    });
    write_actor(
        &mut tx,
        user.tenant_id,
        user.actor(),
        "user.role_change",
        "user",
        Some(updated.id),
        Some(diff),
    )
    .await?;
    tx.commit().await?;
    crate::routes::ok(updated)
}

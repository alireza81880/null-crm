//! Append-only audit log writer.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

#[derive(Debug, Clone, Copy)]
pub struct Actor {
    pub actor_type: &'static str,
    pub actor_id: Option<Uuid>,
}

impl Actor {
    pub fn user(id: Uuid) -> Self {
        Self {
            actor_type: "user",
            actor_id: Some(id),
        }
    }

    pub fn service(id: Uuid) -> Self {
        Self {
            actor_type: "service",
            actor_id: Some(id),
        }
    }

    pub fn system() -> Self {
        Self {
            actor_type: "system",
            actor_id: None,
        }
    }
}

/// Insert an audit row using the transaction's tenant context.
#[allow(clippy::too_many_arguments)]
pub async fn write_actor(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: Uuid,
    actor: Actor,
    action: &str,
    entity: &str,
    entity_id: Option<Uuid>,
    diff: Option<serde_json::Value>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO audit_log (id, tenant_id, at, actor_type, actor_id, action, entity, entity_id, diff) \
         VALUES ($1, $2, now(), $3, $4, $5, $6, $7, $8)",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(actor.actor_type)
    .bind(actor.actor_id)
    .bind(action)
    .bind(entity)
    .bind(entity_id)
    .bind(diff)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

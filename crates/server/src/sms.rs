//! SMS outbox + console adapter (demo mode prints the link; real provider in pilot).

use null_crm_shared::mask_phone;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Queue an SMS in the outbox. In this build the console adapter marks it sent immediately
/// and logs a masked phone number plus the message body (the demo link).
pub async fn enqueue_sms(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: Uuid,
    phone: &str,
    body: &str,
    kind: &str,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sms_outbox (id, tenant_id, phone, body, kind, status, created_at, sent_at) \
         VALUES ($1, $2, $3, $4, $5, 'sent', now(), now())",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(phone)
    .bind(body)
    .bind(kind)
    .execute(&mut **tx)
    .await?;
    tracing::info!(
        target: "sms",
        sms_id = %id,
        kind = %kind,
        phone = %mask_phone(phone),
        body = %body,
        "SMS queued (console adapter)"
    );
    Ok(id)
}

//! Live events: per-tenant broadcast hub (SSE) + webhook job enqueueing.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use null_crm_shared::dto::EventEnvelope;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use tokio::sync::broadcast;
use uuid::Uuid;

const CHANNEL_CAPACITY: usize = 256;

#[derive(Clone, Default)]
pub struct EventHub {
    channels: Arc<Mutex<HashMap<Uuid, broadcast::Sender<EventEnvelope>>>>,
}

impl EventHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn subscribe(&self, tenant_id: Uuid) -> broadcast::Receiver<EventEnvelope> {
        let mut map = self.channels.lock().unwrap_or_else(|e| e.into_inner());
        let tx = map
            .entry(tenant_id)
            .or_insert_with(|| broadcast::channel(CHANNEL_CAPACITY).0);
        tx.subscribe()
    }

    pub fn publish(&self, tenant_id: Uuid, envelope: EventEnvelope) {
        let map = self.channels.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = map.get(&tenant_id) {
            let _ = tx.send(envelope);
        }
    }
}

/// Minimal, PII-free event factories.
pub fn event_data(pairs: &[(&str, Value)]) -> Value {
    let mut map = serde_json::Map::new();
    for (k, v) in pairs {
        map.insert((*k).to_string(), v.clone());
    }
    Value::Object(map)
}

/// Publish an event to SSE subscribers and enqueue webhook delivery jobs
/// for every active webhook subscribed to it (same DB transaction as the change).
pub async fn emit(
    tx: &mut Transaction<'_, Postgres>,
    hub: &EventHub,
    tenant_id: Uuid,
    event: &str,
    data: Value,
) -> Result<(), sqlx::Error> {
    let at = Utc::now();
    hub.publish(
        tenant_id,
        EventEnvelope {
            event: event.to_string(),
            at,
            data: data.clone(),
        },
    );

    let hooks: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM webhooks WHERE tenant_id = $1 AND active AND $2 = ANY(events) ORDER BY created_at",
    )
    .bind(tenant_id)
    .bind(event)
    .fetch_all(&mut **tx)
    .await?;

    for (hook_id,) in hooks {
        let payload = serde_json::json!({
            "webhook_id": hook_id,
            "event": event,
            "at": at,
            "data": data,
        });
        sqlx::query(
            "INSERT INTO jobs (id, tenant_id, kind, payload, run_at, status, attempts, created_at, updated_at) \
             VALUES ($1, $2, 'webhook_delivery', $3, now(), 'pending', 0, now(), now())",
        )
        .bind(Uuid::now_v7())
        .bind(tenant_id)
        .bind(payload)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Format event time as RFC3339 UTC for job payloads.
pub fn now_utc() -> DateTime<Utc> {
    Utc::now()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hub_isolates_tenants() {
        let hub = EventHub::new();
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let mut rx_a = hub.subscribe(a);
        let mut rx_b = hub.subscribe(b);
        hub.publish(
            a,
            EventEnvelope {
                event: "lead.created".into(),
                at: Utc::now(),
                data: serde_json::json!({"id": "x"}),
            },
        );
        let received = rx_a.recv().await.unwrap();
        assert_eq!(received.event, "lead.created");
        assert!(rx_b.try_recv().is_err());
    }
}

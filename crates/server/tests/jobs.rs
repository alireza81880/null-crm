//! Background jobs: reminder SMS, cleanup, inactive webhook.

mod common;

use chrono::{Duration, Utc};
use common::{seed_catalog, TestApp};
use null_crm_server::jobs;
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn reminder_job_sends_once_for_confirmed_appointments() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-rem", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;

    // confirmed appointment 24h + 5min ahead (inside the 10-minute reminder window)
    let start = Utc::now() + Duration::hours(24) + Duration::minutes(5);
    let appt_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO appointments (id, tenant_id, service_id, resource_id, customer_phone, slot, status, source, version, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, '09151110031', tstzrange($5, $6, '[)'), 'confirmed', 'staff', 1, now(), now())",
    )
    .bind(appt_id)
    .bind(t.tenant_id)
    .bind(cat.checkup)
    .bind(cat.dr)
    .bind(start)
    .bind(start + Duration::minutes(20))
    .execute(&app.db)
    .await
    .unwrap();

    // pending_identity and cancelled appointments are ignored
    let pending_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO appointments (id, tenant_id, service_id, resource_id, customer_phone, slot, status, source, version, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, '09151110032', tstzrange($5, $6, '[)'), 'pending_identity', 'voice_agent', 1, now(), now())",
    )
    .bind(pending_id)
    .bind(t.tenant_id)
    .bind(cat.checkup)
    .bind(cat.dr)
    .bind(start + Duration::minutes(30))
    .bind(start + Duration::minutes(50))
    .execute(&app.db)
    .await
    .unwrap();

    let sent = jobs::run_reminders(&app.state).await.unwrap();
    assert_eq!(sent, 1);

    let (kind, body, phone): (String, String, String) =
        sqlx::query_as("SELECT kind, body, phone FROM sms_outbox ORDER BY created_at DESC LIMIT 1")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(kind, "reminder");
    assert_eq!(phone, "09151110031");
    assert!(body.contains("یادآوری"), "body: {body}");

    let reminder_sent_at: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT reminder_sent_at FROM appointments WHERE id = $1")
            .bind(appt_id)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert!(reminder_sent_at.is_some());

    // second run does not send again
    let sent = jobs::run_reminders(&app.state).await.unwrap();
    assert_eq!(sent, 0);

    // tenant reminder_hours_before setting is respected (12h)
    let _ = t.owner;
    let start = Utc::now() + Duration::hours(12) + Duration::minutes(5);
    let id2 = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO appointments (id, tenant_id, service_id, resource_id, customer_phone, slot, status, source, version, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, '09151110033', tstzrange($5, $6, '[)'), 'confirmed', 'staff', 1, now(), now())",
    )
    .bind(id2)
    .bind(t.tenant_id)
    .bind(cat.checkup)
    .bind(cat.dr)
    .bind(start)
    .bind(start + Duration::minutes(20))
    .execute(&app.db)
    .await
    .unwrap();
    // default is 24h → 12h appointment not due yet
    assert_eq!(jobs::run_reminders(&app.state).await.unwrap(), 0);
    sqlx::query("UPDATE tenants SET settings = jsonb_set(settings, '{reminder_hours_before}', '12') WHERE id = $1")
        .bind(t.tenant_id)
        .execute(&app.db)
        .await
        .unwrap();
    assert_eq!(jobs::run_reminders(&app.state).await.unwrap(), 1);
}

#[tokio::test]
async fn cleanup_job_removes_expired_idempotency_records() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-clean", "09120000001").await;
    sqlx::query(
        "INSERT INTO idempotency_keys (id, tenant_id, key, endpoint, request_hash, response_status, response_body, expires_at, created_at) \
         VALUES ($1, $2, 'old', 'x', $3, 200, '{}'::jsonb, now() - interval '1 hour', now() - interval '2 days')",
    )
    .bind(Uuid::now_v7())
    .bind(t.tenant_id)
    .bind(vec![1u8, 2, 3])
    .execute(&app.db)
    .await
    .unwrap();
    let removed = jobs::run_cleanup(&app.state).await.unwrap();
    assert!(removed >= 1);
    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM idempotency_keys")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(remaining, 0);
}

#[tokio::test]
async fn webhook_job_for_inactive_webhook_is_marked_done() {
    let app = TestApp::new().await;
    let t = app
        .setup_tenant("clinic-inactive-hook", "09120000001")
        .await;
    let mut owner = t.owner.clone();
    let resp = owner
        .post(
            "/api/v1/webhooks",
            json!({ "url": "http://127.0.0.1:1/unreachable", "events": ["lead.created"] }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let webhook_id = resp.body["id"].as_str().unwrap().to_string();

    // deactivate the webhook
    let resp = owner
        .delete(&format!("/api/v1/webhooks/{webhook_id}"))
        .await;
    assert_eq!(resp.status, 204);

    // an already queued delivery job for it completes without network calls
    let job_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO jobs (id, tenant_id, kind, payload, run_at, status, attempts, created_at, updated_at) \
         VALUES ($1, $2, 'webhook_delivery', $3, now() - interval '1 second', 'pending', 0, now(), now())",
    )
    .bind(job_id)
    .bind(t.tenant_id)
    .bind(json!({ "webhook_id": webhook_id, "event": "lead.created", "at": Utc::now(), "data": { "id": Uuid::now_v7() } }))
    .execute(&app.db)
    .await
    .unwrap();

    let processed = jobs::run_due_jobs(&app.state).await.unwrap();
    assert_eq!(processed, 1);
    let (status, attempts): (String, i32) =
        sqlx::query_as("SELECT status, attempts FROM jobs WHERE id = $1")
            .bind(job_id)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(status, "done");
    assert_eq!(attempts, 0);
}

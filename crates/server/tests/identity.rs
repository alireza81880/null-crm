//! Phase 4 tests: SMS magic link + public identity form (privacy flow UC-07).
#![allow(clippy::type_complexity)]

mod common;

use common::{next_saturday, seed_catalog, Client, TenantFixture, TestApp};
use null_crm_server::crypto::FieldCipher;
use null_crm_shared::dto::Role;
use null_crm_shared::jalali::{format_jalali_iso, format_jalali_persian};
use serde_json::{json, Value};
use uuid::Uuid;

fn token_from_sms(body: &str) -> String {
    body.rsplit("/identity/")
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Voice-agent booking at Saturday 10:00 for the first service; returns appointment id.
async fn book_via_voice(
    t: &TenantFixture,
    app: &TestApp,
    sat: chrono::NaiveDate,
) -> (String, String) {
    let cat = seed_catalog(&mut t.owner.clone()).await;
    let body = serde_json::to_vec(&json!({
        "service_id": cat.checkup,
        "customer_phone": "09151110031",
        "customer_first_name": "مریم",
        "jalali_date": format_jalali_iso(sat),
        "time_local": "10:00",
    }))
    .unwrap();
    let mut anon = app.client();
    let resp = anon
        .signed_post(&t.api_key, "/api/v1/appointments", &body, &[])
        .await;
    assert_eq!(resp.status, 201, "voice booking failed: {:?}", resp.body);
    let appt_id = resp.body["id"].as_str().unwrap().to_string();
    let (sms_body,): (String,) = sqlx::query_as(
        "SELECT body FROM sms_outbox WHERE kind = 'identity_link' ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_one(&app.db)
    .await
    .unwrap();
    (appt_id, token_from_sms(&sms_body))
}

async fn get_identity(client: &mut Client, token: &str) -> common::TestResponse {
    client
        .get(&format!("/api/v1/public/identity/{token}"))
        .await
}

async fn submit_identity(client: &mut Client, token: &str, body: Value) -> common::TestResponse {
    client
        .post(&format!("/api/v1/public/identity/{token}"), body)
        .await
}

#[tokio::test]
async fn public_identity_get_submit_confirms_appointment() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-ident", "09120000001").await;
    let sat = next_saturday();
    let (appt_id, token) = book_via_voice(&t, &app, sat).await;
    assert!(!token.is_empty());

    // dev sms outbox exposes the link in development
    let mut owner = t.owner.clone();
    let resp = owner.get("/api/v1/dev/sms-outbox").await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    let outbox = resp.body.as_array().unwrap();
    assert_eq!(outbox.len(), 1);
    assert!(outbox[0]["body"].as_str().unwrap().contains(&token));
    assert_eq!(outbox[0]["kind"], "identity_link");

    // public GET (no auth)
    let mut anon = app.client();
    let resp = get_identity(&mut anon, &token).await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["business_name"], "کسب‌وکار clinic-ident");
    assert_eq!(resp.body["service_name"], "معاینه عمومی");
    assert_eq!(resp.body["jalali_date"], format_jalali_persian(sat));
    assert_eq!(resp.body["time_local"], "10:00");
    assert_eq!(resp.body["first_name"], "مریم");
    assert_eq!(resp.body["status"], "pending_identity");
    // no PII beyond the minimal info
    let raw = String::from_utf8_lossy(&resp.raw);
    assert!(!raw.contains("09151110031"));

    // invalid checksum -> 422 invalid_national_id, counter increments
    let resp = submit_identity(
        &mut anon,
        &token,
        json!({ "last_name": "رضایی", "national_id": "0012345678", "consent": true }),
    )
    .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "invalid_national_id");
    let (failed,): (i32,) =
        sqlx::query_as("SELECT failed_attempts FROM identity_tokens WHERE appointment_id = $1")
            .bind(Uuid::parse_str(&appt_id).unwrap())
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(failed, 1);

    // missing consent -> 422 validation_error (does not count as national-id failure)
    let resp = submit_identity(
        &mut anon,
        &token,
        json!({ "last_name": "رضایی", "national_id": "0012345679", "consent": false }),
    )
    .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "validation_error");

    // valid submission -> confirmed
    let resp = submit_identity(
        &mut anon,
        &token,
        json!({ "last_name": "رضایی", "national_id": "0012345679", "consent": true }),
    )
    .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["status"], "confirmed");
    assert_eq!(resp.body["jalali_date"], format_jalali_persian(sat));
    assert_eq!(resp.body["time_local"], "10:00");

    // DB state + encryption at rest
    let (status, last_enc, nid_enc, last4, identity_at): (
        String,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
        Option<String>,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = sqlx::query_as(
        "SELECT status, customer_last_name_enc, national_id_enc, national_id_last4, identity_completed_at \
         FROM appointments WHERE id = $1",
    )
    .bind(Uuid::parse_str(&appt_id).unwrap())
    .fetch_one(&app.db)
    .await
    .unwrap();
    assert_eq!(status, "confirmed");
    assert!(identity_at.is_some());
    assert_eq!(last4.as_deref(), Some("5679"));
    let cipher = FieldCipher::new(app.state.cfg.field_key);
    assert_eq!(cipher.decrypt_str(&last_enc.unwrap()).unwrap(), "رضایی");
    assert_eq!(cipher.decrypt_str(&nid_enc.unwrap()).unwrap(), "0012345679");

    // owner sees last name + mask; manager sees mask only
    let resp = owner.get(&format!("/api/v1/appointments/{appt_id}")).await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["customer_last_name"], "رضایی");
    assert_eq!(resp.body["national_id_masked"], "******5679");
    assert_eq!(resp.body["status"], "confirmed");

    app.create_user(t.tenant_id, "مدیر", "09120000002", Role::Manager)
        .await;
    let mut manager = app.client();
    assert_eq!(manager.login("09120000002", "Demo@12345").await.status, 200);
    let resp = manager
        .get(&format!("/api/v1/appointments/{appt_id}"))
        .await;
    assert_eq!(resp.status, 200);
    assert!(resp.body["customer_last_name"].is_null());
    assert_eq!(resp.body["national_id_masked"], "******5679");

    // audit contains identity.submit with actor_type system
    let resp = owner.get("/api/v1/audit?entity=appointment").await;
    let entries = resp.body["data"].as_array().unwrap();
    assert!(entries.iter().any(|e| e["action"] == "identity.submit"
        && e["actor_type"] == "system"
        && e["entity_id"] == appt_id));
    assert!(!String::from_utf8_lossy(&resp.raw).contains("0012345679"));

    // token is single-use
    let resp = get_identity(&mut anon, &token).await;
    assert_eq!(resp.status, 410, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "token_used");
    let resp = submit_identity(
        &mut anon,
        &token,
        json!({ "last_name": "رضایی", "national_id": "0012345679", "consent": true }),
    )
    .await;
    assert_eq!(resp.status, 410);
    assert_eq!(resp.body["code"], "token_used");
}

#[tokio::test]
async fn expired_token_returns_410_token_expired() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-exp", "09120000001").await;
    let sat = next_saturday();
    let (appt_id, token) = book_via_voice(&t, &app, sat).await;

    sqlx::query(
        "UPDATE identity_tokens SET expires_at = now() - interval '1 minute' WHERE appointment_id = $1",
    )
    .bind(Uuid::parse_str(&appt_id).unwrap())
    .execute(&app.db)
    .await
    .unwrap();

    let mut anon = app.client();
    let resp = get_identity(&mut anon, &token).await;
    assert_eq!(resp.status, 410, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "token_expired");

    let resp = submit_identity(
        &mut anon,
        &token,
        json!({ "last_name": "رضایی", "national_id": "0012345679", "consent": true }),
    )
    .await;
    assert_eq!(resp.status, 410);
    assert_eq!(resp.body["code"], "token_expired");

    let resp = t
        .owner
        .get(&format!("/api/v1/appointments/{appt_id}"))
        .await;
    assert_eq!(resp.body["status"], "pending_identity");
}

#[tokio::test]
async fn three_failed_attempts_lock_token() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-lock", "09120000001").await;
    let sat = next_saturday();
    let (appt_id, token) = book_via_voice(&t, &app, sat).await;
    let mut anon = app.client();

    for i in 1..=3 {
        let resp = submit_identity(
            &mut anon,
            &token,
            json!({ "last_name": "رضایی", "national_id": "0012345678", "consent": true }),
        )
        .await;
        assert_eq!(resp.status, 422, "attempt {i}: {:?}", resp.body);
        assert_eq!(resp.body["code"], "invalid_national_id");
    }

    let (failed,): (i32,) =
        sqlx::query_as("SELECT failed_attempts FROM identity_tokens WHERE appointment_id = $1")
            .bind(Uuid::parse_str(&appt_id).unwrap())
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(failed, 3);

    // 4th attempt is locked even with valid data
    let resp = submit_identity(
        &mut anon,
        &token,
        json!({ "last_name": "رضایی", "national_id": "0012345679", "consent": true }),
    )
    .await;
    assert_eq!(resp.status, 429, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "rate_limited");

    // GET reports the link is no longer usable
    let resp = get_identity(&mut anon, &token).await;
    assert_eq!(resp.status, 410);

    // appointment still pending
    let resp = t
        .owner
        .get(&format!("/api/v1/appointments/{appt_id}"))
        .await;
    assert_eq!(resp.body["status"], "pending_identity");
}

#[tokio::test]
async fn unknown_token_returns_410() {
    let app = TestApp::new().await;
    let mut anon = app.client();
    let resp = get_identity(&mut anon, "unknown-token-value").await;
    assert_eq!(resp.status, 410);
    assert_eq!(resp.body["code"], "token_expired");
    let resp = submit_identity(
        &mut anon,
        "unknown-token-value",
        json!({ "last_name": "رضایی", "national_id": "0012345679", "consent": true }),
    )
    .await;
    assert_eq!(resp.status, 410);
    assert_eq!(resp.body["code"], "token_expired");
}

#[tokio::test]
async fn resend_identity_link_invalidates_old_and_rate_limits() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-resend", "09120000001").await;
    let sat = next_saturday();
    let (appt_id, token1) = book_via_voice(&t, &app, sat).await;
    let mut owner = t.owner.clone();
    let mut anon = app.client();

    let resp = owner
        .post(
            &format!("/api/v1/appointments/{appt_id}/identity-link"),
            json!({}),
        )
        .await;
    assert_eq!(resp.status, 202, "{:?}", resp.body);
    assert_eq!(resp.body["status"], "queued");
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sms_outbox WHERE kind = 'identity_link'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(count, 2);
    let (sms_body,): (String,) = sqlx::query_as(
        "SELECT body FROM sms_outbox WHERE kind = 'identity_link' ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .fetch_one(&app.db)
    .await
    .unwrap();
    let token2 = token_from_sms(&sms_body);
    assert_ne!(token1, token2);

    // old link no longer works
    let resp = get_identity(&mut anon, &token1).await;
    assert_eq!(resp.status, 410);
    assert_eq!(resp.body["code"], "token_expired");
    // new link works
    let resp = get_identity(&mut anon, &token2).await;
    assert_eq!(resp.status, 200);

    // third token in the same minute is still allowed, fourth is rate limited
    let resp = owner
        .post(
            &format!("/api/v1/appointments/{appt_id}/identity-link"),
            json!({}),
        )
        .await;
    assert_eq!(resp.status, 202, "{:?}", resp.body);
    let resp = owner
        .post(
            &format!("/api/v1/appointments/{appt_id}/identity-link"),
            json!({}),
        )
        .await;
    assert_eq!(resp.status, 429, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "rate_limited");

    // token2 was invalidated by the third resend
    let resp = get_identity(&mut anon, &token2).await;
    assert_eq!(resp.status, 410);

    // confirm using the latest token, then resend is rejected with 422
    let (sms_body,): (String,) = sqlx::query_as(
        "SELECT body FROM sms_outbox WHERE kind = 'identity_link' ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .fetch_one(&app.db)
    .await
    .unwrap();
    let token3 = token_from_sms(&sms_body);
    let resp = submit_identity(
        &mut anon,
        &token3,
        json!({ "last_name": "رضایی", "national_id": "0012345679", "consent": true }),
    )
    .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    let resp = owner
        .post(
            &format!("/api/v1/appointments/{appt_id}/identity-link"),
            json!({}),
        )
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);

    // unknown appointment -> 404
    let resp = owner
        .post(
            &format!("/api/v1/appointments/{}/identity-link", Uuid::now_v7()),
            json!({}),
        )
        .await;
    assert_eq!(resp.status, 404);
}

#[tokio::test]
async fn public_identity_rate_limit_per_ip() {
    let app = TestApp::new_with(|cfg| cfg.rate_limit_public_per_min = 2).await;
    let mut anon = app.client();
    let body = json!({ "last_name": "رضایی", "national_id": "0012345679", "consent": true });
    for _ in 0..2 {
        let resp = submit_identity(&mut anon, "unknown-token", body.clone()).await;
        assert_eq!(resp.status, 410);
    }
    let resp = submit_identity(&mut anon, "unknown-token", body).await;
    assert_eq!(resp.status, 429, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "rate_limited");
    assert!(resp.headers.get("retry-after").is_some());
}

#[tokio::test]
async fn dev_sms_outbox_hidden_in_production() {
    let app = TestApp::new_with(|cfg| cfg.app_env = "production".to_string()).await;
    let mut t = app.setup_tenant("clinic-prod", "09120000001").await;
    let resp = t.owner.get("/api/v1/dev/sms-outbox").await;
    assert_eq!(resp.status, 404, "{:?}", resp.body);

    let dev_app = TestApp::new().await;
    let mut dev_t = dev_app.setup_tenant("clinic-dev", "09120000001").await;
    let resp = dev_t.owner.get("/api/v1/dev/sms-outbox").await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, json!([]));
}

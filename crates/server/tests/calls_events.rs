//! Phase 4 tests: voice-agent call ingest (HMAC), calls listing, stats, audit, webhooks + jobs, SSE.

mod common;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State as AxumState;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::routing::post as axum_post;
use axum::Router;
use chrono::Utc;
use common::{next_saturday, seed_catalog, tehran_at, TestApp};
use futures_util::StreamExt;
use null_crm_server::auth::canonical_signature;
use null_crm_server::crypto::hmac_sha256_hex;
use null_crm_server::jobs;
use null_crm_shared::dto::Role;
use serde_json::{json, Value};
use uuid::Uuid;

fn call_body(caller: &str, outcome: &str, intent: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "caller_phone": caller,
        "started_at": Utc::now(),
        "duration_sec": 60,
        "intent": intent,
        "outcome": outcome,
        "summary": format!("خلاصه تماس: {intent}"),
        "agent_version": "demo-sim-0.1"
    }))
    .unwrap()
}

#[tokio::test]
async fn voice_agent_call_ingest_and_signature_checks() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-calls", "09120000001").await;
    let mut anon = app.client();
    let body = call_body("09151110031", "booked", "نوبت معاینه");

    // valid request
    let resp = anon
        .signed_post(&t.api_key, "/api/v1/calls", &body, &[])
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    assert_eq!(resp.body["caller_phone"], "09151110031");
    assert_eq!(resp.body["outcome"], "booked");
    assert_eq!(resp.body["intent"], "نوبت معاینه");
    assert_eq!(resp.body["duration_sec"], 60);
    assert_eq!(resp.body["agent_version"], "demo-sim-0.1");
    assert!(resp.body["lead_id"].is_null());
    assert!(resp.body["appointment_id"].is_null());
    assert!(resp.body["id"].is_string());

    // invalid signature
    let resp = anon
        .signed_post_custom(
            &t.api_key,
            "/api/v1/calls",
            &body,
            Utc::now().timestamp(),
            Some("00deadbeef"),
        )
        .await;
    assert_eq!(resp.status, 401, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "signature_invalid");

    // stale timestamp (-400s) and future timestamp (+400s)
    for offset in [-400_i64, 400_i64] {
        let resp = anon
            .signed_post_custom(
                &t.api_key,
                "/api/v1/calls",
                &body,
                Utc::now().timestamp() + offset,
                None,
            )
            .await;
        assert_eq!(resp.status, 401, "offset {offset}: {:?}", resp.body);
        assert_eq!(resp.body["code"], "signature_invalid");
    }

    // tampered body after signing
    let ts = Utc::now().timestamp();
    let headers = common::signed_headers(&t.api_key, "/api/v1/calls", &body, ts);
    let tampered = String::from_utf8(call_body("09151110099", "booked", "دستکاری")).unwrap();
    let extra: Vec<(&str, &str)> = vec![
        ("x-api-key", headers[0].1.as_str()),
        ("x-null-timestamp", headers[1].1.as_str()),
        ("x-null-signature", headers[2].1.as_str()),
    ];
    let resp = anon
        .send(
            axum::http::Method::POST,
            "/api/v1/calls",
            Some(tampered.as_bytes()),
            &extra,
        )
        .await;
    assert_eq!(resp.status, 401);

    // missing headers
    let resp = anon.post_raw("/api/v1/calls", &body).await;
    assert_eq!(resp.status, 401);
    assert_eq!(resp.body["code"], "signature_invalid");

    // unknown API key
    let unknown = "nck_00000000_ffffffffffffffffffffffffffffffffffffffffffffffff";
    let resp = anon.signed_post(unknown, "/api/v1/calls", &body, &[]).await;
    assert_eq!(resp.status, 401);

    // revoked API key
    sqlx::query("UPDATE api_keys SET revoked_at = now()")
        .execute(&app.db)
        .await
        .unwrap();
    let resp = anon
        .signed_post(&t.api_key, "/api/v1/calls", &body, &[])
        .await;
    assert_eq!(resp.status, 401);

    // only one call was created
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM calls")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn calls_idempotency_and_reference_validation() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-calls-idem", "09120000001").await;
    let mut anon = app.client();
    let body = call_body("09151110031", "lead_created", "هزینه جرم‌گیری");

    let resp = anon
        .signed_post(
            &t.api_key,
            "/api/v1/calls",
            &body,
            &[("idempotency-key", "call-key-1")],
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let id = resp.body["id"].as_str().unwrap().to_string();

    let resp = anon
        .signed_post(
            &t.api_key,
            "/api/v1/calls",
            &body,
            &[("idempotency-key", "call-key-1")],
        )
        .await;
    assert_eq!(resp.status, 201);
    assert_eq!(resp.body["id"], id);

    let other = call_body("09151110032", "faq", "ساعات کاری");
    let resp = anon
        .signed_post(
            &t.api_key,
            "/api/v1/calls",
            &other,
            &[("idempotency-key", "call-key-1")],
        )
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);

    // invalid outcome -> 422
    let bad = call_body("09151110033", "bogus", "x");
    let resp = anon
        .signed_post(&t.api_key, "/api/v1/calls", &bad, &[])
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);

    // invalid phone -> 422
    let bad = call_body("123", "faq", "x");
    let resp = anon
        .signed_post(&t.api_key, "/api/v1/calls", &bad, &[])
        .await;
    assert_eq!(resp.status, 422);

    // unknown lead_id -> 422 and no new call
    let with_lead = serde_json::to_vec(&json!({
        "caller_phone": "09151110034",
        "started_at": Utc::now(),
        "outcome": "faq",
        "lead_id": Uuid::now_v7(),
    }))
    .unwrap();
    let resp = anon
        .signed_post(&t.api_key, "/api/v1/calls", &with_lead, &[])
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM calls")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn calls_list_get_filters_and_permissions() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-calls-list", "09120000001").await;
    let mut anon = app.client();
    for (phone, outcome, intent) in [
        ("09151110031", "booked", "نوبت"),
        ("09151110032", "missed", "بی‌پاسخ"),
        ("09151110033", "booked", "نوبت"),
    ] {
        let body = call_body(phone, outcome, intent);
        let resp = anon
            .signed_post(&t.api_key, "/api/v1/calls", &body, &[])
            .await;
        assert_eq!(resp.status, 201, "{:?}", resp.body);
    }

    let mut owner = t.owner.clone();
    let resp = owner.get("/api/v1/calls").await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 3);

    let resp = owner.get("/api/v1/calls?outcome=booked").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 2);
    let resp = owner.get("/api/v1/calls?outcome=bogus").await;
    assert_eq!(resp.status, 422);

    // pagination
    let resp = owner.get("/api/v1/calls?limit=2").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 2);
    let cursor = resp.body["next_cursor"].as_str().unwrap().to_string();
    let resp = owner
        .get(&format!("/api/v1/calls?limit=2&cursor={cursor}"))
        .await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 1);
    assert!(resp.body["next_cursor"].is_null());

    // get one
    let first_id = owner.get("/api/v1/calls").await.body["data"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let resp = owner.get(&format!("/api/v1/calls/{first_id}")).await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["id"], first_id);
    let resp = owner
        .get(&format!("/api/v1/calls/{}", Uuid::now_v7()))
        .await;
    assert_eq!(resp.status, 404);
    let resp = owner.get("/api/v1/calls/nope").await;
    assert_eq!(resp.status, 422);

    // anonymous (no bearer / no service key) -> 401
    let mut anon2 = app.client();
    let resp = anon2.get("/api/v1/calls").await;
    assert_eq!(resp.status, 401);

    // viewer can read calls (dashboard/lists)
    app.create_user(t.tenant_id, "بازدید", "09120000004", Role::Viewer)
        .await;
    let mut viewer = app.client();
    assert_eq!(viewer.login("09120000004", "Demo@12345").await.status, 200);
    let resp = viewer.get("/api/v1/calls").await;
    assert_eq!(resp.status, 200);
}

#[tokio::test]
async fn stats_overview_with_real_data() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-stats", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();
    let mut anon = app.client();

    // 5 calls: booked, lead_created, transferred, faq, missed
    for (i, (outcome, intent)) in [
        ("booked", "نوبت معاینه"),
        ("lead_created", "هزینه جرم‌گیری"),
        ("transferred", "درد شدید"),
        ("faq", "ساعات کاری"),
        ("missed", "بی‌پاسخ"),
    ]
    .iter()
    .enumerate()
    {
        let body = call_body(&format!("0915111003{i}"), outcome, intent);
        let resp = anon
            .signed_post(&t.api_key, "/api/v1/calls", &body, &[])
            .await;
        assert_eq!(resp.status, 201, "{:?}", resp.body);
    }

    // 2 leads (one manual by owner, one voice_call)
    let resp = t
        .owner
        .post(
            "/api/v1/leads",
            json!({ "phone": "09151110051", "source": "manual", "contact_name": "زهرا" }),
        )
        .await;
    assert_eq!(resp.status, 201);
    let resp = anon
        .signed_post(
            &t.api_key,
            "/api/v1/leads",
            &serde_json::to_vec(&json!({ "phone": "09151110052", "source": "voice_call" }))
                .unwrap(),
            &[],
        )
        .await;
    assert_eq!(resp.status, 201);

    // 3 appointments: 1 staff confirmed, 1 completed, 1 no_show
    let mk = |phone: &str, h: u32| {
        json!({
            "service_id": cat.checkup,
            "resource_id": cat.dr,
            "customer_phone": phone,
            "start_at": tehran_at(sat, h, 0),
        })
    };
    let resp = t
        .owner
        .post("/api/v1/appointments", mk("09151110061", 9))
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let resp = t
        .owner
        .post("/api/v1/appointments", mk("09151110062", 10))
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let completed_id = resp.body["id"].as_str().unwrap().to_string();
    let resp = t
        .owner
        .post(
            &format!("/api/v1/appointments/{completed_id}/status"),
            json!({ "status": "completed" }),
        )
        .await;
    assert_eq!(resp.status, 200);
    let resp = t
        .owner
        .post("/api/v1/appointments", mk("09151110063", 11))
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let no_show_id = resp.body["id"].as_str().unwrap().to_string();
    let resp = t
        .owner
        .post(
            &format!("/api/v1/appointments/{no_show_id}/status"),
            json!({ "status": "no_show" }),
        )
        .await;
    assert_eq!(resp.status, 200);

    let resp = t.owner.get("/api/v1/stats/overview?range=today").await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    let s = &resp.body;
    assert_eq!(s["range"], "today");
    assert_eq!(s["calls_total"], 5);
    assert_eq!(s["calls_missed"], 1);
    assert_eq!(s["appointments_created"], 3);
    assert_eq!(s["appointments_confirmed"], 3);
    assert_eq!(s["leads_new"], 2);
    let conv = s["conversion_rate"].as_f64().unwrap();
    assert!((conv - 0.6).abs() < 1e-9, "conversion_rate: {conv}");
    let no_show = s["no_show_rate"].as_f64().unwrap();
    assert!((no_show - 0.5).abs() < 1e-9, "no_show_rate: {no_show}");
    assert_eq!(s["top_intents"].as_array().unwrap().len(), 5);

    // 7d and 30d ranges cover today too; default is today
    let resp_default = t.owner.get("/api/v1/stats/overview").await;
    assert_eq!(resp_default.body["range"], "today");
    assert_eq!(resp_default.body["calls_total"], 5);
    let resp_7d = t.owner.get("/api/v1/stats/overview?range=7d").await;
    assert_eq!(resp_7d.body["calls_total"], 5);
    let resp_30d = t.owner.get("/api/v1/stats/overview?range=30d").await;
    assert_eq!(resp_30d.body["calls_total"], 5);

    // Move one call 10 days back: today/7d lose it, 30d keeps it
    sqlx::query("UPDATE calls SET created_at = now() - interval '10 days' WHERE outcome = 'faq'")
        .execute(&app.db)
        .await
        .unwrap();
    let today = t.owner.get("/api/v1/stats/overview?range=today").await;
    assert_eq!(today.body["calls_total"], 4);
    let d7 = t.owner.get("/api/v1/stats/overview?range=7d").await;
    assert_eq!(d7.body["calls_total"], 4);
    let d30 = t.owner.get("/api/v1/stats/overview?range=30d").await;
    assert_eq!(d30.body["calls_total"], 5);

    let resp = t.owner.get("/api/v1/stats/overview?range=1y").await;
    assert_eq!(resp.status, 422);

    // viewer can view dashboard stats
    app.create_user(t.tenant_id, "بازدید", "09120000004", Role::Viewer)
        .await;
    let mut viewer = app.client();
    assert_eq!(viewer.login("09120000004", "Demo@12345").await.status, 200);
    let resp = viewer.get("/api/v1/stats/overview").await;
    assert_eq!(resp.status, 200);

    // anonymous -> 401
    let mut anon2 = app.client();
    assert_eq!(anon2.get("/api/v1/stats/overview").await.status, 401);

    // empty tenant -> zeros, no division by zero
    let empty = app.setup_tenant("clinic-empty", "09120000009").await;
    let mut owner2 = empty.owner;
    let resp = owner2.get("/api/v1/stats/overview").await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["calls_total"], 0);
    assert_eq!(resp.body["conversion_rate"], 0.0);
    assert_eq!(resp.body["no_show_rate"], 0.0);
    assert_eq!(resp.body["top_intents"], json!([]));
}

#[tokio::test]
async fn audit_list_permissions_filters_and_pagination() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-audit", "09120000001").await;

    for i in 1..=3 {
        let resp = t
            .owner
            .post(
                "/api/v1/leads",
                json!({ "phone": format!("0915111010{i}"), "source": "manual", "contact_name": format!("سرنخ {i}") }),
            )
            .await;
        assert_eq!(resp.status, 201, "{:?}", resp.body);
    }

    let resp = t.owner.get("/api/v1/audit?entity=lead").await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 3);
    assert_eq!(resp.body["data"][0]["entity"], "lead");
    assert_eq!(resp.body["data"][0]["action"], "lead.create");
    assert!(resp.body["data"][0]["diff"].is_object());

    // pagination
    let resp = t.owner.get("/api/v1/audit?limit=2").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 2);
    let cursor = resp.body["next_cursor"].as_str().unwrap().to_string();
    let resp = t
        .owner
        .get(&format!("/api/v1/audit?limit=2&cursor={cursor}"))
        .await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 1);

    // entity filter without matches
    let resp = t.owner.get("/api/v1/audit?entity=appointment").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 0);

    // manager can view, staff/viewer cannot
    app.create_user(t.tenant_id, "مدیر", "09120000002", Role::Manager)
        .await;
    app.create_user(t.tenant_id, "کارمند", "09120000003", Role::Staff)
        .await;
    app.create_user(t.tenant_id, "بازدید", "09120000004", Role::Viewer)
        .await;
    let mut manager = app.client();
    assert_eq!(manager.login("09120000002", "Demo@12345").await.status, 200);
    assert_eq!(manager.get("/api/v1/audit").await.status, 200);
    let mut staff = app.client();
    assert_eq!(staff.login("09120000003", "Demo@12345").await.status, 200);
    let resp = staff.get("/api/v1/audit").await;
    assert_eq!(resp.status, 403);
    let resp = viewer_get(&app, "09120000004", "/api/v1/audit").await;
    assert_eq!(resp.status, 403);
}

async fn viewer_get(app: &TestApp, phone: &str, path: &str) -> common::TestResponse {
    let mut c = app.client();
    assert_eq!(c.login(phone, "Demo@12345").await.status, 200);
    c.get(path).await
}

#[tokio::test]
async fn webhooks_crud_secret_shown_once() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-hooks", "09120000001").await;

    let resp = t
        .owner
        .post(
            "/api/v1/webhooks",
            json!({ "url": "https://example.com/hook", "events": ["lead.created", "lead.created", "appointment.confirmed"] }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let id = resp.body["id"].as_str().unwrap().to_string();
    let secret = resp.body["secret"].as_str().unwrap().to_string();
    assert_eq!(secret.len(), 64);
    assert_eq!(
        resp.body["events"],
        json!(["lead.created", "appointment.confirmed"])
    );
    assert_eq!(resp.body["active"], true);

    // list never exposes the secret
    let resp = t.owner.get("/api/v1/webhooks").await;
    assert_eq!(resp.status, 200);
    let hooks = resp.body.as_array().unwrap();
    assert_eq!(hooks.len(), 1);
    assert!(hooks[0].get("secret").is_none());
    assert!(!String::from_utf8_lossy(&resp.raw).contains(&secret));

    // validation
    for bad in [
        json!({ "url": "not-a-url", "events": ["lead.created"] }),
        json!({ "url": "ftp://example.com/hook", "events": ["lead.created"] }),
        json!({ "url": "https://example.com/hook", "events": [] }),
        json!({ "url": "https://example.com/hook", "events": ["bogus.event"] }),
    ] {
        let resp = t.owner.post("/api/v1/webhooks", bad.clone()).await;
        assert_eq!(resp.status, 422, "payload {bad}: {:?}", resp.body);
    }

    // only owner can manage webhooks
    app.create_user(t.tenant_id, "مدیر", "09120000002", Role::Manager)
        .await;
    let mut manager = app.client();
    assert_eq!(manager.login("09120000002", "Demo@12345").await.status, 200);
    assert_eq!(manager.get("/api/v1/webhooks").await.status, 403);
    assert_eq!(
        manager
            .post(
                "/api/v1/webhooks",
                json!({ "url": "https://example.com/x", "events": ["lead.created"] })
            )
            .await
            .status,
        403
    );
    assert_eq!(
        manager
            .delete(&format!("/api/v1/webhooks/{id}"))
            .await
            .status,
        403
    );

    // delete (soft) -> 204, list shows inactive
    let resp = t.owner.delete(&format!("/api/v1/webhooks/{id}")).await;
    assert_eq!(resp.status, 204);
    let resp = t.owner.get("/api/v1/webhooks").await;
    assert_eq!(resp.body[0]["active"], false);
    let resp = t
        .owner
        .delete(&format!("/api/v1/webhooks/{}", Uuid::now_v7()))
        .await;
    assert_eq!(resp.status, 404);
}

#[derive(Clone, Debug)]
struct Captured {
    #[allow(dead_code)]
    path: String,
    headers: HeaderMap,
    body: Vec<u8>,
}

#[derive(Clone)]
struct CaptureState {
    requests: Arc<Mutex<Vec<Captured>>>,
    fail_first: Arc<Mutex<usize>>,
    always_fail: bool,
}

async fn capture_handler(
    AxumState(state): AxumState<CaptureState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> impl IntoResponse {
    state.requests.lock().unwrap().push(Captured {
        path: "/hook".to_string(),
        headers,
        body: body.to_vec(),
    });
    if state.always_fail {
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "fail");
    }
    let mut remaining = state.fail_first.lock().unwrap();
    if *remaining > 0 {
        *remaining -= 1;
        return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "fail-once");
    }
    (axum::http::StatusCode::OK, "ok")
}

async fn spawn_webhook_server(state: CaptureState) -> String {
    let router = Router::new()
        .route("/hook", axum_post(capture_handler))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    format!("http://{addr}/hook")
}

#[tokio::test]
async fn webhook_delivery_is_signed_and_retried() {
    let app = TestApp::new_with(|cfg| cfg.webhook_backoff_secs = vec![1, 1, 1, 1, 1]).await;
    let mut t = app.setup_tenant("clinic-delivery", "09120000001").await;

    let capture = CaptureState {
        requests: Arc::new(Mutex::new(vec![])),
        fail_first: Arc::new(Mutex::new(1)),
        always_fail: false,
    };
    let url = spawn_webhook_server(capture.clone()).await;

    let resp = t
        .owner
        .post(
            "/api/v1/webhooks",
            json!({ "url": url, "events": ["lead.created"] }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let secret = resp.body["secret"].as_str().unwrap().to_string();

    // trigger an event
    let resp = t
        .owner
        .post(
            "/api/v1/leads",
            json!({ "phone": "09151110071", "source": "manual", "contact_name": "زهرا" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let lead_id = resp.body["id"].as_str().unwrap().to_string();

    // job enqueued in the same transaction
    let jobs_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'webhook_delivery'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(jobs_count, 1);

    // first attempt -> server responds 500 -> retry scheduled
    let processed = jobs::run_due_jobs(&app.state).await.unwrap();
    assert_eq!(processed, 1);
    {
        let reqs = capture.requests.lock().unwrap();
        assert_eq!(reqs.len(), 1);
        let req = &reqs[0];
        let ts = req
            .headers
            .get("x-null-timestamp")
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let sig = req
            .headers
            .get("x-null-signature")
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert_eq!(
            req.headers.get("x-null-event").unwrap().to_str().unwrap(),
            "lead.created"
        );
        assert!(req.headers.get("x-null-delivery").is_some());
        let canonical = canonical_signature("POST", "/hook", &ts, &req.body);
        let expected = hmac_sha256_hex(secret.as_bytes(), canonical.as_bytes());
        assert_eq!(sig, expected);
        let payload: Value = serde_json::from_slice(&req.body).unwrap();
        assert_eq!(payload["event"], "lead.created");
        assert_eq!(payload["data"]["id"], lead_id);
        assert!(payload["data"].get("phone").is_none());
        assert!(!String::from_utf8_lossy(&req.body).contains("09151110071"));
        assert!(payload.get("webhook_id").is_none());
    }
    let (status, attempts, last_error): (String, i32, Option<String>) =
        sqlx::query_as("SELECT status, attempts, last_error FROM jobs LIMIT 1")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(status, "pending");
    assert_eq!(attempts, 1);
    assert!(last_error.unwrap().contains("500"));

    // not due yet (1s backoff)
    let processed = jobs::run_due_jobs(&app.state).await.unwrap();
    assert_eq!(processed, 0);

    tokio::time::sleep(Duration::from_millis(1200)).await;
    let processed = jobs::run_due_jobs(&app.state).await.unwrap();
    assert_eq!(processed, 1);
    let (status, attempts): (String, i32) =
        sqlx::query_as("SELECT status, attempts FROM jobs LIMIT 1")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(status, "done");
    assert_eq!(attempts, 1);
    assert_eq!(capture.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn webhook_gives_up_after_five_attempts() {
    let app = TestApp::new_with(|cfg| cfg.webhook_backoff_secs = vec![0, 0, 0, 0, 0]).await;
    let mut t = app.setup_tenant("clinic-failhook", "09120000001").await;
    let capture = CaptureState {
        requests: Arc::new(Mutex::new(vec![])),
        fail_first: Arc::new(Mutex::new(0)),
        always_fail: true,
    };
    let url = spawn_webhook_server(capture.clone()).await;
    let resp = t
        .owner
        .post(
            "/api/v1/webhooks",
            json!({ "url": url, "events": ["lead.created"] }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);

    let resp = t
        .owner
        .post(
            "/api/v1/leads",
            json!({ "phone": "09151110072", "source": "manual" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);

    for _ in 0..5 {
        let processed = jobs::run_due_jobs(&app.state).await.unwrap();
        assert_eq!(processed, 1);
    }
    let processed = jobs::run_due_jobs(&app.state).await.unwrap();
    assert_eq!(processed, 0);
    let (status, attempts): (String, i32) =
        sqlx::query_as("SELECT status, attempts FROM jobs LIMIT 1")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(status, "failed");
    assert_eq!(attempts, 5);
    assert_eq!(capture.requests.lock().unwrap().len(), 5);
}

#[tokio::test]
async fn sse_stream_delivers_only_same_tenant_events() {
    let app = TestApp::new().await;
    let a = app.setup_tenant("clinic-sse-a", "09120000001").await;
    let b = app.setup_tenant("clinic-sse-b", "09120000011").await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let router = app.router.clone();
    tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    let base = format!("http://{addr}");

    // invalid token -> 401 problem+json
    let resp = reqwest::get(format!("{base}/api/v1/events?access_token=bad"))
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 401);
    assert!(resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("application/problem+json"));

    // missing token -> 401
    let resp = reqwest::get(format!("{base}/api/v1/events")).await.unwrap();
    assert_eq!(resp.status().as_u16(), 401);

    // Open SSE for tenant A
    let token_a = a.owner.token.clone().unwrap();
    let resp = reqwest::Client::new()
        .get(format!("{base}/api/v1/events?access_token={token_a}"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    assert!(resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));

    let mut stream = resp.bytes_stream();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    tokio::spawn(async move {
        let mut buf = String::new();
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    buf.push_str(&String::from_utf8_lossy(&bytes));
                    while let Some(idx) = buf.find("\n\n") {
                        let event = buf[..idx].to_string();
                        buf.drain(..idx + 2);
                        if tx.send(event).is_err() {
                            return;
                        }
                    }
                }
                Err(_) => return,
            }
        }
    });

    // Event in tenant B must NOT arrive in A's stream
    let mut owner_b = b.owner.clone();
    let resp = owner_b
        .post(
            "/api/v1/leads",
            json!({ "phone": "09151110081", "source": "manual" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let leaked = tokio::time::timeout(Duration::from_millis(400), rx.recv()).await;
    assert!(
        leaked.is_err(),
        "tenant B event leaked to tenant A: {leaked:?}"
    );

    // Event in tenant A arrives
    let mut owner_a = a.owner.clone();
    let resp = owner_a
        .post(
            "/api/v1/leads",
            json!({ "phone": "09151110082", "source": "manual", "contact_name": "زهرا" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let lead_id = resp.body["id"].as_str().unwrap().to_string();

    let mut received: Vec<String> = vec![];
    while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(3), rx.recv()).await {
        received.push(ev);
        if received.iter().any(|e| e.contains("lead.created")) {
            break;
        }
    }
    let event = received
        .iter()
        .find(|e| e.contains("event: lead.created"))
        .unwrap_or_else(|| panic!("lead.created not received: {received:?}"));
    assert!(event.contains("\"lead.created\""), "event: {event}");
    assert!(event.contains(&lead_id));
    assert!(
        !event.contains("09151110082"),
        "PII leaked in event: {event}"
    );
    assert!(!event.contains("زهرا"));
}

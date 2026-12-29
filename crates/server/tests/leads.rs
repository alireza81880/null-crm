//! Phase 2 tests: leads CRUD, Persian search, filters, cursor pagination, notes, timeline.

mod common;

use chrono::Utc;
use common::{seed_catalog, Client, TestApp};
use null_crm_shared::dto::Role;
use serde_json::json;
use uuid::Uuid;

async fn create_lead(
    client: &mut Client,
    name: &str,
    phone: &str,
    extra: serde_json::Value,
) -> (u16, serde_json::Value) {
    let mut body = json!({ "phone": phone, "source": "manual", "contact_name": name });
    if let (Some(obj), Some(extra_obj)) = (body.as_object_mut(), extra.as_object()) {
        for (k, v) in extra_obj {
            obj.insert(k.clone(), v.clone());
        }
    }
    let resp = client.post("/api/v1/leads", body).await;
    (resp.status, resp.body)
}

#[tokio::test]
async fn create_lead_get_and_audit() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-leads", "09120000001").await;

    let (status, lead) = create_lead(
        &mut t.owner,
        "زهرا موسوی",
        "09151110021",
        json!({ "tags": ["جرم‌گیری", "اولویت بالا"], "value_estimate": 2500000 }),
    )
    .await;
    assert_eq!(status, 201, "{lead}");
    assert_eq!(lead["contact_name"], "زهرا موسوی");
    assert_eq!(lead["phone"], "09151110021");
    assert_eq!(lead["stage"], "new");
    assert_eq!(lead["source"], "manual");
    assert_eq!(lead["tags"], json!(["جرم‌گیری", "اولویت بالا"]));
    assert_eq!(lead["value_estimate"], 2500000);
    assert_eq!(lead["owner_user_id"], t.owner_id.to_string());
    assert!(lead["call_id"].is_null());
    assert!(lead["appointment_id"].is_null());
    let id = lead["id"].as_str().unwrap();

    let resp = t.owner.get(&format!("/api/v1/leads/{id}")).await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["id"], id);

    let resp = t.owner.get("/api/v1/audit?entity=lead").await;
    assert_eq!(resp.status, 200);
    let entries = resp.body["data"].as_array().unwrap();
    assert!(entries
        .iter()
        .any(|e| e["action"] == "lead.create" && e["entity_id"] == id));
    assert_eq!(entries[0]["actor_type"], "user");
}

#[tokio::test]
async fn duplicate_phone_returns_409_with_existing_id() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-dup", "09120000001").await;

    let (status, first) = create_lead(&mut t.owner, "زهرا", "09151110021", json!({})).await;
    assert_eq!(status, 201);
    let first_id = first["id"].as_str().unwrap().to_string();

    let (status, second) = create_lead(&mut t.owner, "شخص دیگر", "09151110021", json!({})).await;
    assert_eq!(status, 409, "{second}");
    assert_eq!(second["code"], "duplicate_phone");
    assert_eq!(second["existing_lead_id"], first_id);
}

#[tokio::test]
async fn validation_errors_for_lead_input() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-val", "09120000001").await;

    let resp = t
        .owner
        .post(
            "/api/v1/leads",
            json!({ "phone": "12345", "source": "manual" }),
        )
        .await;
    assert_eq!(resp.status, 422);
    assert_eq!(resp.body["code"], "validation_error");

    let resp = t
        .owner
        .post("/api/v1/leads", json!({ "phone": "09151110021", "source": "manual", "tags": ["a","b","c","d","e","f","g","h","i","j","k"] }))
        .await;
    assert_eq!(resp.status, 422);

    let resp = t
        .owner
        .post(
            "/api/v1/leads",
            json!({ "phone": "09151110021", "source": "manual", "value_estimate": -5 }),
        )
        .await;
    assert_eq!(resp.status, 422);

    let resp = t.owner.post_raw("/api/v1/leads", b"{invalid").await;
    assert_eq!(resp.status, 422);
    assert_eq!(resp.body["code"], "validation_error");
}

#[tokio::test]
async fn persian_search_filters_and_cursor_pagination() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-search", "09120000001").await;

    let names = [
        "زهرا موسوی",
        "محمد حسینی",
        "فاطمه کریمی",
        "رضا محمدی",
        "سارا نوری",
    ];
    let mut ids = vec![];
    for (i, name) in names.iter().enumerate() {
        let phone = format!("0915111002{}", i + 1);
        let (status, lead) = create_lead(&mut t.owner, name, &phone, json!({})).await;
        assert_eq!(status, 201, "{lead}");
        ids.push(lead["id"].as_str().unwrap().to_string());
    }
    // one voice_call lead
    let resp = t
        .owner
        .signed_post(
            &t.api_key,
            "/api/v1/leads",
            serde_json::to_vec(&json!({ "phone": "09151110099", "source": "voice_call", "contact_name": "تماس صوتی" })).unwrap().as_slice(),
            &[],
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let voice_id = resp.body["id"].as_str().unwrap().to_string();
    assert!(resp.body["owner_user_id"].is_null());
    assert_eq!(resp.body["source"], "voice_call");

    // Persian search on name
    let resp = t.owner.get("/api/v1/leads?q=زهرا").await;
    assert_eq!(resp.status, 200);
    let data = resp.body["data"].as_array().unwrap();
    assert_eq!(data.len(), 1);
    assert_eq!(data[0]["contact_name"], "زهرا موسوی");

    // search with Persian digits on phone
    let resp = t.owner.get("/api/v1/leads?q=۰۹۱۵۱۱۱۰۰۲۳").await;
    assert_eq!(resp.status, 200);
    let data = resp.body["data"].as_array().unwrap();
    assert_eq!(data.len(), 1);
    assert_eq!(data[0]["contact_name"], "فاطمه کریمی");

    // source filter
    let resp = t.owner.get("/api/v1/leads?source=voice_call").await;
    let data = resp.body["data"].as_array().unwrap();
    assert_eq!(data.len(), 1);
    assert_eq!(data[0]["id"], voice_id);

    // stage filter
    let resp = t.owner.get("/api/v1/leads?stage=new").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 6);
    let resp = t.owner.get("/api/v1/leads?stage=won").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 0);

    // cursor pagination with limit=2
    let mut seen: Vec<String> = vec![];
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let path = match &cursor {
            Some(c) => format!("/api/v1/leads?limit=2&cursor={c}"),
            None => "/api/v1/leads?limit=2".to_string(),
        };
        let resp = t.owner.get(&path).await;
        assert_eq!(resp.status, 200, "{:?}", resp.body);
        let data = resp.body["data"].as_array().unwrap();
        assert!(data.len() <= 2);
        pages += 1;
        for item in data {
            seen.push(item["id"].as_str().unwrap().to_string());
        }
        cursor = resp.body["next_cursor"].as_str().map(str::to_string);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(pages, 3);
    assert_eq!(seen.len(), 6);
    let unique: std::collections::HashSet<_> = seen.iter().collect();
    assert_eq!(unique.len(), 6);
    for id in &ids {
        assert!(seen.contains(id));
    }

    // invalid filters
    let resp = t.owner.get("/api/v1/leads?stage=bogus").await;
    assert_eq!(resp.status, 422);
    let resp = t.owner.get("/api/v1/leads?source=bogus").await;
    assert_eq!(resp.status, 422);
    let resp = t.owner.get("/api/v1/leads?limit=0").await;
    assert_eq!(resp.status, 422);
    let resp = t.owner.get("/api/v1/leads?cursor=garbage").await;
    assert_eq!(resp.status, 422);
}

#[tokio::test]
async fn stage_move_updates_timeline_and_audit() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-stage", "09120000001").await;
    let (_, lead) = create_lead(&mut t.owner, "زهرا موسوی", "09151110021", json!({})).await;
    let id = lead["id"].as_str().unwrap();

    let resp = t
        .owner
        .post(
            &format!("/api/v1/leads/{id}/stage"),
            json!({ "stage": "contacted" }),
        )
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["stage"], "contacted");

    let resp = t
        .owner
        .post(
            &format!("/api/v1/leads/{id}/stage"),
            json!({ "stage": "qualified" }),
        )
        .await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["stage"], "qualified");

    // invalid stage
    let resp = t
        .owner
        .post(
            &format!("/api/v1/leads/{id}/stage"),
            json!({ "stage": "nope" }),
        )
        .await;
    assert_eq!(resp.status, 422);

    // same stage is a no-op (no extra audit)
    let resp = t
        .owner
        .post(
            &format!("/api/v1/leads/{id}/stage"),
            json!({ "stage": "qualified" }),
        )
        .await;
    assert_eq!(resp.status, 200);

    let resp = t.owner.get(&format!("/api/v1/leads/{id}/timeline")).await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    let items = resp.body.as_array().unwrap();
    let stage_items: Vec<_> = items
        .iter()
        .filter(|i| i["kind"] == "stage_change")
        .collect();
    assert_eq!(stage_items.len(), 2);
    assert!(stage_items
        .iter()
        .any(|i| i["title"].as_str().unwrap().contains("در تماس")));
    assert!(stage_items
        .iter()
        .any(|i| i["title"].as_str().unwrap().contains("واجد شرایط")));

    let resp = t.owner.get("/api/v1/audit?entity=lead").await;
    let actions: Vec<_> = resp.body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap().to_string())
        .collect();
    assert!(actions.iter().filter(|a| *a == "lead.stage_change").count() >= 2);
}

#[tokio::test]
async fn notes_appear_in_timeline() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-notes", "09120000001").await;
    let (_, lead) = create_lead(&mut t.owner, "زهرا موسوی", "09151110021", json!({})).await;
    let id = lead["id"].as_str().unwrap();

    let resp = t
        .owner
        .post(
            &format!("/api/v1/leads/{id}/notes"),
            json!({ "body": "مشتری تماس گرفت و ساعت ۱۰ را ترجیح می‌دهد" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    assert_eq!(
        resp.body["body"],
        "مشتری تماس گرفت و ساعت ۱۰ را ترجیح می‌دهد"
    );
    assert_eq!(resp.body["author_user_id"], t.owner_id.to_string());

    // empty note rejected
    let resp = t
        .owner
        .post(
            &format!("/api/v1/leads/{id}/notes"),
            json!({ "body": "   " }),
        )
        .await;
    assert_eq!(resp.status, 422);

    // note on a missing lead -> 404
    let resp = t
        .owner
        .post(
            &format!("/api/v1/leads/{}/notes", Uuid::now_v7()),
            json!({ "body": "x" }),
        )
        .await;
    assert_eq!(resp.status, 404);

    let resp = t.owner.get(&format!("/api/v1/leads/{id}/timeline")).await;
    let items = resp.body.as_array().unwrap();
    assert!(items
        .iter()
        .any(|i| i["kind"] == "note" && i["title"] == "مشتری تماس گرفت و ساعت ۱۰ را ترجیح می‌دهد"));

    // viewer cannot write notes but can read timeline
    app.create_user(t.tenant_id, "بازدیدکننده", "09120000004", Role::Viewer)
        .await;
    let mut viewer = app.client();
    assert_eq!(viewer.login("09120000004", "Demo@12345").await.status, 200);
    let resp = viewer
        .post(
            &format!("/api/v1/leads/{id}/notes"),
            json!({ "body": "تلاش غیرمجاز" }),
        )
        .await;
    assert_eq!(resp.status, 403);
    let resp = viewer.get(&format!("/api/v1/leads/{id}/timeline")).await;
    assert_eq!(resp.status, 200);
}

#[tokio::test]
async fn patch_lead_updates_fields() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-patch", "09120000001").await;
    let (_, lead) = create_lead(&mut t.owner, "زهرا موسوی", "09151110021", json!({})).await;
    let id = lead["id"].as_str().unwrap();

    let resp = t
        .owner
        .patch(
            &format!("/api/v1/leads/{id}"),
            json!({ "contact_name": "زهرا موسوی نژاد", "tags": ["VIP"], "value_estimate": 9000000, "owner_user_id": t.owner_id }),
        )
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["contact_name"], "زهرا موسوی نژاد");
    assert_eq!(resp.body["tags"], json!(["VIP"]));
    assert_eq!(resp.body["value_estimate"], 9000000);
    assert_eq!(resp.body["owner_user_id"], t.owner_id.to_string());

    // clear owner with explicit null
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/leads/{id}"),
            json!({ "owner_user_id": null }),
        )
        .await;
    assert_eq!(resp.status, 200);
    assert!(resp.body["owner_user_id"].is_null());

    // unknown owner -> 422
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/leads/{id}"),
            json!({ "owner_user_id": Uuid::now_v7() }),
        )
        .await;
    assert_eq!(resp.status, 422);

    // missing lead -> 404
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/leads/{}", Uuid::now_v7()),
            json!({ "contact_name": "x" }),
        )
        .await;
    assert_eq!(resp.status, 404);
}

#[tokio::test]
async fn voice_agent_lead_rules_and_idempotency() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-voice", "09120000001").await;
    let mut anon = app.client();
    let body = serde_json::to_vec(&json!({
        "phone": "09151110050",
        "source": "voice_call",
        "contact_name": "مهمان",
        "tags": ["تماس صوتی"]
    }))
    .unwrap();

    // First call
    let resp = anon
        .signed_post(
            &t.api_key,
            "/api/v1/leads",
            &body,
            &[("idempotency-key", "lead-key-1")],
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let id = resp.body["id"].as_str().unwrap().to_string();

    // Replay with same key + same body → same response
    let replay = anon
        .signed_post(
            &t.api_key,
            "/api/v1/leads",
            &body,
            &[("idempotency-key", "lead-key-1")],
        )
        .await;
    assert_eq!(replay.status, 201);
    assert_eq!(replay.body["id"], id);

    // Same key + different body → 422
    let other =
        serde_json::to_vec(&json!({ "phone": "09151110051", "source": "voice_call" })).unwrap();
    let resp = anon
        .signed_post(
            &t.api_key,
            "/api/v1/leads",
            &other,
            &[("idempotency-key", "lead-key-1")],
        )
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "validation_error");

    // Service cannot create manual leads
    let manual =
        serde_json::to_vec(&json!({ "phone": "09151110052", "source": "manual" })).unwrap();
    let resp = anon
        .signed_post(&t.api_key, "/api/v1/leads", &manual, &[])
        .await;
    assert_eq!(resp.status, 422);

    // Invalid signature -> 401 signature_invalid
    let resp = anon
        .signed_post_custom(
            &t.api_key,
            "/api/v1/leads",
            &body,
            Utc::now().timestamp(),
            Some("deadbeef"),
        )
        .await;
    assert_eq!(resp.status, 401);
    assert_eq!(resp.body["code"], "signature_invalid");

    // Only one lead exists
    let resp = t.owner.get("/api/v1/leads").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 1);
    let _ = seed_catalog(&mut t.owner).await;
}

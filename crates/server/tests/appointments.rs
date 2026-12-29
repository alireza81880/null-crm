//! Phase 3 tests: appointments lifecycle, auto-assign, exclusion constraint, idempotency,
//! optimistic locking and status/cancel flows.

mod common;

use chrono::{Duration, Utc};
use common::{next_saturday, seed_catalog, tehran_at, Client, TenantFixture, TestApp};
use null_crm_server::crypto::FieldCipher;
use null_crm_shared::dto::Role;
use null_crm_shared::jalali::format_jalali_iso;
use serde_json::{json, Value};
use uuid::Uuid;

async fn create_appointment(
    client: &mut Client,
    body: Value,
    headers: &[(&str, &str)],
) -> (u16, Value) {
    let resp = client
        .post_with("/api/v1/appointments", body, headers)
        .await;
    (resp.status, resp.body)
}

fn staff_body(cat: &common::Catalog, start: chrono::DateTime<Utc>, phone: &str) -> Value {
    json!({
        "service_id": cat.checkup,
        "resource_id": cat.dr,
        "customer_phone": phone,
        "customer_first_name": "زهرا",
        "start_at": start,
    })
}

#[tokio::test]
async fn staff_create_with_identity_masks_national_id() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-appt", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();

    let resp = t
        .owner
        .post(
            "/api/v1/appointments",
            json!({
                "service_id": cat.checkup,
                "resource_id": cat.dr,
                "customer_phone": "09151110031",
                "customer_first_name": "زهرا",
                "customer_last_name": "رضایی",
                "national_id": "0012345679",
                "jalali_date": format_jalali_iso(sat),
                "time_local": "10:00",
                "notes": "نوبت حضوری",
            }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let appt = &resp.body;
    assert_eq!(appt["status"], "confirmed");
    assert_eq!(appt["source"], "staff");
    assert_eq!(appt["version"], 1);
    assert_eq!(appt["resource_id"], cat.dr.to_string());
    assert_eq!(
        appt["start_at"],
        tehran_at(sat, 10, 0).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );
    assert_eq!(
        appt["end_at"],
        tehran_at(sat, 10, 20).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );
    assert_eq!(appt["national_id_masked"], "******5679");
    assert_eq!(appt["customer_last_name"], "رضایی");
    assert!(appt["identity_completed_at"].is_string());
    let id = appt["id"].as_str().unwrap().to_string();

    // Values are encrypted at rest
    let (last_enc, nid_enc): (Vec<u8>, Vec<u8>) = sqlx::query_as(
        "SELECT customer_last_name_enc, national_id_enc FROM appointments WHERE id = $1",
    )
    .bind(Uuid::parse_str(&id).unwrap())
    .fetch_one(&app.db)
    .await
    .unwrap();
    assert_ne!(last_enc, "رضایی".as_bytes());
    assert_ne!(nid_enc, "0012345679".as_bytes());
    let cipher = FieldCipher::new(app.state.cfg.field_key);
    assert_eq!(cipher.decrypt_str(&last_enc).unwrap(), "رضایی");
    assert_eq!(cipher.decrypt_str(&nid_enc).unwrap(), "0012345679");

    // owner sees last name; manager sees mask only
    let resp = t.owner.get(&format!("/api/v1/appointments/{id}")).await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["customer_last_name"], "رضایی");
    assert_eq!(resp.body["national_id_masked"], "******5679");

    app.create_user(t.tenant_id, "مدیر", "09120000002", Role::Manager)
        .await;
    let mut manager = app.client();
    assert_eq!(manager.login("09120000002", "Demo@12345").await.status, 200);
    let resp = manager.get(&format!("/api/v1/appointments/{id}")).await;
    assert_eq!(resp.status, 200);
    assert!(resp.body["customer_last_name"].is_null());
    assert_eq!(resp.body["national_id_masked"], "******5679");

    // invalid national id checksum -> 422 invalid_national_id
    let resp = manager
        .post(
            "/api/v1/appointments",
            json!({
                "service_id": cat.checkup,
                "resource_id": cat.dr,
                "customer_phone": "09151110032",
                "start_at": tehran_at(sat, 11, 0),
                "national_id": "0012345678",
            }),
        )
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "invalid_national_id");

    // voice agent cannot submit identity fields
    let resp = t
        .owner
        .signed_post(
            &t.api_key,
            "/api/v1/appointments",
            serde_json::to_vec(&json!({
                "service_id": cat.checkup,
                "customer_phone": "09151110033",
                "start_at": tehran_at(sat, 11, 0),
                "national_id": "0012345679",
            }))
            .unwrap()
            .as_slice(),
            &[],
        )
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);
}

#[tokio::test]
async fn voice_agent_booking_is_pending_identity_and_sends_sms() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-voice-appt", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();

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
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let appt = &resp.body;
    assert_eq!(appt["status"], "pending_identity");
    assert_eq!(appt["source"], "voice_agent");
    assert_eq!(
        appt["resource_id"],
        cat.dr.to_string(),
        "auto-assign first resource"
    );
    assert_eq!(appt["customer_first_name"], "مریم");
    assert!(appt["customer_last_name"].is_null());
    assert!(appt["national_id_masked"].is_null());
    assert!(appt["identity_completed_at"].is_null());
    let appt_id = appt["id"].as_str().unwrap().to_string();

    // SMS queued with a one-time link
    let (phone, sms_body, kind): (String, String, String) = sqlx::query_as(
        "SELECT phone, body, kind FROM sms_outbox WHERE kind = 'identity_link' ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_one(&app.db)
    .await
    .unwrap();
    assert_eq!(phone, "09151110031");
    assert_eq!(kind, "identity_link");
    assert!(
        sms_body.contains("http://localhost:5173/identity/"),
        "sms: {sms_body}"
    );
    assert!(!sms_body.contains("09151110031"));

    // token expires in ~15 minutes
    let (expires_at,): (chrono::DateTime<Utc>,) = sqlx::query_as(
        "SELECT expires_at FROM identity_tokens WHERE appointment_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(Uuid::parse_str(&appt_id).unwrap())
    .fetch_one(&app.db)
    .await
    .unwrap();
    let remaining = (expires_at - Utc::now()).num_minutes();
    assert!(
        (13..=15).contains(&remaining),
        "remaining minutes: {remaining}"
    );

    // closing day (Friday) -> 409 slot_taken with 3 alternatives
    let friday = sat + Duration::days(6);
    let body = serde_json::to_vec(&json!({
        "service_id": cat.checkup,
        "customer_phone": "09151110032",
        "jalali_date": format_jalali_iso(friday),
        "time_local": "10:00",
    }))
    .unwrap();
    let resp = anon
        .signed_post(&t.api_key, "/api/v1/appointments", &body, &[])
        .await;
    assert_eq!(resp.status, 409, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "slot_taken");
    assert_eq!(resp.body["alternatives"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn auto_assign_picks_first_free_resource_then_fails_with_alternatives() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-auto", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();
    let start = tehran_at(sat, 10, 0);

    // Occupy dr at 10:00 with cleaning
    let resp = t
        .owner
        .post(
            "/api/v1/appointments",
            json!({
                "service_id": cat.cleaning,
                "resource_id": cat.dr,
                "customer_phone": "09151110031",
                "start_at": start,
            }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);

    // Voice agent books cleaning at 10:00 without resource -> room
    let body = serde_json::to_vec(&json!({
        "service_id": cat.cleaning,
        "customer_phone": "09151110032",
        "start_at": start,
    }))
    .unwrap();
    let mut anon = app.client();
    let resp = anon
        .signed_post(&t.api_key, "/api/v1/appointments", &body, &[])
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    assert_eq!(resp.body["resource_id"], cat.room.to_string());

    // Both resources busy -> 409 slot_taken + 3 alternatives
    let body = serde_json::to_vec(&json!({
        "service_id": cat.cleaning,
        "customer_phone": "09151110033",
        "start_at": start,
    }))
    .unwrap();
    let resp = anon
        .signed_post(&t.api_key, "/api/v1/appointments", &body, &[])
        .await;
    assert_eq!(resp.status, 409, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "slot_taken");
    let alts = resp.body["alternatives"].as_array().unwrap();
    assert_eq!(alts.len(), 3);
    assert!(alts.iter().all(|s| s["available"] == true));
}

#[tokio::test]
async fn concurrent_booking_same_slot_exactly_one_succeeds() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-race", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();
    let token = t.owner.token.clone().unwrap();

    let mut c1 = Client::with_token(app.router.clone(), &token);
    let mut c2 = Client::with_token(app.router.clone(), &token);
    let body1 = staff_body(&cat, tehran_at(sat, 9, 0), "09151110041");
    let body2 = staff_body(&cat, tehran_at(sat, 9, 0), "09151110042");

    let (r1, r2) = tokio::join!(
        create_appointment(&mut c1, body1, &[]),
        create_appointment(&mut c2, body2, &[])
    );
    let mut statuses = vec![r1.0, r2.0];
    statuses.sort();
    assert_eq!(statuses, vec![201, 409], "first: {r1:?} second: {r2:?}");
    let conflict = if r1.0 == 409 { &r1.1 } else { &r2.1 };
    assert_eq!(conflict["code"], "slot_taken");
    assert_eq!(conflict["alternatives"].as_array().unwrap().len(), 3);

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM appointments WHERE status <> 'cancelled'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn idempotent_booking_replays_and_rejects_different_body() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-idem", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();
    let body = staff_body(&cat, tehran_at(sat, 9, 0), "09151110041");

    let (status, first) = create_appointment(
        &mut t.owner,
        body.clone(),
        &[("idempotency-key", "appt-key-1")],
    )
    .await;
    assert_eq!(status, 201, "{first}");
    let id = first["id"].as_str().unwrap().to_string();

    // exact replay
    let (status, replay) =
        create_appointment(&mut t.owner, body, &[("idempotency-key", "appt-key-1")]).await;
    assert_eq!(status, 201);
    assert_eq!(replay["id"], id);

    // same key, different body -> 422
    let other = staff_body(&cat, tehran_at(sat, 10, 0), "09151110042");
    let (status, resp) =
        create_appointment(&mut t.owner, other, &[("idempotency-key", "appt-key-1")]).await;
    assert_eq!(status, 422, "{resp}");
    assert_eq!(resp["code"], "validation_error");

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM appointments")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn reschedule_versioning_and_conflicts() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-resch", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();

    let (status, first) = create_appointment(
        &mut t.owner,
        staff_body(&cat, tehran_at(sat, 9, 0), "09151110041"),
        &[],
    )
    .await;
    assert_eq!(status, 201, "{first}");
    let id = first["id"].as_str().unwrap().to_string();
    assert_eq!(turbo_version(&first), 1);

    // missing version -> 422
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/appointments/{id}"),
            json!({ "start_at": tehran_at(sat, 10, 0) }),
        )
        .await;
    assert_eq!(resp.status, 422);

    // valid reschedule version 1 -> 2
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/appointments/{id}"),
            json!({ "version": 1, "start_at": tehran_at(sat, 10, 0), "notes": "زمان تغییر کرد" }),
        )
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["version"], 2);
    assert_eq!(
        resp.body["start_at"],
        tehran_at(sat, 10, 0).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );
    assert_eq!(
        resp.body["end_at"],
        tehran_at(sat, 10, 20).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );
    assert_eq!(resp.body["notes"], "زمان تغییر کرد");

    // stale version -> 409 version_conflict
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/appointments/{id}"),
            json!({ "version": 1, "start_at": tehran_at(sat, 11, 0) }),
        )
        .await;
    assert_eq!(resp.status, 409, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "version_conflict");
    assert_eq!(resp.body["current_version"], 2);

    // second appointment at 11:00, then try to move it onto 10:00 -> slot_taken + alternatives
    let (status, second) = create_appointment(
        &mut t.owner,
        staff_body(&cat, tehran_at(sat, 11, 0), "09151110042"),
        &[],
    )
    .await;
    assert_eq!(status, 201, "{second}");
    let second_id = second["id"].as_str().unwrap().to_string();
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/appointments/{second_id}"),
            json!({ "version": 1, "start_at": tehran_at(sat, 10, 0) }),
        )
        .await;
    assert_eq!(resp.status, 409, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "slot_taken");
    assert_eq!(resp.body["alternatives"].as_array().unwrap().len(), 3);

    // resource not linked to the service -> 422
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/appointments/{id}"),
            json!({ "version": 2, "resource_id": cat.room }),
        )
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "validation_error");

    // outside business hours -> 409 slot_taken
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/appointments/{id}"),
            json!({ "version": 2, "start_at": tehran_at(sat, 21, 0) }),
        )
        .await;
    assert_eq!(resp.status, 409, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "slot_taken");

    // missing appointment -> 404
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/appointments/{}", Uuid::now_v7()),
            json!({ "version": 1 }),
        )
        .await;
    assert_eq!(resp.status, 404);
}

fn turbo_version(v: &Value) -> i64 {
    v["version"].as_i64().unwrap()
}

#[tokio::test]
async fn cancel_frees_slot_and_completed_cannot_be_cancelled() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-cancel", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();
    let start = tehran_at(sat, 9, 0);

    let (status, appt) =
        create_appointment(&mut t.owner, staff_body(&cat, start, "09151110041"), &[]).await;
    assert_eq!(status, 201);
    let id = appt["id"].as_str().unwrap().to_string();

    // cancel with reason
    let resp = t
        .owner
        .post(
            &format!("/api/v1/appointments/{id}/cancel"),
            json!({ "reason": "انصراف مشتری" }),
        )
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["status"], "cancelled");
    assert_eq!(resp.body["version"], 2);

    // repeating cancel is idempotent
    let resp = t
        .owner
        .post(&format!("/api/v1/appointments/{id}/cancel"), json!({}))
        .await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["version"], 2);

    // slot is free again: rebook succeeds
    let (status, rebooked) =
        create_appointment(&mut t.owner, staff_body(&cat, start, "09151110042"), &[]).await;
    assert_eq!(status, 201, "{rebooked}");
    let new_id = rebooked["id"].as_str().unwrap().to_string();

    // status endpoint: complete then cancel -> 422
    let resp = t
        .owner
        .post(
            &format!("/api/v1/appointments/{new_id}/status"),
            json!({ "status": "completed" }),
        )
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["status"], "completed");
    let resp = t
        .owner
        .post(&format!("/api/v1/appointments/{new_id}/cancel"), json!({}))
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "validation_error");

    // cancelled appointment cannot change status
    let resp = t
        .owner
        .post(
            &format!("/api/v1/appointments/{id}/status"),
            json!({ "status": "confirmed" }),
        )
        .await;
    assert_eq!(resp.status, 422);

    // invalid status values
    let (status, another) = create_appointment(
        &mut t.owner,
        staff_body(&cat, tehran_at(sat, 10, 0), "09151110043"),
        &[],
    )
    .await;
    assert_eq!(status, 201);
    let another_id = another["id"].as_str().unwrap();
    for bad in ["pending_identity", "cancelled", "bogus"] {
        let resp = t
            .owner
            .post(
                &format!("/api/v1/appointments/{another_id}/status"),
                json!({ "status": bad }),
            )
            .await;
        assert_eq!(resp.status, 422, "status {bad}: {:?}", resp.body);
    }
    let resp = t
        .owner
        .post(
            &format!("/api/v1/appointments/{another_id}/status"),
            json!({ "status": "no_show" }),
        )
        .await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["status"], "no_show");

    // cancel with empty body works too
    let resp = t
        .owner
        .post_raw(&format!("/api/v1/appointments/{another_id}/cancel"), b"")
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
}

#[tokio::test]
async fn list_filters_pagination_and_permissions() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-list", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();
    let sun = sat + Duration::days(1);

    let (status, a1) = create_appointment(
        &mut t.owner,
        staff_body(&cat, tehran_at(sat, 9, 0), "09151110041"),
        &[],
    )
    .await;
    assert_eq!(status, 201);
    let (status, a2) = create_appointment(
        &mut t.owner,
        staff_body(&cat, tehran_at(sat, 10, 0), "09151110042"),
        &[],
    )
    .await;
    assert_eq!(status, 201);
    let (status, a3) = create_appointment(
        &mut t.owner,
        staff_body(&cat, tehran_at(sun, 9, 0), "09151110043"),
        &[],
    )
    .await;
    assert_eq!(status, 201);
    let id1 = a1["id"].as_str().unwrap();
    let id2 = a2["id"].as_str().unwrap();
    let id3 = a3["id"].as_str().unwrap();

    // date range filter on Saturday
    let resp = t
        .owner
        .get(&format!(
            "/api/v1/appointments?date_from={}&date_to={}",
            sat.format("%Y-%m-%d"),
            sat.format("%Y-%m-%d")
        ))
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    let data = resp.body["data"].as_array().unwrap();
    assert_eq!(data.len(), 2);
    assert_eq!(data[0]["id"], id1);
    assert_eq!(data[1]["id"], id2);

    // status filter + resource filter
    let resp = t.owner.get("/api/v1/appointments?status=confirmed").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 3);
    let resp = t
        .owner
        .get(&format!("/api/v1/appointments?resource_id={}", cat.room))
        .await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 0);
    let resp = t.owner.get("/api/v1/appointments?status=bogus").await;
    assert_eq!(resp.status, 422);

    // pagination limit=2
    let resp = t.owner.get("/api/v1/appointments?limit=2").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 2);
    let cursor = resp.body["next_cursor"].as_str().unwrap().to_string();
    let resp = t
        .owner
        .get(&format!("/api/v1/appointments?limit=2&cursor={cursor}"))
        .await;
    let data = resp.body["data"].as_array().unwrap();
    assert_eq!(data.len(), 1);
    assert_eq!(data[0]["id"], id3);
    assert!(resp.body["next_cursor"].is_null());

    // viewer: read-only
    app.create_user(t.tenant_id, "بازدید", "09120000004", Role::Viewer)
        .await;
    let mut viewer = app.client();
    assert_eq!(viewer.login("09120000004", "Demo@12345").await.status, 200);
    let resp = viewer.get("/api/v1/appointments").await;
    assert_eq!(resp.status, 200);
    let resp = viewer.get(&format!("/api/v1/appointments/{id1}")).await;
    assert_eq!(resp.status, 200);
    let (status, _) = create_appointment(
        &mut viewer,
        staff_body(&cat, tehran_at(sun, 11, 0), "09151110044"),
        &[],
    )
    .await;
    assert_eq!(status, 403);
    let resp = viewer
        .patch(
            &format!("/api/v1/appointments/{id1}"),
            json!({ "version": 1, "notes": "x" }),
        )
        .await;
    assert_eq!(resp.status, 403);
    let resp = viewer
        .post(&format!("/api/v1/appointments/{id1}/cancel"), json!({}))
        .await;
    assert_eq!(resp.status, 403);
    let resp = viewer
        .post(
            &format!("/api/v1/appointments/{id1}/status"),
            json!({ "status": "completed" }),
        )
        .await;
    assert_eq!(resp.status, 403);
    let resp = viewer
        .post(
            &format!("/api/v1/appointments/{id1}/identity-link"),
            json!({}),
        )
        .await;
    assert_eq!(resp.status, 403);

    // missing / malformed ids
    let resp = t
        .owner
        .get(&format!("/api/v1/appointments/{}", Uuid::now_v7()))
        .await;
    assert_eq!(resp.status, 404);
    let resp = t.owner.get("/api/v1/appointments/not-a-uuid").await;
    assert_eq!(resp.status, 422);

    // staff can book
    app.create_user(t.tenant_id, "کارمند", "09120000003", Role::Staff)
        .await;
    let mut staff = app.client();
    assert_eq!(staff.login("09120000003", "Demo@12345").await.status, 200);
    let (status, _) = create_appointment(
        &mut staff,
        staff_body(&cat, tehran_at(sun, 11, 0), "09151110045"),
        &[],
    )
    .await;
    assert_eq!(status, 201);
}

#[tokio::test]
async fn booking_validation_errors() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-appt-val", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();

    // missing time
    let (status, body) = create_appointment(
        &mut t.owner,
        json!({ "service_id": cat.checkup, "customer_phone": "09151110041" }),
        &[],
    )
    .await;
    assert_eq!(status, 422, "{body}");
    // bad phone
    let (status, _) = create_appointment(&mut t.owner, json!({ "service_id": cat.checkup, "customer_phone": "123", "start_at": tehran_at(sat, 9, 0) }), &[]).await;
    assert_eq!(status, 422);
    // unknown service
    let (status, body) = create_appointment(&mut t.owner, json!({ "service_id": Uuid::now_v7(), "customer_phone": "09151110041", "start_at": tehran_at(sat, 9, 0) }), &[]).await;
    assert_eq!(status, 422, "{body}");
    // bad jalali date
    let (status, _) = create_appointment(&mut t.owner, json!({ "service_id": cat.checkup, "customer_phone": "09151110041", "jalali_date": "1405-13-40", "time_local": "09:00" }), &[]).await;
    assert_eq!(status, 422);
    // bad time_local
    let (status, _) = create_appointment(&mut t.owner, json!({ "service_id": cat.checkup, "customer_phone": "09151110041", "jalali_date": format_jalali_iso(sat), "time_local": "9:00" }), &[]).await;
    assert_eq!(status, 422);
    // seconds not zero
    let (status, _) = create_appointment(&mut t.owner, json!({ "service_id": cat.checkup, "customer_phone": "09151110041", "start_at": tehran_at(sat, 9, 0) + Duration::seconds(30) }), &[]).await;
    assert_eq!(status, 422);
    // resource not linked to service
    let (status, body) = create_appointment(&mut t.owner, json!({ "service_id": cat.checkup, "resource_id": cat.room, "customer_phone": "09151110041", "start_at": tehran_at(sat, 9, 0) }), &[]).await;
    assert_eq!(status, 422, "{body}");
}

/// Ensure the fixture type is used in a meaningful way (keeps helper available for other tests).
#[allow(dead_code)]
async fn _fixture_type_check(_t: &TenantFixture) {}

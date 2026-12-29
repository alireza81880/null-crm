//! Phase 3 tests: catalog (services, resources, business hours) and availability engine.

mod common;

use chrono::{Duration, NaiveDate, NaiveTime, Utc};
use common::{seed_catalog, TestApp};
use null_crm_server::availability::{local_date_of, local_to_utc};
use null_crm_shared::dto::Role;
use null_crm_shared::jalali::{format_jalali_iso, weekday_index};
use serde_json::json;
use uuid::Uuid;

/// Next Saturday strictly after today (Tehran) — always in the future.
pub fn next_saturday() -> NaiveDate {
    let today = local_date_of(Utc::now());
    let current = i64::from(weekday_index(today));
    let mut add = (7 - current).rem_euclid(7);
    add = if add == 0 { 7 } else { add };
    today + Duration::days(add)
}

#[tokio::test]
async fn services_crud_and_permissions() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-cat", "09120000001").await;
    let mut owner = t.owner;

    let resp = owner
        .post(
            "/api/v1/services",
            json!({ "name": "معاینه عمومی", "duration_min": 20 }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let id = resp.body["id"].as_str().unwrap().to_string();
    assert_eq!(resp.body["duration_min"], 20);
    assert_eq!(resp.body["buffer_min"], 0);
    assert_eq!(resp.body["active"], true);

    // invalid durations / buffer / name
    for bad in [
        json!({ "name": "معاینه", "duration_min": 25 }),
        json!({ "name": "معاینه", "duration_min": 30, "buffer_min": 31 }),
        json!({ "name": "x", "duration_min": 30 }),
    ] {
        let resp = owner.post("/api/v1/services", bad).await;
        assert_eq!(resp.status, 422, "{:?}", resp.body);
        assert_eq!(resp.body["code"], "validation_error");
    }

    let resp = owner
        .patch(
            &format!("/api/v1/services/{id}"),
            json!({ "name": "معاینه تخصصی", "duration_min": 30, "buffer_min": 5 }),
        )
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["name"], "معاینه تخصصی");
    assert_eq!(resp.body["duration_min"], 30);
    assert_eq!(resp.body["buffer_min"], 5);
    assert_eq!(resp.body["active"], true);

    // deactivate (soft delete)
    let resp = owner.delete(&format!("/api/v1/services/{id}")).await;
    assert_eq!(resp.status, 204);
    let resp = owner.get("/api/v1/services").await;
    assert_eq!(resp.body.as_array().unwrap().len(), 1);
    assert_eq!(resp.body[0]["active"], false);

    // staff / viewer cannot manage catalog
    app.create_user(t.tenant_id, "کارمند", "09120000003", Role::Staff)
        .await;
    app.create_user(t.tenant_id, "بازدید", "09120000004", Role::Viewer)
        .await;
    for (phone, expected_get) in [("09120000003", 200), ("09120000004", 200)] {
        let mut c = app.client();
        assert_eq!(c.login(phone, "Demo@12345").await.status, 200);
        let resp = c.get("/api/v1/services").await;
        assert_eq!(resp.status, expected_get);
        let resp = c
            .post(
                "/api/v1/services",
                json!({ "name": "غیرمجاز", "duration_min": 30 }),
            )
            .await;
        assert_eq!(resp.status, 403);
        let resp = c.delete(&format!("/api/v1/services/{id}")).await;
        assert_eq!(resp.status, 403);
    }
}

#[tokio::test]
async fn resources_and_business_hours_validation() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-res", "09120000001").await;

    let resp = t
        .owner
        .post(
            "/api/v1/services",
            json!({ "name": "معاینه عمومی", "duration_min": 20 }),
        )
        .await;
    let service_id = resp.body["id"].as_str().unwrap().to_string();

    // unknown service id -> 422
    let resp = t
        .owner
        .post(
            "/api/v1/resources",
            json!({ "name": "دکتر", "kind": "person", "service_ids": [Uuid::now_v7()] }),
        )
        .await;
    assert_eq!(resp.status, 422);
    assert_eq!(resp.body["code"], "validation_error");

    // invalid kind
    let resp = t
        .owner
        .post(
            "/api/v1/resources",
            json!({ "name": "دکتر", "kind": "robot", "service_ids": [service_id] }),
        )
        .await;
    assert_eq!(resp.status, 422);

    let resp = t
        .owner
        .post(
            "/api/v1/resources",
            json!({ "name": "دکتر رضایی", "kind": "person", "service_ids": [service_id] }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let resource_id = resp.body["id"].as_str().unwrap().to_string();
    assert_eq!(resp.body["kind"], "person");

    // invalid hours
    for bad in [
        json!([{ "weekday": 7, "start_local": "09:00", "end_local": "13:00" }]),
        json!([{ "weekday": 0, "start_local": "13:00", "end_local": "09:00" }]),
        json!([{ "weekday": 0, "start_local": "13:00", "end_local": "13:00" }]),
        json!([{ "weekday": 0, "start_local": "9:00", "end_local": "13:00" }]),
        json!([{ "weekday": 0, "start_local": "09:00", "end_local": "25:00" }]),
    ] {
        let resp = t
            .owner
            .put(&format!("/api/v1/resources/{resource_id}/hours"), bad)
            .await;
        assert_eq!(resp.status, 422, "{:?}", resp.body);
    }

    // valid hours: unsorted input comes back sorted
    let resp = t
        .owner
        .put(
            &format!("/api/v1/resources/{resource_id}/hours"),
            json!([
                { "weekday": 0, "start_local": "15:00", "end_local": "19:00" },
                { "weekday": 0, "start_local": "09:00", "end_local": "13:00" },
                { "weekday": 6, "start_local": "09:00", "end_local": "13:00", "is_closed": true }
            ]),
        )
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    let hours = resp.body.as_array().unwrap();
    assert_eq!(hours.len(), 3);
    assert_eq!(hours[0]["start_local"], "09:00");
    assert_eq!(hours[1]["start_local"], "15:00");
    assert_eq!(hours[2]["is_closed"], true);

    // PUT replaces everything
    let resp = t
        .owner
        .put(
            &format!("/api/v1/resources/{resource_id}/hours"),
            json!([{ "weekday": 1, "start_local": "10:00", "end_local": "12:00" }]),
        )
        .await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body.as_array().unwrap().len(), 1);

    // unknown resource -> 404
    let resp = t
        .owner
        .put(
            &format!("/api/v1/resources/{}/hours", Uuid::now_v7()),
            json!([]),
        )
        .await;
    assert_eq!(resp.status, 404);

    // update resource
    let resp = t
        .owner
        .patch(
            &format!("/api/v1/resources/{resource_id}"),
            json!({ "name": "دکتر سارا رضایی", "kind": "person", "service_ids": [service_id] }),
        )
        .await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["name"], "دکتر سارا رضایی");
}

#[tokio::test]
async fn availability_respects_hours_lunch_break_and_friday() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-avail", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();
    let sat_str = sat.format("%Y-%m-%d").to_string();
    let jalali_sat = format_jalali_iso(sat);

    // checkup (20 min) on dr for Saturday: 09:00-13:00 => 12 slots, 15:00-19:00 => 12 slots
    let resp = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&resource_id={}&date={sat_str}",
            cat.checkup, cat.dr
        ))
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["date"], sat_str);
    assert_eq!(resp.body["jalali_date"], jalali_sat);
    let slots = resp.body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 24, "slots: {slots:?}");
    assert!(slots.iter().all(|s| s["available"] == true));

    // first slot: 09:00 Tehran = 05:30 UTC, end 09:20 local
    let expected_start = local_to_utc(sat, NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    let expected_end = local_to_utc(sat, NaiveTime::from_hms_opt(9, 20, 0).unwrap());
    assert_eq!(
        slots[0]["start_at"],
        expected_start.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );
    assert_eq!(
        slots[0]["end_at"],
        expected_end.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );
    assert_eq!(slots[0]["resource_id"], cat.dr.to_string());

    // last slot starts 18:40 local (ends 19:00)
    let last = slots.last().unwrap();
    assert_eq!(
        last["start_at"],
        local_to_utc(sat, NaiveTime::from_hms_opt(18, 40, 0).unwrap())
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );
    assert_eq!(
        last["end_at"],
        local_to_utc(sat, NaiveTime::from_hms_opt(19, 0, 0).unwrap())
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );

    // lunch break: no slot starts between 13:00 and 15:00 local
    for s in slots {
        let start = chrono::DateTime::parse_from_rfc3339(s["start_at"].as_str().unwrap())
            .unwrap()
            .with_timezone(&null_crm_server::availability::TEHRAN);
        let minutes = start.time().format("%H:%M").to_string();
        assert!(
            !(minutes.as_str() >= "13:00" && minutes.as_str() < "15:00"),
            "slot in lunch break: {minutes}"
        );
    }

    // jalali_date input gives the same result as date
    let resp2 = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&resource_id={}&jalali_date={jalali_sat}",
            cat.checkup, cat.dr
        ))
        .await;
    assert_eq!(resp2.status, 200, "{:?}", resp2.body);
    assert_eq!(resp2.body, resp.body);

    // Friday is closed -> no slots
    let friday = sat + Duration::days(6);
    let resp = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&resource_id={}&date={}",
            cat.checkup,
            cat.dr,
            friday.format("%Y-%m-%d")
        ))
        .await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["slots"].as_array().unwrap().len(), 0);

    // Thursday 09:00-13:00 only -> 12 slots of 20 min
    let thursday = sat + Duration::days(5);
    let resp = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&resource_id={}&date={}",
            cat.checkup,
            cat.dr,
            thursday.format("%Y-%m-%d")
        ))
        .await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["slots"].as_array().unwrap().len(), 12);

    // cleaning (30 min) on room: 8 + 8 = 16 slots
    let resp = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&resource_id={}&date={sat_str}",
            cat.cleaning, cat.room
        ))
        .await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["slots"].as_array().unwrap().len(), 16);
    assert_eq!(resp.body["slots"][0]["resource_id"], cat.room.to_string());

    // without resource_id: slots for all resources of the service (checkup only on dr -> 24)
    let resp = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&date={sat_str}",
            cat.checkup
        ))
        .await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["slots"].as_array().unwrap().len(), 24);

    // validation errors
    let resp = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&date={sat_str}",
            Uuid::now_v7()
        ))
        .await;
    assert_eq!(resp.status, 422);
    let resp = t
        .owner
        .get(&format!("/api/v1/availability?service_id={}", cat.checkup))
        .await;
    assert_eq!(resp.status, 422);
    let resp = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&date={sat_str}&jalali_date={jalali_sat}",
            cat.checkup
        ))
        .await;
    assert_eq!(resp.status, 422);
    // resource not linked to service
    let resp = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&resource_id={}&date={sat_str}",
            cat.checkup, cat.room
        ))
        .await;
    assert_eq!(resp.status, 422);

    // viewer can read availability; anonymous cannot
    app.create_user(t.tenant_id, "بازدید", "09120000004", Role::Viewer)
        .await;
    let mut viewer = app.client();
    assert_eq!(viewer.login("09120000004", "Demo@12345").await.status, 200);
    let resp = viewer
        .get(&format!(
            "/api/v1/availability?service_id={}&date={sat_str}",
            cat.checkup
        ))
        .await;
    assert_eq!(resp.status, 200);

    let mut anon = app.client();
    let resp = anon
        .get(&format!(
            "/api/v1/availability?service_id={}&date={sat_str}",
            cat.checkup
        ))
        .await;
    assert_eq!(resp.status, 401);
}

#[tokio::test]
async fn availability_excludes_booked_slots_and_cancelled_slots_return() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-booked", "09120000001").await;
    let cat = seed_catalog(&mut t.owner).await;
    let sat = next_saturday();
    let sat_str = sat.format("%Y-%m-%d").to_string();
    let at = |h: u32, m: u32| local_to_utc(sat, NaiveTime::from_hms_opt(h, m, 0).unwrap());

    // Book checkup (20m, buffer 0) at 09:00
    let resp = t
        .owner
        .post(
            "/api/v1/appointments",
            json!({
                "service_id": cat.checkup,
                "resource_id": cat.dr,
                "customer_phone": "09151110031",
                "customer_first_name": "زهرا",
                "start_at": at(9, 0),
            }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let first_id = resp.body["id"].as_str().unwrap().to_string();

    // Book cleaning (30m, buffer 10) at 11:00
    let resp = t
        .owner
        .post(
            "/api/v1/appointments",
            json!({
                "service_id": cat.cleaning,
                "resource_id": cat.dr,
                "customer_phone": "09151110032",
                "start_at": at(11, 0),
            }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);

    let resp = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&resource_id={}&date={sat_str}",
            cat.checkup, cat.dr
        ))
        .await;
    let slots = resp.body["slots"].as_array().unwrap();
    let find = |start: chrono::DateTime<Utc>| {
        slots
            .iter()
            .find(|s| {
                chrono::DateTime::parse_from_rfc3339(s["start_at"].as_str().unwrap())
                    .unwrap()
                    .with_timezone(&Utc)
                    == start
            })
            .unwrap()
    };
    // 09:00-09:20 booked
    assert_eq!(find(at(9, 0))["available"], false);
    assert_eq!(find(at(9, 20))["available"], true);
    // 11:00-11:30 booked + 10m buffer => 11:20-11:40 checkup is blocked; 11:40 is free
    assert_eq!(find(at(11, 0))["available"], false);
    assert_eq!(find(at(11, 20))["available"], false);
    assert_eq!(find(at(11, 40))["available"], true);

    // Cancel the 09:00 appointment -> slot becomes available again
    let resp = t
        .owner
        .post(
            &format!("/api/v1/appointments/{first_id}/cancel"),
            json!({ "reason": "انصراف مشتری" }),
        )
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    let resp = t
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&resource_id={}&date={sat_str}",
            cat.checkup, cat.dr
        ))
        .await;
    let slots = resp.body["slots"].as_array().unwrap();
    let slot_9 = slots
        .iter()
        .find(|s| {
            chrono::DateTime::parse_from_rfc3339(s["start_at"].as_str().unwrap())
                .unwrap()
                .with_timezone(&Utc)
                == at(9, 0)
        })
        .unwrap();
    assert_eq!(slot_9["available"], true);
}

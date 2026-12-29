//! Phase 1 tests: health, login/lockout, refresh rotation & reuse detection, logout,
//! users/roles and tenant settings.

mod common;

use chrono::Utc;
use common::{seed_catalog, TestApp, TEST_PASSWORD};
use null_crm_shared::dto::Role;
use serde_json::json;

#[tokio::test]
async fn healthz_and_readyz() {
    let app = TestApp::new().await;
    let mut c = app.client();
    let r = c.get("/healthz").await;
    assert_eq!(r.status, 200);
    let r = c.get("/readyz").await;
    assert_eq!(r.status, 200);
    let r = c.get("/api/v1/healthz").await;
    assert_eq!(r.status, 200);
    let r = c.get("/api/v1/readyz").await;
    assert_eq!(r.status, 200);
}

#[tokio::test]
async fn login_success_sets_refresh_cookie_and_returns_user() {
    let app = TestApp::new().await;
    let tenant_id = app.create_tenant("کلینیک تست", "clinic-t", "clinic").await;
    let user_id = app
        .create_user(tenant_id, "سارا رضایی", "09120000001", Role::Owner)
        .await;

    let mut c = app.client();
    let resp = c.login("09120000001", TEST_PASSWORD).await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["token_type"], "Bearer");
    assert_eq!(resp.body["expires_in"], 900);
    assert!(
        resp.body["access_token"]
            .as_str()
            .unwrap()
            .split('.')
            .count()
            == 3
    );
    assert_eq!(resp.body["user"]["id"], user_id.to_string());
    assert_eq!(resp.body["user"]["tenant_id"], tenant_id.to_string());
    assert_eq!(resp.body["user"]["full_name"], "سارا رضایی");
    assert_eq!(resp.body["user"]["role"], "owner");
    assert_eq!(resp.body["user"]["active"], true);
    assert!(resp.body["user"].get("password_hash").is_none());

    let set_cookie = resp.headers.get("set-cookie").unwrap().to_str().unwrap();
    assert!(set_cookie.starts_with("null_refresh="));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    assert!(set_cookie.contains("Path=/api/v1/auth"));
}

#[tokio::test]
async fn login_wrong_password_returns_problem_json() {
    let app = TestApp::new().await;
    let tenant_id = app.create_tenant("کلینیک تست", "clinic-t", "clinic").await;
    app.create_user(tenant_id, "سارا رضایی", "09120000001", Role::Owner)
        .await;

    let mut c = app.client();
    let resp = c.login("09120000001", "WrongPass123").await;
    assert_eq!(resp.status, 401);
    let ct = resp.headers.get("content-type").unwrap().to_str().unwrap();
    assert!(
        ct.starts_with("application/problem+json"),
        "content-type: {ct}"
    );
    assert_eq!(resp.body["code"], "unauthorized");
    assert_eq!(resp.body["status"], 401);
    assert!(resp.body["title"].is_string());
    assert!(resp.body["type"].is_string());
    assert!(resp.body["trace_id"].is_string());
    // no PII leaked
    let raw = String::from_utf8_lossy(&resp.raw);
    assert!(!raw.contains("09120000001"));
    assert_eq!(
        resp.headers.get("x-trace-id").unwrap().to_str().unwrap(),
        resp.body["trace_id"]
    );

    // unknown phone behaves the same
    let resp = c.login("09129999999", "WrongPass123").await;
    assert_eq!(resp.status, 401);
    assert_eq!(resp.body["code"], "unauthorized");
}

#[tokio::test]
async fn five_failed_logins_lock_account_for_15_minutes() {
    let app = TestApp::new().await;
    let tenant_id = app.create_tenant("کلینیک تست", "clinic-t", "clinic").await;
    let user_id = app
        .create_user(tenant_id, "سارا رضایی", "09120000001", Role::Owner)
        .await;

    let mut c = app.client();
    for i in 1..=5 {
        let resp = c.login("09120000001", "WrongPass123").await;
        assert_eq!(resp.status, 401, "attempt {i}: {:?}", resp.body);
        assert_eq!(resp.body["code"], "unauthorized");
    }
    // 6th attempt with the CORRECT password is still locked -> 429
    let resp = c.login("09120000001", TEST_PASSWORD).await;
    assert_eq!(resp.status, 429, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "rate_limited");
    assert!(resp.headers.get("retry-after").is_some());

    // lock stored in DB as ~15 minutes
    let (count, locked_until): (i32, Option<chrono::DateTime<Utc>>) =
        sqlx::query_as("SELECT failed_login_count, locked_until FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(count, 5);
    let locked = locked_until.expect("locked_until set");
    let diff = (locked - Utc::now()).num_minutes();
    assert!((13..=15).contains(&diff), "lock remaining minutes: {diff}");

    // After the lock expires, a successful login resets the counters.
    sqlx::query("UPDATE users SET locked_until = now() - interval '1 minute' WHERE id = $1")
        .bind(user_id)
        .execute(&app.db)
        .await
        .unwrap();
    let resp = c.login("09120000001", TEST_PASSWORD).await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    let (count, locked_until): (i32, Option<chrono::DateTime<Utc>>) =
        sqlx::query_as("SELECT failed_login_count, locked_until FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(count, 0);
    assert!(locked_until.is_none());
}

#[tokio::test]
async fn login_rate_limit_returns_429() {
    let app = TestApp::new_with(|cfg| cfg.rate_limit_login_per_min = 2).await;
    let mut c = app.client();
    for _ in 0..2 {
        let resp = c.login("09129999999", "WrongPass123").await;
        assert_eq!(resp.status, 401);
    }
    let resp = c.login("09129999999", "WrongPass123").await;
    assert_eq!(resp.status, 429);
    assert_eq!(resp.body["code"], "rate_limited");
    assert!(resp.headers.get("retry-after").is_some());
}

#[tokio::test]
async fn refresh_rotates_token_and_detects_reuse() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-r", "09120000001").await;
    let old_cookie = t.owner.refresh_cookie.clone().unwrap();
    assert!(!old_cookie.is_empty());

    let mut c = app.client();
    c.refresh_cookie = Some(old_cookie.clone());
    let resp = c.post("/api/v1/auth/refresh", json!({})).await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    let new_cookie = c.refresh_cookie.clone().unwrap();
    assert_ne!(new_cookie, old_cookie);
    assert!(resp.body["access_token"].is_string());
    assert_eq!(resp.body["user"]["id"], t.owner_id.to_string());

    // Replaying the OLD rotated token is detected -> 401 and revokes the family.
    let mut attacker = app.client();
    attacker.refresh_cookie = Some(old_cookie.clone());
    let replay = attacker.post("/api/v1/auth/refresh", json!({})).await;
    assert_eq!(replay.status, 401, "{:?}", replay.body);
    assert_eq!(replay.body["code"], "unauthorized");

    // The legitimate new token is now also revoked.
    let mut legit = app.client();
    legit.refresh_cookie = Some(new_cookie);
    let resp = legit.post("/api/v1/auth/refresh", json!({})).await;
    assert_eq!(resp.status, 401, "{:?}", resp.body);
}

#[tokio::test]
async fn logout_invalidates_refresh_token() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-l", "09120000001").await;
    let saved_cookie = t.owner.refresh_cookie.clone().unwrap();
    let mut owner = t.owner;
    let resp = owner.post("/api/v1/auth/logout", json!({})).await;
    assert_eq!(resp.status, 204, "{:?}", resp.body);
    let set_cookie = resp.headers.get("set-cookie").unwrap().to_str().unwrap();
    assert!(
        set_cookie.contains("Max-Age=0"),
        "clear cookie: {set_cookie}"
    );

    let mut c = app.client();
    c.refresh_cookie = Some(saved_cookie);
    let resp = c.post("/api/v1/auth/refresh", json!({})).await;
    assert_eq!(resp.status, 401);
}

#[tokio::test]
async fn me_returns_current_user_and_requires_token() {
    let app = TestApp::new().await;
    let mut t = app.setup_tenant("clinic-me", "09120000001").await;
    let resp = t.owner.get("/api/v1/me").await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["id"], t.owner_id.to_string());
    assert_eq!(resp.body["role"], "owner");
    assert_eq!(resp.body["phone"], "09120000001");

    let mut anon = app.client();
    let resp = anon.get("/api/v1/me").await;
    assert_eq!(resp.status, 401);
    assert_eq!(resp.body["code"], "unauthorized");

    let mut bad = app.client();
    bad.token = Some("not.a.jwt".to_string());
    let resp = bad.get("/api/v1/me").await;
    assert_eq!(resp.status, 401);
}

#[tokio::test]
async fn role_matrix_for_users_management() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-u", "09120000001").await;
    let mut owner = t.owner;

    // owner creates manager, staff, viewer
    let resp = owner
        .post(
            "/api/v1/users",
            json!({ "full_name": "مریم احمدی", "phone": "09120000002", "password": "Pass@12345", "role": "manager" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let resp = owner
        .post(
            "/api/v1/users",
            json!({ "full_name": "نگار کریمی", "phone": "09120000003", "password": "Pass@12345", "role": "staff" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let staff_id = resp.body["id"].as_str().unwrap().to_string();
    let resp = owner
        .post(
            "/api/v1/users",
            json!({ "full_name": "حساب بازدید", "phone": "09120000004", "password": "Pass@12345", "role": "viewer" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);

    // duplicate phone -> 409 duplicate_phone
    let resp = owner
        .post(
            "/api/v1/users",
            json!({ "full_name": "تکراری", "phone": "09120000002", "password": "Pass@12345", "role": "staff" }),
        )
        .await;
    assert_eq!(resp.status, 409);
    assert_eq!(resp.body["code"], "duplicate_phone");

    // invalid phone -> 422
    let resp = owner
        .post(
            "/api/v1/users",
            json!({ "full_name": "نامعتبر", "phone": "12345", "password": "Pass@12345", "role": "staff" }),
        )
        .await;
    assert_eq!(resp.status, 422);
    assert_eq!(resp.body["code"], "validation_error");

    // staff cannot list/create users or read audit
    let mut staff = app.client();
    assert_eq!(staff.login("09120000003", "Pass@12345").await.status, 200);
    let resp = staff.get("/api/v1/users").await;
    assert_eq!(resp.status, 403);
    let resp = staff
        .post(
            "/api/v1/users",
            json!({ "full_name": "کاربر جدید", "phone": "09120000009", "password": "Pass@12345", "role": "staff" }),
        )
        .await;
    assert_eq!(resp.status, 403);
    let resp = staff.get("/api/v1/audit").await;
    assert_eq!(resp.status, 403);

    // viewer cannot write anything
    let mut viewer = app.client();
    assert_eq!(viewer.login("09120000004", "Pass@12345").await.status, 200);
    let resp = viewer
        .post(
            "/api/v1/leads",
            json!({ "phone": "09150000000", "source": "manual" }),
        )
        .await;
    assert_eq!(resp.status, 403);

    // manager can create staff but not owners
    let mut manager = app.client();
    assert_eq!(manager.login("09120000002", "Pass@12345").await.status, 200);
    let resp = manager
        .post(
            "/api/v1/users",
            json!({ "full_name": "کمک‌پذیرش", "phone": "09120000005", "password": "Pass@12345", "role": "staff" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let resp = manager
        .post(
            "/api/v1/users",
            json!({ "full_name": "مالک دوم", "phone": "09120000006", "password": "Pass@12345", "role": "owner" }),
        )
        .await;
    assert_eq!(resp.status, 403);

    // staff cannot change roles
    let resp = staff
        .patch(
            &format!("/api/v1/users/{staff_id}/role"),
            json!({ "role": "manager" }),
        )
        .await;
    assert_eq!(resp.status, 403);
}

#[tokio::test]
async fn last_owner_cannot_be_demoted() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-o", "09120000001").await;
    let mut owner = t.owner;

    let resp = owner
        .patch(
            &format!("/api/v1/users/{}/role", t.owner_id),
            json!({ "role": "manager" }),
        )
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "validation_error");

    // create a second owner, then demotion is allowed
    let resp = owner
        .post(
            "/api/v1/users",
            json!({ "full_name": "مالک دوم", "phone": "09120000007", "password": "Pass@12345", "role": "owner" }),
        )
        .await;
    assert_eq!(resp.status, 201);
    let second_owner_id = resp.body["id"].as_str().unwrap().to_string();
    let resp = owner
        .patch(
            &format!("/api/v1/users/{second_owner_id}/role"),
            json!({ "role": "manager" }),
        )
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["role"], "manager");
}

#[tokio::test]
async fn tenant_get_and_patch_permissions() {
    let app = TestApp::new().await;
    let t = app.setup_tenant("clinic-tn", "09120000001").await;
    let mut owner = t.owner;

    let resp = owner.get("/api/v1/tenant").await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["slug"], "clinic-tn");
    assert_eq!(resp.body["timezone"], "Asia/Tehran");
    assert_eq!(resp.body["settings"]["reminder_hours_before"], 24);

    let resp = owner
        .patch(
            "/api/v1/tenant",
            json!({ "name": "کلینیک لبخند جدید", "settings": { "sms_sender": "NullCRM", "reminder_hours_before": 12 } }),
        )
        .await;
    assert_eq!(resp.status, 200, "{:?}", resp.body);
    assert_eq!(resp.body["name"], "کلینیک لبخند جدید");
    assert_eq!(resp.body["settings"]["sms_sender"], "NullCRM");
    assert_eq!(resp.body["settings"]["reminder_hours_before"], 12);

    // out of range -> 422
    let resp = owner
        .patch(
            "/api/v1/tenant",
            json!({ "settings": { "reminder_hours_before": 0 } }),
        )
        .await;
    assert_eq!(resp.status, 422);

    // manager cannot patch tenant
    let _ = app
        .create_user(t.tenant_id, "مریم", "09120000002", Role::Manager)
        .await;
    let mut manager = app.client();
    assert_eq!(
        manager.login("09120000002", TEST_PASSWORD).await.status,
        200
    );
    let resp = manager
        .patch("/api/v1/tenant", json!({ "name": "تغییر غیرمجاز" }))
        .await;
    assert_eq!(resp.status, 403);

    let _ = seed_catalog(&mut owner).await;
}

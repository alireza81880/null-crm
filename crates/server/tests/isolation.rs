//! Mandatory isolation suite: two tenants, one token per tenant, every cross-tenant
//! read/write must fail with 404 (or 403), and the database itself (RLS with FORCE +
//! NOBYPASSRLS app role) must hide the rows.

mod common;

use axum::http::Method;
use chrono::Utc;
use common::{next_saturday, seed_catalog, tehran_at, TestApp};
use null_crm_shared::dto::Role;
use serde_json::{json, Value};
use uuid::Uuid;

async fn send(
    client: &mut common::Client,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> common::TestResponse {
    let raw = body.map(|b| serde_json::to_vec(&b).unwrap());
    let m = match method {
        "GET" => Method::GET,
        "POST" => Method::POST,
        "PATCH" => Method::PATCH,
        "PUT" => Method::PUT,
        "DELETE" => Method::DELETE,
        _ => panic!("unsupported method"),
    };
    client.send(m, path, raw.as_deref(), &[]).await
}

#[tokio::test]
async fn two_tenants_are_fully_isolated_across_all_endpoints() {
    let app = TestApp::new().await;
    let mut a = app.setup_tenant("iso-a", "09120000001").await;
    let mut b = app.setup_tenant("iso-b", "09120000011").await;
    let sat = next_saturday();

    // --- Tenant B data
    let cat_b = seed_catalog(&mut b.owner).await;
    let resp = b
        .owner
        .post(
            "/api/v1/leads",
            json!({ "phone": "09152220021", "source": "manual", "contact_name": "سرنخ B" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let lead_b = resp.body["id"].as_str().unwrap().to_string();
    let resp = b
        .owner
        .post(
            &format!("/api/v1/leads/{lead_b}/notes"),
            json!({ "body": "یادداشت محرمانه B" }),
        )
        .await;
    assert_eq!(resp.status, 201);
    let resp = b
        .owner
        .post(
            &format!("/api/v1/leads/{lead_b}/stage"),
            json!({ "stage": "contacted" }),
        )
        .await;
    assert_eq!(resp.status, 200);

    let mut b_anon = app.client();
    let call_body = serde_json::to_vec(&json!({
        "caller_phone": "09152220022",
        "started_at": Utc::now(),
        "outcome": "booked",
        "intent": "خرید"
    }))
    .unwrap();
    let resp = b_anon
        .signed_post(&b.api_key, "/api/v1/calls", &call_body, &[])
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let call_b = resp.body["id"].as_str().unwrap().to_string();

    let appt_body = serde_json::to_vec(&json!({
        "service_id": cat_b.checkup,
        "customer_phone": "09152220023",
        "customer_first_name": "سارا",
        "start_at": tehran_at(sat, 10, 0),
    }))
    .unwrap();
    let resp = b_anon
        .signed_post(&b.api_key, "/api/v1/appointments", &appt_body, &[])
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let appt_b = resp.body["id"].as_str().unwrap().to_string();

    let resp = b
        .owner
        .post(
            "/api/v1/webhooks",
            json!({ "url": "https://example.com/b-hook", "events": ["lead.created"] }),
        )
        .await;
    assert_eq!(resp.status, 201);
    let hook_b = resp.body["id"].as_str().unwrap().to_string();
    let manager_b = app
        .create_user(b.tenant_id, "مدیر B", "09120000012", Role::Manager)
        .await;

    // --- Tenant A own data
    let resp = a
        .owner
        .post(
            "/api/v1/leads",
            json!({ "phone": "09151110021", "source": "manual", "contact_name": "سرنخ A" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let lead_a = resp.body["id"].as_str().unwrap().to_string();

    // --- Cross-tenant writes/reads with A's token → 404
    let cross_checks: Vec<(&str, String, Option<Value>)> = vec![
        ("GET", format!("/api/v1/leads/{lead_b}"), None),
        (
            "PATCH",
            format!("/api/v1/leads/{lead_b}"),
            Some(json!({ "contact_name": "دستکاری" })),
        ),
        ("GET", format!("/api/v1/leads/{lead_b}/timeline"), None),
        (
            "POST",
            format!("/api/v1/leads/{lead_b}/stage"),
            Some(json!({ "stage": "won" })),
        ),
        (
            "POST",
            format!("/api/v1/leads/{lead_b}/notes"),
            Some(json!({ "body": "دستکاری" })),
        ),
        ("GET", format!("/api/v1/appointments/{appt_b}"), None),
        (
            "PATCH",
            format!("/api/v1/appointments/{appt_b}"),
            Some(json!({ "version": 1, "notes": "دستکاری" })),
        ),
        (
            "POST",
            format!("/api/v1/appointments/{appt_b}/cancel"),
            Some(json!({})),
        ),
        (
            "POST",
            format!("/api/v1/appointments/{appt_b}/status"),
            Some(json!({ "status": "completed" })),
        ),
        (
            "POST",
            format!("/api/v1/appointments/{appt_b}/identity-link"),
            Some(json!({})),
        ),
        ("GET", format!("/api/v1/calls/{call_b}"), None),
        (
            "PATCH",
            format!("/api/v1/services/{}", cat_b.checkup),
            Some(json!({ "name": "دستکاری", "duration_min": 30 })),
        ),
        (
            "DELETE",
            format!("/api/v1/services/{}", cat_b.checkup),
            None,
        ),
        (
            "PATCH",
            format!("/api/v1/resources/{}", cat_b.dr),
            Some(json!({ "name": "دستکاری", "kind": "person", "service_ids": [] })),
        ),
        (
            "PUT",
            format!("/api/v1/resources/{}/hours", cat_b.dr),
            Some(json!([])),
        ),
        (
            "PATCH",
            format!("/api/v1/users/{manager_b}/role"),
            Some(json!({ "role": "owner" })),
        ),
        ("DELETE", format!("/api/v1/webhooks/{hook_b}"), None),
    ];
    for (method, path, body) in &cross_checks {
        let resp = send(&mut a.owner, method, path, body.clone()).await;
        assert_eq!(
            resp.status, 404,
            "cross-tenant {method} {path} returned {} {:?}",
            resp.status, resp.body
        );
        assert_eq!(
            resp.body["code"], "not_found",
            "problem code for {method} {path}"
        );
        // response must not leak tenant B data
        let raw = String::from_utf8_lossy(&resp.raw);
        assert!(!raw.contains("09152220021"));
        assert!(!raw.contains("سارا"));
    }

    // --- Tenant B data is untouched
    let resp = b.owner.get(&format!("/api/v1/leads/{lead_b}")).await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["contact_name"], "سرنخ B");
    assert_eq!(resp.body["stage"], "contacted");
    let resp = b
        .owner
        .get(&format!("/api/v1/leads/{lead_b}/timeline"))
        .await;
    assert_eq!(
        resp.body
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == "note")
            .count(),
        1
    );
    let resp = b.owner.get(&format!("/api/v1/appointments/{appt_b}")).await;
    assert_eq!(resp.body["status"], "pending_identity");
    let resp = b.owner.get("/api/v1/users").await;
    let roles: Vec<&str> = resp
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["role"].as_str().unwrap())
        .collect();
    assert!(roles.contains(&"manager"));
    assert!(!roles.contains(&"owner") || roles.iter().filter(|r| **r == "owner").count() == 1);
    let resp = b.owner.get("/api/v1/webhooks").await;
    assert_eq!(resp.body[0]["active"], true);
    let resp = b.owner.get("/api/v1/services").await;
    assert_eq!(resp.body.as_array().unwrap().len(), 2);
    assert!(resp
        .body
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["active"] == true));

    // --- Tenant A lists never include tenant B data
    let resp = a.owner.get("/api/v1/leads").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 1);
    assert_eq!(resp.body["data"][0]["id"], lead_a.as_str());

    let resp = a.owner.get("/api/v1/leads?q=09152220021").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 0);
    let resp = a.owner.get("/api/v1/leads?q=سرنخ%20B").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 0);

    for path in [
        "/api/v1/appointments",
        "/api/v1/calls",
        "/api/v1/services",
        "/api/v1/resources",
        "/api/v1/webhooks",
    ] {
        let resp = a.owner.get(path).await;
        assert_eq!(resp.status, 200, "{path}: {:?}", resp.body);
        assert_eq!(
            resp.body
                .as_array()
                .unwrap_or_else(|| resp.body["data"].as_array().unwrap())
                .len(),
            0,
            "{path} leaked: {:?}",
            resp.body
        );
    }

    // audit of A contains no B entity ids
    let resp = a.owner.get("/api/v1/audit").await;
    assert_eq!(resp.status, 200);
    let raw = String::from_utf8_lossy(&resp.raw);
    assert!(!raw.contains(&lead_b));
    assert!(!raw.contains(&appt_b));
    assert!(!raw.contains(&call_b));

    // stats of A are zero for calls/appointments
    let resp = a.owner.get("/api/v1/stats/overview").await;
    assert_eq!(resp.body["calls_total"], 0);
    assert_eq!(resp.body["appointments_created"], 0);
    assert_eq!(resp.body["leads_new"], 1);

    // availability of B's service with A's token -> 422 (not found in A)
    let resp = a
        .owner
        .get(&format!(
            "/api/v1/availability?service_id={}&date={}",
            cat_b.checkup,
            sat.format("%Y-%m-%d")
        ))
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);

    // B's API key cannot attach A's lead to a call
    let body = serde_json::to_vec(&json!({
        "caller_phone": "09152220024",
        "started_at": Utc::now(),
        "outcome": "lead_created",
        "lead_id": lead_a,
    }))
    .unwrap();
    let resp = b_anon
        .signed_post(&b.api_key, "/api/v1/calls", &body, &[])
        .await;
    assert_eq!(resp.status, 422, "{:?}", resp.body);
    assert_eq!(resp.body["code"], "validation_error");

    // A's API key creates a call in A, invisible to B
    let mut a_anon = app.client();
    let body = serde_json::to_vec(&json!({
        "caller_phone": "09151110025",
        "started_at": Utc::now(),
        "outcome": "faq",
        "intent": "آدرس"
    }))
    .unwrap();
    let resp = a_anon
        .signed_post(&a.api_key, "/api/v1/calls", &body, &[])
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let call_a = resp.body["id"].as_str().unwrap().to_string();

    let resp = b.owner.get("/api/v1/calls").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 1);
    assert_eq!(resp.body["data"][0]["id"], call_b.as_str());
    let resp = b.owner.get(&format!("/api/v1/calls/{call_a}")).await;
    assert_eq!(resp.status, 404);
}

#[tokio::test]
async fn x_tenant_id_header_is_ignored() {
    let app = TestApp::new().await;
    let a = app.setup_tenant("hdr-a", "09120000001").await;
    let b = app.setup_tenant("hdr-b", "09120000011").await;
    let mut a_owner = a.owner.clone();

    let resp = b
        .owner
        .clone()
        .post(
            "/api/v1/leads",
            json!({ "phone": "09152220021", "source": "manual", "contact_name": "سرنخ B" }),
        )
        .await;
    assert_eq!(resp.status, 201);

    // A asks for tenant B using the header → still gets only A's data
    let b_id_str = b.tenant_id.to_string();
    let header = [("X-Tenant-ID", b_id_str.as_str())];
    let resp = a_owner.get_with("/api/v1/leads", &header).await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 0);

    let resp = a_owner.get_with("/api/v1/tenant", &header).await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body["id"], a.tenant_id.to_string());
    assert_eq!(resp.body["slug"], "hdr-a");

    // Creating a lead while sending the header creates it in A, not B
    let resp = a_owner
        .post_with(
            "/api/v1/leads",
            json!({ "phone": "09151110021", "source": "manual", "contact_name": "سرنخ A" }),
            &header,
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);

    let mut b_owner = b.owner;
    let resp = b_owner.get("/api/v1/leads").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 1);
    assert_eq!(resp.body["data"][0]["contact_name"], "سرنخ B");
    let resp = a_owner.get("/api/v1/leads").await;
    assert_eq!(resp.body["data"].as_array().unwrap().len(), 1);
    assert_eq!(resp.body["data"][0]["contact_name"], "سرنخ A");
}

#[tokio::test]
async fn database_enforces_rls_for_app_role() {
    let app = TestApp::new().await;
    let a = app.setup_tenant("rls-a", "09120000001").await;
    let b = app.setup_tenant("rls-b", "09120000011").await;

    // B creates a lead and a service through its API
    let resp = b
        .owner
        .clone()
        .post(
            "/api/v1/leads",
            json!({ "phone": "09152220021", "source": "manual", "contact_name": "راز B" }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);
    let lead_b: Uuid = resp.body["id"].as_str().unwrap().parse().unwrap();
    let resp = b
        .owner
        .clone()
        .post(
            "/api/v1/services",
            json!({ "name": "خدمت B", "duration_min": 30 }),
        )
        .await;
    assert_eq!(resp.status, 201, "{:?}", resp.body);

    // App role is NOSUPERUSER + NOBYPASSRLS
    let (is_super, bypass): (bool, bool) = sqlx::query_as(
        "SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = 'null_crm_app'",
    )
    .fetch_one(&app.db)
    .await
    .unwrap();
    assert!(!is_super);
    assert!(!bypass);

    // Every domain table has RLS enabled and forced
    let tables = [
        "tenants",
        "users",
        "refresh_tokens",
        "api_keys",
        "leads",
        "lead_notes",
        "services",
        "resources",
        "business_hours",
        "appointments",
        "calls",
        "identity_tokens",
        "idempotency_keys",
        "audit_log",
        "webhooks",
        "jobs",
        "sms_outbox",
    ];
    for table in tables {
        let (enabled, forced): (bool, bool) = sqlx::query_as(
            "SELECT relrowsecurity, relforcerowsecurity FROM pg_class WHERE relname = $1 AND relkind = 'r'",
        )
        .bind(table)
        .fetch_one(&app.db)
        .await
        .unwrap_or_else(|e| panic!("table {table} missing: {e}"));
        assert!(enabled, "RLS not enabled on {table}");
        assert!(forced, "RLS not forced on {table}");
    }

    // Without tenant context the app role sees nothing
    let leads: i64 = sqlx::query_scalar("SELECT count(*) FROM leads")
        .fetch_one(&app.state.pool)
        .await
        .unwrap();
    assert_eq!(leads, 0);
    let services: i64 = sqlx::query_scalar("SELECT count(*) FROM services")
        .fetch_one(&app.state.pool)
        .await
        .unwrap();
    assert_eq!(services, 0);
    let tenants: i64 = sqlx::query_scalar("SELECT count(*) FROM tenants")
        .fetch_one(&app.state.pool)
        .await
        .unwrap();
    assert_eq!(tenants, 0);

    // With tenant A context: only A's rows are visible, B's row is invisible
    let mut tx = null_crm_server::db::begin_tenant(&app.state.pool, a.tenant_id)
        .await
        .unwrap();
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM leads")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(visible, 0);
    let found: i64 = sqlx::query_scalar("SELECT count(*) FROM leads WHERE id = $1")
        .bind(lead_b)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(found, 0);
    let tenants_visible: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tenants")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(tenants_visible, vec![a.tenant_id]);

    // Inserting a row for tenant B while context is A is rejected by the WITH CHECK policy
    let insert = sqlx::query(
        "INSERT INTO services (id, tenant_id, name, duration_min, buffer_min, active, created_at) \
         VALUES ($1, $2, 'hack', 30, 0, true, now())",
    )
    .bind(Uuid::now_v7())
    .bind(b.tenant_id)
    .execute(&mut *tx)
    .await;
    assert!(
        insert.is_err(),
        "cross-tenant insert must be blocked by RLS"
    );
    tx.rollback().await.unwrap();

    // audit_log is append-only for the app role
    let mut tx = null_crm_server::db::begin_tenant(&app.state.pool, a.tenant_id)
        .await
        .unwrap();
    let update = sqlx::query("UPDATE audit_log SET action = 'tampered'")
        .execute(&mut *tx)
        .await;
    assert!(update.is_err(), "app role must not update audit_log");
    let delete = sqlx::query("DELETE FROM audit_log").execute(&mut *tx).await;
    assert!(delete.is_err(), "app role must not delete audit_log");
    tx.rollback().await.unwrap();
}

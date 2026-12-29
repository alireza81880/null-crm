//! Voice-agent demo simulator.
//!
//! Signs requests like the real voice agent (API key + HMAC) and exercises:
//! POST /calls, GET /availability, POST /appointments, and (optionally) reads the dev SMS
//! outbox to print the one-time identity link.
//!
//! Usage:
//!   demo-sim --api http://localhost:8080 --api-key <raw key> --scenario all
//!   demo-sim --api http://localhost:8080 --api-key <raw key> --scenario booked \
//!             --owner-phone 09120000001 --owner-password Demo@12345
//!
//! Scenarios: booked | lead | transferred | faq | missed | all

use chrono::{Duration, Utc};
use null_crm_server::auth::canonical_signature;
use null_crm_server::crypto::hmac_sha256_hex;
use null_crm_shared::jalali::gregorian_to_jalali;
use serde_json::{json, Value};

fn flag(args: &[String], name: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(item) = iter.next() {
        if item == name {
            return iter.next().cloned();
        }
    }
    None
}

struct Api {
    base: String,
    api_key: String,
    http: reqwest::Client,
}

impl Api {
    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base.trim_end_matches('/'), path)
    }

    async fn signed_post(&self, path: &str, body: &Value) -> Result<(u16, Value), String> {
        let body_bytes = serde_json::to_vec(body).map_err(|e| e.to_string())?;
        let timestamp = Utc::now().timestamp().to_string();
        let canonical = canonical_signature("POST", path, &timestamp, &body_bytes);
        let signature = hmac_sha256_hex(self.api_key.as_bytes(), canonical.as_bytes());
        let resp = self
            .http
            .post(self.url(path))
            .header("content-type", "application/json")
            .header("x-api-key", &self.api_key)
            .header("x-null-timestamp", &timestamp)
            .header("x-null-signature", &signature)
            .body(body_bytes)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let text = resp.text().await.map_err(|e| e.to_string())?;
        let json = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
        Ok((status, json))
    }

    async fn post_json(
        &self,
        path: &str,
        body: &Value,
        token: Option<&str>,
    ) -> Result<(u16, Value), String> {
        let mut req = self
            .http
            .post(self.url(path))
            .header("content-type", "application/json");
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        let resp = req.json(body).send().await.map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let text = resp.text().await.map_err(|e| e.to_string())?;
        let json = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
        Ok((status, json))
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let base = flag(&args, "--api").unwrap_or_else(|| "http://localhost:8080".to_string());
    let api_key = match flag(&args, "--api-key") {
        Some(k) => k,
        None => {
            eprintln!("error: --api-key is required");
            std::process::exit(1);
        }
    };
    let scenario = flag(&args, "--scenario").unwrap_or_else(|| "all".to_string());
    let api = Api {
        base,
        api_key,
        http: reqwest::Client::new(),
    };

    let scenarios: Vec<&str> = if scenario == "all" {
        vec!["faq", "lead", "transferred", "missed", "booked"]
    } else {
        vec![scenario.as_str()]
    };

    for item in scenarios {
        if let Err(e) = run_scenario(&api, item, &args).await {
            eprintln!("scenario '{item}' failed: {e}");
            std::process::exit(1);
        }
    }
}

fn random_phone() -> String {
    let n = Utc::now().timestamp_subsec_nanos() % 1_0000_0000;
    format!("0915{:07}", n % 10_000_000)
}

async fn run_scenario(api: &Api, scenario: &str, args: &[String]) -> Result<(), String> {
    let now = Utc::now();
    match scenario {
        "faq" => {
            let body = json!({
                "caller_phone": random_phone(),
                "started_at": now,
                "duration_sec": 35,
                "intent": "ساعات کاری",
                "outcome": "faq",
                "summary": "تماس‌گیرنده ساعات کاری و آدرس را پرسید.",
                "agent_version": "demo-sim-0.1"
            });
            let (status, resp) = api.signed_post("/api/v1/calls", &body).await?;
            println!("[faq] POST /api/v1/calls -> {status} {resp}");
        }
        "lead" => {
            let phone = random_phone();
            let body = json!({
                "caller_phone": phone,
                "started_at": now,
                "duration_sec": 84,
                "intent": "هزینه جرم‌گیری",
                "outcome": "lead_created",
                "summary": "سؤال درباره هزینه جرم‌گیری؛ درخواست پیگیری دارد.",
                "agent_version": "demo-sim-0.1"
            });
            let (status, resp) = api.signed_post("/api/v1/calls", &body).await?;
            println!("[lead] POST /api/v1/calls -> {status} {resp}");
            let call_id = resp.get("id").cloned().unwrap_or(Value::Null);
            let lead_body = json!({
                "phone": phone,
                "source": "voice_call",
                "contact_name": "مهمان تماس صوتی",
                "tags": ["تماس صوتی"],
                "call_id": if call_id.is_null() { Value::Null } else { call_id },
            });
            let (status, resp) = api.signed_post("/api/v1/leads", &lead_body).await?;
            println!("[lead] POST /api/v1/leads -> {status} {resp}");
        }
        "transferred" => {
            let body = json!({
                "caller_phone": random_phone(),
                "started_at": now,
                "duration_sec": 52,
                "intent": "درد شدید دندان",
                "outcome": "transferred",
                "summary": "درد شدید دندان؛ تماس به اپراتور انسانی منتقل شد.",
                "agent_version": "demo-sim-0.1"
            });
            let (status, resp) = api.signed_post("/api/v1/calls", &body).await?;
            println!("[transferred] POST /api/v1/calls -> {status} {resp}");
        }
        "missed" => {
            let body = json!({
                "caller_phone": random_phone(),
                "started_at": now,
                "duration_sec": 0,
                "intent": "تماس بی‌پاسخ",
                "outcome": "missed",
                "summary": "تماس پاسخ داده نشد.",
                "agent_version": "demo-sim-0.1"
            });
            let (status, resp) = api.signed_post("/api/v1/calls", &body).await?;
            println!("[missed] POST /api/v1/calls -> {status} {resp}");
        }
        "booked" => {
            // Find the first active service through the voice-agent API: we need a staff token
            // only for discovery; in demo mode we log in with the owner credentials.
            let owner_phone =
                flag(args, "--owner-phone").unwrap_or_else(|| "09120000001".to_string());
            let owner_password =
                flag(args, "--owner-password").unwrap_or_else(|| "Demo@12345".to_string());
            let (status, login) = api
                .post_json(
                    "/api/v1/auth/login",
                    &json!({ "phone": owner_phone, "password": owner_password }),
                    None,
                )
                .await?;
            if status != 200 {
                return Err(format!("owner login failed: {status} {login}"));
            }
            let token = login
                .get("access_token")
                .and_then(|v| v.as_str())
                .ok_or("login response has no access_token")?
                .to_string();

            let services: Value = api
                .http
                .get(api.url("/api/v1/services"))
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| e.to_string())?
                .json()
                .await
                .map_err(|e| e.to_string())?;
            let service_id = services
                .as_array()
                .and_then(|arr| arr.iter().find(|s| s["active"] == true))
                .and_then(|s| s["id"].as_str())
                .ok_or("no active service found")?
                .to_string();

            // Tomorrow (Jalali)
            let tomorrow = (now + Duration::days(1)).date_naive();
            let (jy, jm, jd) = gregorian_to_jalali(tomorrow);
            let jalali_date = format!("{jy:04}-{jm:02}-{jd:02}");

            // 10:00 local is 06:30 UTC (Asia/Tehran, UTC+03:30)
            let (avail_status, avail) = {
                let url = api.url(&format!(
                    "/api/v1/availability?service_id={}&jalali_date={}&resource_id=",
                    service_id, jalali_date
                ));
                let resp = api
                    .http
                    .get(url)
                    .bearer_auth(&token)
                    .send()
                    .await
                    .map_err(|e| e.to_string())?;
                let s = resp.status().as_u16();
                let v: Value = resp.json().await.unwrap_or(Value::Null);
                (s, v)
            };
            println!(
                "[booked] GET /api/v1/availability?jalali_date={jalali_date} -> {avail_status}"
            );
            let slot = avail
                .get("slots")
                .and_then(|s| s.as_array())
                .and_then(|arr| arr.iter().find(|s| s["available"] == true))
                .and_then(|s| s["start_at"].as_str())
                .ok_or_else(|| format!("no available slot found: {avail}"))?
                .to_string();
            println!("[booked] chosen slot start_at={slot}");

            let phone = random_phone();
            let body = json!({
                "service_id": service_id,
                "customer_phone": phone,
                "customer_first_name": "مریم",
                "start_at": slot
            });
            let (status, resp) = api.signed_post("/api/v1/appointments", &body).await?;
            println!("[booked] POST /api/v1/appointments (voice agent) -> {status} {resp}");
            if status != 201 {
                return Err(format!("booking failed: {status} {resp}"));
            }

            // Show the magic link from the dev SMS outbox.
            let outbox = api
                .http
                .get(api.url("/api/v1/dev/sms-outbox"))
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let outbox: Value = outbox.json().await.unwrap_or(Value::Null);
            if let Some(first) = outbox.as_array().and_then(|a| a.first()) {
                println!(
                    "[booked] SMS console: {}",
                    first["body"].as_str().unwrap_or("")
                );
            }
        }
        other => return Err(format!("unknown scenario '{other}'")),
    }
    // Reference DayOfYear usage so the Datelike import is meaningful.
    let _ = now.timestamp().to_string();
    Ok(())
}

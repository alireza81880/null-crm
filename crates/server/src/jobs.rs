//! Background jobs (Postgres-backed, no Redis):
//! - webhook_delivery: 5 attempts with backoff (default 10s, 1m, 10m, 1h, 6h)
//! - reminder_sms: 24h (per-tenant) before confirmed appointments
//! - token_cleanup: expired identity tokens / idempotency records

use chrono::Utc;
use null_crm_shared::mask_phone;
use sqlx::Row;
use uuid::Uuid;

use crate::auth::canonical_signature;
use crate::crypto::hmac_sha256_hex;
use crate::sms::enqueue_sms;
use crate::state::AppState;

pub const MAX_WEBHOOK_ATTEMPTS: i32 = 5;

/// Spawn the background worker loop.
pub fn spawn_worker(state: AppState) {
    tokio::spawn(async move {
        let poll = std::time::Duration::from_millis(state.cfg.job_poll_ms.max(50));
        let mut interval = tokio::time::interval(poll);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let ticks_per_minute = (60_000 / poll.as_millis().max(1)).max(1) as u64;
        let mut tick: u64 = 0;
        loop {
            interval.tick().await;
            if let Err(e) = run_due_jobs(&state).await {
                tracing::error!(error = %e, "webhook job worker error");
            }
            if tick.is_multiple_of(ticks_per_minute) {
                if let Err(e) = run_reminders(&state).await {
                    tracing::error!(error = %e, "reminder job error");
                }
                if let Err(e) = run_cleanup(&state).await {
                    tracing::error!(error = %e, "cleanup job error");
                }
            }
            tick += 1;
        }
    });
}

/// Claim and execute due jobs. Returns the number processed.
pub async fn run_due_jobs(state: &AppState) -> Result<usize, String> {
    let rows = sqlx::query(
        "WITH due AS ( \
            SELECT id FROM jobs WHERE status = 'pending' AND run_at <= now() \
            ORDER BY run_at, id LIMIT 20 FOR UPDATE SKIP LOCKED \
         ) \
         UPDATE jobs j SET status = 'processing', updated_at = now() \
         FROM due WHERE j.id = due.id \
         RETURNING j.id, j.tenant_id, j.kind, j.payload, j.attempts",
    )
    .fetch_all(&state.admin_pool)
    .await
    .map_err(|e| format!("claim jobs: {e}"))?;

    let mut processed = 0usize;
    for row in rows {
        let id: Uuid = row.get("id");
        let tenant_id: Uuid = row.get("tenant_id");
        let kind: String = row.get("kind");
        let payload: serde_json::Value = row.get("payload");
        let attempts: i32 = row.get("attempts");
        processed += 1;

        match kind.as_str() {
            "webhook_delivery" => {
                deliver_webhook(state, id, tenant_id, payload, attempts).await?;
            }
            other => {
                tracing::warn!(kind = %other, job_id = %id, "unknown job kind; marking done");
                sqlx::query("UPDATE jobs SET status = 'done', updated_at = now() WHERE id = $1")
                    .bind(id)
                    .execute(&state.admin_pool)
                    .await
                    .map_err(|e| format!("finish unknown job: {e}"))?;
            }
        }
    }
    Ok(processed)
}

async fn deliver_webhook(
    state: &AppState,
    job_id: Uuid,
    tenant_id: Uuid,
    payload: serde_json::Value,
    attempts: i32,
) -> Result<(), String> {
    let webhook_id = payload
        .get("webhook_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok());
    let event = payload
        .get("event")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    // Read webhook (url + decrypted secret) inside the tenant context.
    let mut tx = crate::db::begin_tenant(&state.pool, tenant_id)
        .await
        .map_err(|e| format!("tenant tx: {e}"))?;
    let webhook: Option<(String, Vec<u8>, bool)> = match webhook_id {
        Some(wid) => sqlx::query_as("SELECT url, secret_enc, active FROM webhooks WHERE id = $1")
            .bind(wid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| format!("load webhook: {e}"))?,
        None => None,
    };
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;

    let Some((url, secret_enc, active)) = webhook else {
        finish_job(state, job_id, "done", None, None).await?;
        return Ok(());
    };
    if !active || event.is_empty() {
        finish_job(state, job_id, "done", None, None).await?;
        return Ok(());
    }
    let secret = match state.cipher.decrypt_str(&secret_enc) {
        Ok(s) => s,
        Err(_) => {
            finish_job(
                state,
                job_id,
                "failed",
                Some("cannot decrypt webhook secret"),
                None,
            )
            .await?;
            return Ok(());
        }
    };

    let body = serde_json::json!({
        "event": payload.get("event").cloned().unwrap_or(serde_json::Value::Null),
        "at": payload.get("at").cloned().unwrap_or(serde_json::Value::Null),
        "data": payload.get("data").cloned().unwrap_or(serde_json::Value::Null),
    });
    let body_bytes = serde_json::to_vec(&body).map_err(|e| format!("serialize body: {e}"))?;
    let timestamp = Utc::now().timestamp().to_string();
    let path = reqwest::Url::parse(&url)
        .map(|u| u.path().to_string())
        .unwrap_or_else(|_| "/".to_string());
    let canonical = canonical_signature("POST", &path, &timestamp, &body_bytes);
    let signature = hmac_sha256_hex(secret.as_bytes(), canonical.as_bytes());

    let result = state
        .http
        .post(&url)
        .header("content-type", "application/json")
        .header("user-agent", "null-crm-webhook/0.1")
        .header("x-null-event", &event)
        .header("x-null-delivery", job_id.to_string())
        .header("x-null-timestamp", &timestamp)
        .header("x-null-signature", &signature)
        .body(body_bytes)
        .send()
        .await;

    match result {
        Ok(resp) if resp.status().is_success() => {
            finish_job(state, job_id, "done", None, None).await?;
        }
        Ok(resp) => {
            let err = format!("webhook responded with status {}", resp.status().as_u16());
            schedule_retry(state, job_id, attempts, &err).await?;
        }
        Err(e) => {
            schedule_retry(state, job_id, attempts, &format!("request failed: {e}")).await?;
        }
    }
    Ok(())
}

async fn finish_job(
    state: &AppState,
    job_id: Uuid,
    status: &str,
    last_error: Option<&str>,
    run_at: Option<chrono::DateTime<Utc>>,
) -> Result<(), String> {
    sqlx::query(
        "UPDATE jobs SET status = $2, last_error = $3, run_at = COALESCE($4, run_at), updated_at = now() WHERE id = $1",
    )
    .bind(job_id)
    .bind(status)
    .bind(last_error)
    .bind(run_at)
    .execute(&state.admin_pool)
    .await
    .map_err(|e| format!("update job: {e}"))?;
    Ok(())
}

async fn schedule_retry(
    state: &AppState,
    job_id: Uuid,
    attempts: i32,
    error: &str,
) -> Result<(), String> {
    let next_attempt = attempts + 1;
    let error_short: String = error.chars().take(500).collect();
    if next_attempt >= MAX_WEBHOOK_ATTEMPTS {
        sqlx::query(
            "UPDATE jobs SET status = 'failed', attempts = $2, last_error = $3, updated_at = now() WHERE id = $1",
        )
        .bind(job_id)
        .bind(next_attempt)
        .bind(&error_short)
        .execute(&state.admin_pool)
        .await
        .map_err(|e| format!("fail job: {e}"))?;
        return Ok(());
    }
    let backoff = state
        .cfg
        .webhook_backoff_secs
        .get(next_attempt as usize - 1)
        .copied()
        .unwrap_or(60) as i64;
    let run_at = Utc::now() + chrono::Duration::seconds(backoff);
    sqlx::query(
        "UPDATE jobs SET status = 'pending', attempts = $2, last_error = $3, run_at = $4, updated_at = now() WHERE id = $1",
    )
    .bind(job_id)
    .bind(next_attempt)
    .bind(&error_short)
    .bind(run_at)
    .execute(&state.admin_pool)
    .await
    .map_err(|e| format!("retry job: {e}"))?;
    Ok(())
}

/// Send reminder SMS for confirmed appointments whose start is within the tenant's
/// reminder window (reminder_hours_before, default 24h).
pub async fn run_reminders(state: &AppState) -> Result<u64, String> {
    let tenants: Vec<(Uuid, serde_json::Value)> =
        sqlx::query_as("SELECT id, settings FROM tenants ORDER BY created_at")
            .fetch_all(&state.admin_pool)
            .await
            .map_err(|e| format!("list tenants: {e}"))?;

    let mut sent = 0u64;
    for (tenant_id, settings) in tenants {
        let hours = settings
            .get("reminder_hours_before")
            .and_then(|v| v.as_i64())
            .unwrap_or(24)
            .clamp(1, 72) as i32;
        let mut tx = crate::db::begin_tenant(&state.pool, tenant_id)
            .await
            .map_err(|e| format!("tenant tx: {e}"))?;
        let due: Vec<(Uuid, String, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
            "SELECT id, customer_phone, lower(slot) FROM appointments \
             WHERE status = 'confirmed' AND reminder_sent_at IS NULL \
               AND lower(slot) > now() + make_interval(hours => $1) \
               AND lower(slot) <= now() + make_interval(hours => $1) + interval '10 minutes' \
             ORDER BY lower(slot) LIMIT 100",
        )
        .bind(hours)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| format!("load due reminders: {e}"))?;

        for (appt_id, phone, start_at) in due {
            let local = crate::availability::utc_to_local(start_at);
            let body = format!(
                "Null CRM: یادآوری نوبت شما فردا ساعت {} — {}",
                local.format("%H:%M"),
                null_crm_shared::jalali::format_jalali_persian(local.date_naive())
            );
            enqueue_sms(&mut tx, tenant_id, &phone, &body, "reminder")
                .await
                .map_err(|e| format!("enqueue reminder: {e}"))?;
            sqlx::query("UPDATE appointments SET reminder_sent_at = now() WHERE id = $1")
                .bind(appt_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| format!("mark reminder: {e}"))?;
            tracing::info!(target: "sms", appointment_id = %appt_id, phone = %mask_phone(&phone), "reminder SMS queued");
            sent += 1;
        }
        tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    }
    Ok(sent)
}

/// Delete expired identity tokens, idempotency records and old refresh tokens.
pub async fn run_cleanup(state: &AppState) -> Result<u64, String> {
    let mut total = 0u64;
    let r1 =
        sqlx::query("DELETE FROM identity_tokens WHERE expires_at < now() - interval '7 days'")
            .execute(&state.admin_pool)
            .await
            .map_err(|e| format!("cleanup identity tokens: {e}"))?;
    total += r1.rows_affected();
    let r2 = sqlx::query("DELETE FROM idempotency_keys WHERE expires_at < now()")
        .execute(&state.admin_pool)
        .await
        .map_err(|e| format!("cleanup idempotency keys: {e}"))?;
    total += r2.rows_affected();
    let r3 = sqlx::query("DELETE FROM refresh_tokens WHERE expires_at < now() - interval '7 days'")
        .execute(&state.admin_pool)
        .await
        .map_err(|e| format!("cleanup refresh tokens: {e}"))?;
    total += r3.rows_affected();
    Ok(total)
}

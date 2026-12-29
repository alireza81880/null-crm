//! Dashboard statistics computed with real SQL inside the tenant context.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::response::Response;
use chrono::{Duration, Utc};
use null_crm_shared::dto::{IntentCount, StatsOverview};

use crate::auth::AuthUser;
use crate::availability::{local_date_of, tehran_day_start};
use crate::db;
use crate::error::ApiError;
use crate::state::AppState;

pub async fn stats_overview(
    State(state): State<AppState>,
    user: AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let range = params
        .get("range")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("today");
    if !matches!(range, "today" | "7d" | "30d") {
        return Err(ApiError::validation(
            "بازه زمانی باید today، 7d یا 30d باشد",
        ));
    }
    let today = local_date_of(Utc::now());
    let start_date = match range {
        "today" => today,
        "7d" => today - Duration::days(6),
        _ => today - Duration::days(29),
    };
    let start = tehran_day_start(start_date);

    let mut tx = db::begin_tenant(&state.pool, user.tenant_id).await?;

    let calls_total: i64 = sqlx::query_scalar("SELECT count(*) FROM calls WHERE created_at >= $1")
        .bind(start)
        .fetch_one(&mut *tx)
        .await?;
    let calls_missed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM calls WHERE created_at >= $1 AND outcome = 'missed'",
    )
    .bind(start)
    .fetch_one(&mut *tx)
    .await?;
    let calls_action: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM calls WHERE created_at >= $1 \
         AND outcome IN ('booked', 'lead_created', 'transferred')",
    )
    .bind(start)
    .fetch_one(&mut *tx)
    .await?;
    let appointments_created: i64 =
        sqlx::query_scalar("SELECT count(*) FROM appointments WHERE created_at >= $1")
            .bind(start)
            .fetch_one(&mut *tx)
            .await?;
    let appointments_confirmed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM appointments WHERE created_at >= $1 \
         AND status IN ('confirmed', 'completed', 'no_show')",
    )
    .bind(start)
    .fetch_one(&mut *tx)
    .await?;
    let leads_new: i64 = sqlx::query_scalar("SELECT count(*) FROM leads WHERE created_at >= $1")
        .bind(start)
        .fetch_one(&mut *tx)
        .await?;
    let no_show: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM appointments WHERE created_at >= $1 AND status = 'no_show'",
    )
    .bind(start)
    .fetch_one(&mut *tx)
    .await?;
    let completed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM appointments WHERE created_at >= $1 AND status = 'completed'",
    )
    .bind(start)
    .fetch_one(&mut *tx)
    .await?;
    let top_intents: Vec<(String, i64)> = sqlx::query_as(
        "SELECT intent, count(*) AS cnt FROM calls \
         WHERE created_at >= $1 AND intent IS NOT NULL AND intent <> '' \
         GROUP BY intent ORDER BY cnt DESC, intent ASC LIMIT 5",
    )
    .bind(start)
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let conversion_rate = if calls_total > 0 {
        calls_action as f64 / calls_total as f64
    } else {
        0.0
    };
    let no_show_denominator = completed + no_show;
    let no_show_rate = if no_show_denominator > 0 {
        no_show as f64 / no_show_denominator as f64
    } else {
        0.0
    };

    crate::routes::ok(StatsOverview {
        range: range.to_string(),
        calls_total,
        calls_missed,
        appointments_created,
        appointments_confirmed,
        leads_new,
        conversion_rate,
        no_show_rate,
        top_intents: top_intents
            .into_iter()
            .map(|(intent, count)| IntentCount { intent, count })
            .collect(),
    })
}

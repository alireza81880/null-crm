//! Server-Sent Events stream of tenant-scoped live events.

use std::collections::HashMap;
use std::convert::Infallible;

use axum::extract::{Query, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use crate::error::ApiError;
use crate::jwt::verify_access_token;
use crate::state::AppState;

pub async fn sse_events(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let token = params
        .get("access_token")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::unauthorized("unauthorized", "توکن دسترسی ارسال نشده است"))?;
    let claims = verify_access_token(&state.cfg.jwt_secret, token).map_err(|_| {
        ApiError::unauthorized("unauthorized", "توکن دسترسی نامعتبر یا منقضی شده است")
    })?;

    let rx = state.hub.subscribe(claims.tid);
    let stream = BroadcastStream::new(rx).filter_map(|item| match item {
        Ok(envelope) => {
            let data = serde_json::to_string(&envelope)
                .unwrap_or_else(|_| "{\"event\":\"unknown\"}".to_string());
            let event = Event::default().event(envelope.event).data(data);
            Some(Ok::<Event, Infallible>(event))
        }
        // Lagged subscribers skip missed events; the UI refetches anyway.
        Err(_) => None,
    });

    Ok(Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(std::time::Duration::from_secs(15))
                .text("keep-alive"),
        )
        .into_response())
}

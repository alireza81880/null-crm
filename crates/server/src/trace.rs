//! Per-request trace id propagation (task-local, no request plumbing needed).

use std::future::Future;

tokio::task_local! {
    static TRACE_ID: String;
}

/// Current request trace id, if running inside a request scope.
pub fn current_trace_id() -> Option<String> {
    TRACE_ID.try_with(|v| v.clone()).ok()
}

/// Scope a future to a trace id.
pub async fn scope<F: Future>(id: String, fut: F) -> F::Output {
    TRACE_ID.scope(id, fut).await
}

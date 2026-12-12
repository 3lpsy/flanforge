use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

use axum::{Router, extract::Request, middleware::Next, response::Response};
use flanforge_trace_context::{count_statements, note_statements};
use tracing::Instrument;

static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

/// One `tracing` span and one line per request. Every line logged while it is answered carries
/// the request id, the route template and, with export on, the trace id; a handler adds the
/// allocation it addresses (`note_allocation`).
pub(super) async fn trace_request(request: Request, next: Next) -> Response {
    let request_id = NEXT_REQUEST_ID.fetch_add(1, Ordering::Relaxed);
    let method = request.method().clone();
    let path = request
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map_or("unmatched", axum::extract::MatchedPath::as_str)
        .to_owned();
    let span = tracing::info_span!(
        "request",
        request_id,
        trace_id = tracing::field::Empty,
        allocation_id = tracing::field::Empty,
    );
    if let Some(identity) = flanforge_trace_context::current_identity() {
        span.record("trace_id", identity.trace_id.as_str());
    }
    let answered = async {
        tracing::debug!(request_id, %method, %path, "HTTP request received");
        let started = Instant::now();
        // Counts and time only: enough to tell a slow handler from a slow database.
        let (response, db) = count_statements(next.run(request)).await;
        note_statements(db);
        let status = response.status();
        let elapsed_ms = started.elapsed().as_millis();
        let (db_statements, db_ms) = (db.count, db.elapsed_ms());
        if path == "/healthz" && status.is_success() {
            tracing::debug!(request_id, %method, %path, status = status.as_u16(), elapsed_ms, db_statements, db_ms, "HTTP request completed");
        } else if status.is_server_error() {
            tracing::error!(request_id, %method, %path, status = status.as_u16(), elapsed_ms, db_statements, db_ms, "HTTP request failed");
        } else if status.is_client_error() {
            tracing::warn!(request_id, %method, %path, status = status.as_u16(), elapsed_ms, db_statements, db_ms, "HTTP request rejected");
        } else {
            tracing::info!(request_id, %method, %path, status = status.as_u16(), elapsed_ms, db_statements, db_ms, "HTTP request completed");
        }
        response
    };
    answered.instrument(span).await
}

/// Puts one `http.request.handle` server span around every route of a composed surface when
/// trace export is on. Applied once at the root, outside each surface's request log, so the
/// log's lines name the span's trace.
pub fn with_tracing(router: Router, is_enabled: bool) -> Router {
    router.layer(axum::middleware::from_fn_with_state(
        is_enabled,
        flanforge_telemetry::trace_request,
    ))
}

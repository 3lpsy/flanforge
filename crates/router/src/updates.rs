use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{get, post},
};
use flanforge_routes::{
    UpdateState, ensure_update_token, update_check, update_install, update_status,
};

use crate::trace::trace_request;

/// The network update surface, every route behind the update credential as one unit.
pub fn build_update_router(state: UpdateState, request_body_limit_bytes: usize) -> Router {
    Router::new()
        .route("/v1/host/updates/status", get(update_status))
        .route("/v1/host/updates/check", post(update_check))
        .route("/v1/host/updates/install", post(update_install))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            ensure_update_token,
        ))
        .layer(axum::middleware::from_fn(trace_request))
        .layer(DefaultBodyLimit::max(request_body_limit_bytes))
        .with_state(state)
}

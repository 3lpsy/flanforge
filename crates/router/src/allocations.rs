use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{get, post},
};
use flanforge_routes::{AppState, cancel, create, ensure_authenticated, health, status};

use crate::trace::trace_request;

/// The workflow-facing surface. Authentication is the default; the public
/// branch is the declared exception.
pub fn build_router(state: AppState, request_body_limit_bytes: usize) -> Router {
    allocation_surface(
        public_routes(),
        protected_routes(),
        state,
        request_body_limit_bytes,
    )
}

/// The allowlist: the only routes served without a verified workflow identity.
pub(crate) fn public_routes() -> Router<AppState> {
    Router::new().route("/healthz", get(health))
}

pub(crate) fn protected_routes() -> Router<AppState> {
    Router::new()
        .route("/v1/allocations", post(create))
        .route("/v1/allocations/{id}", get(status).delete(cancel))
}

/// Verification covers the protected branch as one unit, so a route added to
/// it cannot skip it. The shared layers are attached after the branches merge,
/// so registration order within either branch is not load-bearing.
pub(crate) fn allocation_surface(
    public: Router<AppState>,
    protected: Router<AppState>,
    state: AppState,
    request_body_limit_bytes: usize,
) -> Router {
    protected
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            ensure_authenticated,
        ))
        .merge(public)
        .layer(axum::middleware::from_fn(trace_request))
        .layer(DefaultBodyLimit::max(request_body_limit_bytes))
        .with_state(state)
}

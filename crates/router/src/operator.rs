use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{delete, get, post},
};
use flanforge_routes::{
    OperatorState, ensure_local_peer, operator_cancel, operator_hot, operator_hot_retire,
    operator_list, operator_reap, operator_status, operator_webui_user_create,
    operator_webui_user_delete, operator_webui_user_reset_password, operator_webui_users_list,
    update_check, update_install, update_status,
};

use crate::trace::trace_request;

/// The host-only surface, peer-checked as one unit.
pub fn build_operator_router(state: OperatorState, request_body_limit_bytes: usize) -> Router {
    operator_surface(operator_routes(), state, request_body_limit_bytes)
}

pub(crate) fn operator_routes() -> Router<OperatorState> {
    Router::new()
        .route("/v1/operator/allocations", get(operator_list))
        .route("/v1/operator/allocations/{id}", delete(operator_cancel))
        .route("/v1/operator/hot", get(operator_hot))
        .route("/v1/operator/hot/{name}", post(operator_hot_retire))
        .route("/v1/operator/status", get(operator_status))
        .route("/v1/operator/reap", post(operator_reap))
        .route(
            "/v1/operator/webui/users",
            get(operator_webui_users_list).post(operator_webui_user_create),
        )
        .route(
            "/v1/operator/webui/users/{name}",
            delete(operator_webui_user_delete),
        )
        .route(
            "/v1/operator/webui/users/{name}/password",
            post(operator_webui_user_reset_password),
        )
        .route("/v1/operator/updates/status", get(update_status))
        .route("/v1/operator/updates/check", post(update_check))
        .route("/v1/operator/updates/install", post(update_install))
}

/// Applies the peer check to the whole route set, so a route added to it
/// cannot silently skip the check.
pub(crate) fn operator_surface(
    routes: Router<OperatorState>,
    state: OperatorState,
    request_body_limit_bytes: usize,
) -> Router {
    routes
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            ensure_local_peer,
        ))
        .layer(axum::middleware::from_fn(trace_request))
        .layer(DefaultBodyLimit::max(request_body_limit_bytes))
        .with_state(state)
}

use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{any, get, put},
};
use flanforge_extractors::error_response;
use flanforge_handlers::WebuiServices;
use flanforge_provisioning_routes::{
    ProvisioningToken, account_delete, account_put, accounts, daemon, ensure_provisioning_token,
    profile_delete, profile_get, profile_put, registration_token_delete, registration_token_put,
    registration_tokens, settings_get, settings_patch,
};

use crate::trace::trace_request;

/// The provisioning surface: every route, unknown paths included, sits
/// behind the bearer token guard as one unit.
pub fn build_provisioning_router(
    services: WebuiServices,
    token: ProvisioningToken,
    request_body_limit_bytes: usize,
) -> Router {
    provisioning_routes()
        .route("/v1/provisioning", any(unknown))
        .route("/v1/provisioning/{*rest}", any(unknown))
        .layer(axum::middleware::from_fn_with_state(
            token,
            ensure_provisioning_token,
        ))
        .layer(axum::middleware::from_fn(trace_request))
        .layer(DefaultBodyLimit::max(request_body_limit_bytes))
        .with_state(services)
}

pub(crate) fn provisioning_routes() -> Router<WebuiServices> {
    Router::new()
        .route("/v1/provisioning/daemon", get(daemon))
        .route(
            "/v1/provisioning/settings",
            get(settings_get).patch(settings_patch),
        )
        .route(
            "/v1/provisioning/profiles/{name}",
            get(profile_get).put(profile_put).delete(profile_delete),
        )
        .route("/v1/provisioning/accounts", get(accounts))
        .route(
            "/v1/provisioning/accounts/{username}",
            put(account_put).delete(account_delete),
        )
        .route(
            "/v1/provisioning/registration-tokens",
            get(registration_tokens),
        )
        .route(
            "/v1/provisioning/registration-tokens/{owner}/{name}",
            put(registration_token_put).delete(registration_token_delete),
        )
}

async fn unknown() -> axum::response::Response {
    error_response(
        axum::http::StatusCode::NOT_FOUND,
        "unknown provisioning path",
    )
}

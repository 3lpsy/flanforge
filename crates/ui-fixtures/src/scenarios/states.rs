//! Empty, unavailable, authentication, and error scenarios.

use flanforge_wire::{
    AllocationPage, AllocationView, EventPage, HotGuestView, SweepView, WarmImageView, WebuiMeta,
};

use crate::data::{
    COMPLETED_ALLOCATION_ID, FAILED_ALLOCATION_ID, SAMPLE_ALLOCATION_ID, bootstrap_meta,
    config_view, empty_status, meta, no_auth_meta, oidc_only_meta, unavailable_status, users,
};
use crate::schema::{Route, Scenario};

use super::registry::{allocation_detail_path, make_scenario, read_routes};

pub(super) fn unavailable() -> Result<Scenario, serde_json::Error> {
    let mut routes = vec![
        Route::get_ok("/api/v1/meta", &meta(true))?,
        Route::get_ok("/api/v1/status", &unavailable_status())?,
    ];
    routes.extend(read_routes()?);
    routes.extend([
        Route::get_ok("/api/v1/config", &config_view(true))?,
        Route::get_ok("/api/v1/users", &users(true))?,
    ]);
    Ok(make_scenario(
        "Signed-in operator with unavailable runtime health and hidden host capacity",
        routes,
        Vec::new(),
    ))
}

pub(super) fn empty() -> Result<Scenario, serde_json::Error> {
    let empty_allocs: Vec<AllocationView> = Vec::new();
    let empty_hot: Vec<HotGuestView> = Vec::new();
    let empty_warm: Vec<WarmImageView> = Vec::new();
    let no_sweep: Option<SweepView> = None;
    Ok(make_scenario(
        "Signed-in operator with idle runtime and no allocations, hot guests, warm images, or profiles",
        vec![
            Route::get_ok("/api/v1/meta", &meta(true))?,
            Route::get_ok("/api/v1/status", &empty_status())?,
            Route::get_ok("/api/v1/allocations", &empty_allocs)?,
            Route::get_ok(
                "/api/v1/allocations/history",
                &AllocationPage {
                    items: Vec::new(),
                    next_cursor: None,
                },
            )?,
            Route::get_error(
                allocation_detail_path(SAMPLE_ALLOCATION_ID),
                404,
                "allocation not found",
            )?,
            Route::get_error(
                allocation_detail_path(COMPLETED_ALLOCATION_ID),
                404,
                "allocation not found",
            )?,
            Route::get_error(
                allocation_detail_path(FAILED_ALLOCATION_ID),
                404,
                "allocation not found",
            )?,
            Route::get_ok("/api/v1/hot", &empty_hot)?,
            Route::get_ok("/api/v1/warm", &empty_warm)?,
            Route::get_ok("/api/v1/sweeps", &no_sweep)?,
            Route::get_ok(
                "/api/v1/events",
                &EventPage {
                    items: Vec::new(),
                    next_cursor: None,
                },
            )?,
            Route::get_ok("/api/v1/config", &config_view(false))?,
            Route::get_ok("/api/v1/users", &users(false))?,
        ],
        Vec::new(),
    ))
}

pub(super) fn signed_out() -> Result<Scenario, serde_json::Error> {
    let mut routes = failure_routes(&meta(false), 401, "authentication required")?;
    routes.push(Route::post_error(
        "/api/v1/session",
        401,
        "invalid username or password",
    )?);
    Ok(make_scenario(
        "Unauthenticated viewer on a private deployment; protected routes return 401",
        routes,
        Vec::new(),
    ))
}

pub(super) fn needs_bootstrap() -> Result<Scenario, serde_json::Error> {
    Ok(make_scenario(
        "Fresh private deployment with authdb enabled and no operator accounts yet",
        failure_routes(&bootstrap_meta(), 401, "authentication required")?,
        Vec::new(),
    ))
}

pub(super) fn oidc_only() -> Result<Scenario, serde_json::Error> {
    Ok(make_scenario(
        "Private deployment with OIDC SSO sign-in enabled and local authdb disabled",
        failure_routes(&oidc_only_meta(), 401, "authentication required")?,
        Vec::new(),
    ))
}

pub(super) fn no_auth() -> Result<Scenario, serde_json::Error> {
    Ok(make_scenario(
        "Private deployment with neither authdb nor OIDC sign-in enabled",
        failure_routes(&no_auth_meta(), 401, "authentication required")?,
        Vec::new(),
    ))
}

pub(super) fn error_scenario() -> Result<Scenario, serde_json::Error> {
    Ok(make_scenario(
        "Signed-in operator while daemon data endpoints return 503 unavailable",
        failure_routes(&meta(true), 503, "daemon backend temporarily unavailable")?,
        Vec::new(),
    ))
}

pub(super) fn bootstrap_error() -> Result<Scenario, serde_json::Error> {
    let mut routes = vec![Route::get_error(
        "/api/v1/meta",
        503,
        "daemon backend temporarily unavailable",
    )?];
    routes.extend(endpoint_errors(
        503,
        "daemon backend temporarily unavailable",
    )?);
    Ok(make_scenario(
        "Daemon unreachable on initial bootstrap; /api/v1/meta and data routes return 503",
        routes,
        Vec::new(),
    ))
}

fn failure_routes(
    meta_doc: &WebuiMeta,
    status_code: u16,
    message: &str,
) -> Result<Vec<Route>, serde_json::Error> {
    let mut routes = vec![Route::get_ok("/api/v1/meta", meta_doc)?];
    routes.extend(endpoint_errors(status_code, message)?);
    Ok(routes)
}

fn endpoint_errors(status_code: u16, message: &str) -> Result<Vec<Route>, serde_json::Error> {
    let live_path = allocation_detail_path(SAMPLE_ALLOCATION_ID);
    let completed_path = allocation_detail_path(COMPLETED_ALLOCATION_ID);
    let failed_path = allocation_detail_path(FAILED_ALLOCATION_ID);
    let endpoints = [
        "/api/v1/status",
        "/api/v1/allocations",
        "/api/v1/allocations/history",
        live_path.as_str(),
        completed_path.as_str(),
        failed_path.as_str(),
        "/api/v1/hot",
        "/api/v1/warm",
        "/api/v1/sweeps",
        "/api/v1/events",
        "/api/v1/logs/stream",
        "/api/v1/config",
        "/api/v1/users",
    ];
    endpoints
        .into_iter()
        .map(|path| Route::get_error(path, status_code, message))
        .collect()
}

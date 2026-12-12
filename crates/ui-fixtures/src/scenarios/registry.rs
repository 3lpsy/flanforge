//! Scenario registry and active-cluster preview scenarios.

use std::collections::BTreeMap;

use crate::data::{
    CLOCK_EPOCH_MS, COMPLETED_ALLOCATION_ID, FAILED_ALLOCATION_ID, SAMPLE_ALLOCATION_ID,
    SECONDARY_ALLOCATION_ID, allocation_detail, allocation_history, allocations,
    completed_allocation_detail, config_view, degraded_sse_events, degraded_status,
    drained_hot_guests, events, evicted_hot_guests, failed_allocation_detail, hot_guests,
    last_sweep, meta, public_readonly_meta, readonly_config_view, reap_warm_none_result,
    reap_warm_ok_result, reap_warm_result, sse_events, status, users, warm_images,
};
use crate::schema::{FixtureBundle, Route, SCHEMA_VERSION, Scenario, SseRoute};

use super::states::{
    bootstrap_error, empty, error_scenario, needs_bootstrap, no_auth, oidc_only, signed_out,
    unavailable,
};

const NAMES: &[&str] = &[
    "default",
    "degraded",
    "unavailable",
    "public-readonly",
    "empty",
    "signed-out",
    "needs-bootstrap",
    "oidc-only",
    "no-auth",
    "error",
    "bootstrap-error",
];
const BASE_PATH: &str = "/ui";

/// Returns all available scenario names in stable order.
#[must_use]
pub fn scenario_names() -> &'static [&'static str] {
    NAMES
}

/// Builds a single named scenario, or `Ok(None)` when `name` is unknown.
///
/// # Errors
///
/// Returns a JSON error if any wire DTO fails to serialize.
pub fn scenario(name: &str) -> Result<Option<Scenario>, serde_json::Error> {
    match name {
        "default" => populated().map(Some),
        "degraded" => degraded().map(Some),
        "unavailable" => unavailable().map(Some),
        "public-readonly" => public_readonly().map(Some),
        "empty" => empty().map(Some),
        "signed-out" => signed_out().map(Some),
        "needs-bootstrap" => needs_bootstrap().map(Some),
        "oidc-only" => oidc_only().map(Some),
        "no-auth" => no_auth().map(Some),
        "error" => error_scenario().map(Some),
        "bootstrap-error" => bootstrap_error().map(Some),
        _ => Ok(None),
    }
}

/// Builds the full schema v1 fixture bundle containing every scenario.
///
/// # Errors
///
/// Returns a JSON error if any scenario fails to serialize.
pub fn bundle() -> Result<FixtureBundle, serde_json::Error> {
    let mut scenarios = BTreeMap::new();
    for name in NAMES {
        if let Some(entry) = scenario(name)? {
            scenarios.insert((*name).to_owned(), entry);
        }
    }
    Ok(FixtureBundle {
        schema_version: SCHEMA_VERSION,
        base_path: BASE_PATH.to_owned(),
        scenarios,
    })
}

pub(super) fn allocation_detail_path(id: &str) -> String {
    format!("/api/v1/allocations/{id}")
}

pub(super) fn make_scenario(description: &str, routes: Vec<Route>, sse: Vec<SseRoute>) -> Scenario {
    Scenario {
        description: description.to_owned(),
        cookies: BTreeMap::new(),
        local_storage: BTreeMap::new(),
        clock_epoch_ms: CLOCK_EPOCH_MS,
        routes,
        sse,
    }
}

pub(super) fn read_routes() -> Result<Vec<Route>, serde_json::Error> {
    Ok(vec![
        Route::get_ok("/api/v1/allocations", &allocations())?,
        Route::get_ok("/api/v1/allocations/history", &allocation_history())?,
        Route::get_ok(
            allocation_detail_path(SAMPLE_ALLOCATION_ID),
            &allocation_detail(),
        )?,
        Route::get_ok(
            allocation_detail_path(COMPLETED_ALLOCATION_ID),
            &completed_allocation_detail(),
        )?,
        Route::get_ok(
            allocation_detail_path(FAILED_ALLOCATION_ID),
            &failed_allocation_detail(),
        )?,
        Route::get_ok("/api/v1/hot", &hot_guests())?,
        Route::get_ok("/api/v1/warm", &warm_images())?,
        Route::get_ok("/api/v1/sweeps", &Some(last_sweep()))?,
        Route::get_ok("/api/v1/events", &events())?,
    ])
}

fn populated() -> Result<Scenario, serde_json::Error> {
    let mut routes = vec![
        Route::get_ok("/api/v1/meta", &meta(true))?,
        Route::get_ok("/api/v1/status", &status())?,
    ];
    routes.extend(read_routes()?);
    routes.extend([
        Route::get_ok("/api/v1/config", &config_view(true))?,
        Route::get_ok("/api/v1/users", &users(true))?,
        Route::delete_empty(allocation_detail_path(SAMPLE_ALLOCATION_ID)),
        Route::delete_error(
            allocation_detail_path(SECONDARY_ALLOCATION_ID),
            409,
            "allocation is already tearing down",
        )?,
        Route::post_ok("/api/v1/hot/flan-hot-02/retire", &drained_hot_guests())?
            .with_body_contains("\"evict\":false"),
        Route::post_ok("/api/v1/hot/flan-hot-02/retire", &evicted_hot_guests())?
            .with_body_contains("\"evict\":true"),
        Route::post_ok("/api/v1/warm-images/linux-ci/reap", &reap_warm_result())?
            .with_body_contains("\"oldest\""),
        Route::post_ok("/api/v1/warm-images/linux-ci/reap", &reap_warm_ok_result())?
            .with_body_contains("\"all\""),
        Route::post_ok(
            "/api/v1/warm-images/linux-heavy/reap",
            &reap_warm_none_result(),
        )?
        .with_body_contains("\"oldest\""),
        Route::post_error(
            "/api/v1/warm-images/linux-heavy/reap",
            503,
            "warm image store is busy",
        )?
        .with_body_contains("\"all\""),
        Route::patch_error(
            "/api/v1/config",
            409,
            "configuration version conflict; reload and retry",
        )?,
        Route::put_error(
            "/api/v1/profiles/duplicate-ci",
            409,
            "profile duplicate-ci already exists",
        )?,
        Route::delete_error(
            "/api/v1/profiles/linux-ci",
            409,
            "configuration version conflict; reload and retry",
        )?,
        Route::post_empty("/api/v1/users/1/password"),
        Route::delete_error(
            "/api/v1/users/2",
            409,
            "cannot delete active builder account",
        )?,
        Route::post_error("/api/v1/users", 409, "username operator already exists")?,
    ]);
    Ok(make_scenario(
        "Signed-in operator with active allocations, hot guests, warm images, and live streams",
        routes,
        sse_events()?,
    ))
}

fn degraded() -> Result<Scenario, serde_json::Error> {
    let mut routes = vec![
        Route::get_ok("/api/v1/meta", &meta(true))?,
        Route::get_ok("/api/v1/status", &degraded_status())?,
    ];
    routes.extend(read_routes()?);
    routes.extend([
        Route::get_ok("/api/v1/config", &readonly_config_view())?,
        Route::get_ok("/api/v1/users", &users(true))?,
    ]);
    Ok(make_scenario(
        "Signed-in operator with degraded runtime, advisories, restart pending, log gaps, and read-only config",
        routes,
        degraded_sse_events()?,
    ))
}

fn public_readonly() -> Result<Scenario, serde_json::Error> {
    let mut routes = vec![
        Route::get_ok("/api/v1/meta", &public_readonly_meta())?,
        Route::get_ok("/api/v1/status", &status())?,
    ];
    routes.extend(read_routes()?);
    routes.extend([
        Route::get_error("/api/v1/config", 401, "authentication required")?,
        Route::get_error("/api/v1/users", 401, "authentication required")?,
    ]);
    Ok(make_scenario(
        "Anonymous viewer on a public read-only deployment with admin routes returning 401",
        routes,
        Vec::new(),
    ))
}

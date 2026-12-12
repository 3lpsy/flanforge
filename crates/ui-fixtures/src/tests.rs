use flanforge_wire::{
    AllocationDetail, AllocationPage, AllocationView, ConfigView, EventPage, EventView,
    HotGuestView, LogLineView, RuntimeHealth, StatusView, SweepView, WarmImageReapResult,
    WarmImageView, WebuiErrorBody, WebuiMeta, WebuiUserInfo,
};

use crate::{
    COMPLETED_ALLOCATION_ID, FAILED_ALLOCATION_ID, FixtureBundle, Route, SAMPLE_ALLOCATION_ID,
    SCHEMA_VERSION, SECONDARY_ALLOCATION_ID, Scenario, bundle, scenario, scenario_names,
};

type Outcome = Result<(), String>;

fn find_route<'a>(entry: &'a Scenario, method: &str, path: &str) -> Result<&'a Route, String> {
    entry
        .routes
        .iter()
        .find(|route| route.method == method && route.path == path)
        .ok_or_else(|| format!("missing route {method} {path}"))
}

fn find_route_matching<'a>(
    entry: &'a Scenario,
    method: &str,
    path: &str,
    body_contains: &str,
) -> Result<&'a Route, String> {
    entry
        .routes
        .iter()
        .find(|route| {
            route.method == method
                && route.path == path
                && route.body_contains.as_deref() == Some(body_contains)
        })
        .ok_or_else(|| format!("missing route {method} {path} body_contains={body_contains}"))
}

#[test]
fn bundle_serializes_and_round_trips() -> Outcome {
    let built = bundle().map_err(|error| error.to_string())?;
    assert_eq!(built.schema_version, SCHEMA_VERSION);
    assert_eq!(built.base_path, "/ui");
    assert_eq!(built.scenarios.len(), scenario_names().len());

    let encoded = serde_json::to_string(&built).map_err(|error| error.to_string())?;
    let decoded: FixtureBundle =
        serde_json::from_str(&encoded).map_err(|error| error.to_string())?;
    assert_eq!(decoded, built);
    Ok(())
}

#[test]
fn all_scenarios_cover_core_routes_with_valid_methods() -> Outcome {
    let live_path = format!("/api/v1/allocations/{SAMPLE_ALLOCATION_ID}");
    let completed_path = format!("/api/v1/allocations/{COMPLETED_ALLOCATION_ID}");
    let failed_path = format!("/api/v1/allocations/{FAILED_ALLOCATION_ID}");
    let required = [
        "/api/v1/meta",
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
        "/api/v1/config",
        "/api/v1/users",
    ];
    for name in scenario_names() {
        let entry = scenario(name)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("scenario {name} missing"))?;
        assert_ne!(entry.description, "");
        assert!(entry.clock_epoch_ms > 0);
        for route in &entry.routes {
            assert!(
                route.path.starts_with('/'),
                "scenario {name} route '{}' must start with '/'",
                route.path
            );
            assert!(
                matches!(
                    route.method.as_str(),
                    "GET" | "POST" | "PUT" | "PATCH" | "DELETE"
                ),
                "unexpected HTTP method '{}' in scenario {name}",
                route.method
            );
        }
        for path in required {
            let _ = find_route(&entry, "GET", path)?;
        }
    }
    Ok(())
}

#[test]
fn default_scenario_state_routes_match_wire_dtos() -> Outcome {
    let entry = scenario("default")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "default scenario missing".to_owned())?;

    let meta: WebuiMeta =
        serde_json::from_value(find_route(&entry, "GET", "/api/v1/meta")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert_eq!(
        meta.user.as_ref().map(|user| user.username.as_str()),
        Some("operator")
    );
    assert!(meta.rum.is_none());

    let status: StatusView =
        serde_json::from_value(find_route(&entry, "GET", "/api/v1/status")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert_eq!(status.warm_images.len(), 2);

    let allocs: Vec<AllocationView> = serde_json::from_value(
        find_route(&entry, "GET", "/api/v1/allocations")?
            .body
            .clone(),
    )
    .map_err(|error| error.to_string())?;
    assert_eq!(allocs.len(), 2);

    let history: AllocationPage = serde_json::from_value(
        find_route(&entry, "GET", "/api/v1/allocations/history")?
            .body
            .clone(),
    )
    .map_err(|error| error.to_string())?;
    assert_eq!(history.items.len(), 3);
    assert!(history.next_cursor.is_some());

    let live_path = format!("/api/v1/allocations/{SAMPLE_ALLOCATION_ID}");
    let detail: AllocationDetail =
        serde_json::from_value(find_route(&entry, "GET", &live_path)?.body.clone())
            .map_err(|error| error.to_string())?;
    assert_eq!(detail.record.id, SAMPLE_ALLOCATION_ID);
    assert!(detail.live.is_some());

    let completed_path = format!("/api/v1/allocations/{COMPLETED_ALLOCATION_ID}");
    let completed: AllocationDetail =
        serde_json::from_value(find_route(&entry, "GET", &completed_path)?.body.clone())
            .map_err(|error| error.to_string())?;
    assert!(completed.is_terminal());
    assert!(completed.record.error.is_none());

    let failed_path = format!("/api/v1/allocations/{FAILED_ALLOCATION_ID}");
    let failed: AllocationDetail =
        serde_json::from_value(find_route(&entry, "GET", &failed_path)?.body.clone())
            .map_err(|error| error.to_string())?;
    assert!(failed.is_terminal());
    assert!(failed.record.error.is_some());

    let hot: Vec<HotGuestView> =
        serde_json::from_value(find_route(&entry, "GET", "/api/v1/hot")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert_eq!(hot.len(), 3);
    assert!(hot.iter().any(|guest| !guest.is_machine_present));

    let warm: Vec<WarmImageView> =
        serde_json::from_value(find_route(&entry, "GET", "/api/v1/warm")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert_eq!(warm.len(), 2);

    let sweep: Option<SweepView> =
        serde_json::from_value(find_route(&entry, "GET", "/api/v1/sweeps")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert!(sweep.is_some());

    let events: EventPage =
        serde_json::from_value(find_route(&entry, "GET", "/api/v1/events")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert_eq!(events.items.len(), 4);
    assert!(events.next_cursor.is_some());
    Ok(())
}

#[test]
fn default_scenario_mutation_routes_match_wire_dtos() -> Outcome {
    let entry = scenario("default")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "default scenario missing".to_owned())?;

    let secondary_path = format!("/api/v1/allocations/{SECONDARY_ALLOCATION_ID}");
    assert_eq!(find_route(&entry, "DELETE", &secondary_path)?.status, 409);

    let drained: Vec<HotGuestView> = serde_json::from_value(
        find_route_matching(
            &entry,
            "POST",
            "/api/v1/hot/flan-hot-02/retire",
            "\"evict\":false",
        )?
        .body
        .clone(),
    )
    .map_err(|error| error.to_string())?;
    assert!(
        drained
            .iter()
            .any(|guest| guest.vm_name == "flan-hot-02" && guest.state == "draining")
    );

    let reap: WarmImageReapResult = serde_json::from_value(
        find_route_matching(
            &entry,
            "POST",
            "/api/v1/warm-images/linux-ci/reap",
            "\"oldest\"",
        )?
        .body
        .clone(),
    )
    .map_err(|error| error.to_string())?;
    assert_eq!(reap.retired.len(), 2);

    let reap_ok: WarmImageReapResult = serde_json::from_value(
        find_route_matching(
            &entry,
            "POST",
            "/api/v1/warm-images/linux-ci/reap",
            "\"all\"",
        )?
        .body
        .clone(),
    )
    .map_err(|error| error.to_string())?;
    assert!(reap_ok.retired.iter().all(|row| row.is_deleted));

    let reap_none: WarmImageReapResult = serde_json::from_value(
        find_route_matching(
            &entry,
            "POST",
            "/api/v1/warm-images/linux-heavy/reap",
            "\"oldest\"",
        )?
        .body
        .clone(),
    )
    .map_err(|error| error.to_string())?;
    assert_eq!(reap_none.retired.len(), 0);

    assert_eq!(
        find_route_matching(
            &entry,
            "POST",
            "/api/v1/warm-images/linux-heavy/reap",
            "\"all\""
        )?
        .status,
        503
    );
    assert_eq!(find_route(&entry, "PATCH", "/api/v1/config")?.status, 409);
    assert_eq!(
        find_route(&entry, "PUT", "/api/v1/profiles/duplicate-ci")?.status,
        409
    );
    assert_eq!(
        find_route(&entry, "DELETE", "/api/v1/profiles/linux-ci")?.status,
        409
    );
    assert_eq!(
        find_route(&entry, "POST", "/api/v1/users/1/password")?.status,
        204
    );
    assert_eq!(find_route(&entry, "DELETE", "/api/v1/users/2")?.status, 409);
    assert_eq!(find_route(&entry, "POST", "/api/v1/users")?.status, 409);
    Ok(())
}

#[test]
fn default_scenario_config_users_and_sse_match_wire_dtos() -> Outcome {
    let entry = scenario("default")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "default scenario missing".to_owned())?;

    let config: ConfigView =
        serde_json::from_value(find_route(&entry, "GET", "/api/v1/config")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert!(config.writable);
    assert_eq!(config.managed_profiles, ["managed-ci"]);
    assert_eq!(config.retiring_profiles, ["legacy-ci"]);
    assert!(config.schema.iter().any(|field| field.kind == "integer"));
    assert!(
        config
            .schema
            .iter()
            .any(|field| field.kind == "string_array")
    );

    let users: Vec<WebuiUserInfo> =
        serde_json::from_value(find_route(&entry, "GET", "/api/v1/users")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert_eq!(users.len(), 3);

    // SSE fixtures deserialize into their wire types for logs and events.
    let log_route = entry
        .sse
        .iter()
        .find(|route| route.path == "/api/v1/logs/stream")
        .ok_or_else(|| "missing log SSE route".to_owned())?;
    let log_event = log_route
        .events
        .first()
        .ok_or_else(|| "missing log SSE event".to_owned())?;
    let log_line: LogLineView =
        serde_json::from_value(log_event.data.clone()).map_err(|error| error.to_string())?;
    assert_eq!(log_line.level, "INFO");

    let feed_route = entry
        .sse
        .iter()
        .find(|route| route.path == "/api/v1/events/stream")
        .ok_or_else(|| "missing events SSE route".to_owned())?;
    let feed_event = feed_route
        .events
        .first()
        .ok_or_else(|| "missing events SSE event".to_owned())?;
    let parsed_event: EventView =
        serde_json::from_value(feed_event.data.clone()).map_err(|error| error.to_string())?;
    assert_eq!(parsed_event.kind, "hot_claimed");

    let alloc_stream_path = format!("/api/v1/allocations/{SAMPLE_ALLOCATION_ID}/stream");
    assert!(
        entry
            .sse
            .iter()
            .any(|route| route.path == alloc_stream_path && !route.events.is_empty())
    );
    Ok(())
}

#[test]
fn degraded_public_and_auth_scenarios_match_contracts() -> Outcome {
    let degraded = scenario("degraded")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "degraded missing".to_owned())?;
    let status: StatusView =
        serde_json::from_value(find_route(&degraded, "GET", "/api/v1/status")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert_eq!(status.runtime.health(), RuntimeHealth::Degraded);
    assert_eq!(status.restart_pending.len(), 2);
    assert_eq!(status.advisories.len(), 2);
    let config: ConfigView =
        serde_json::from_value(find_route(&degraded, "GET", "/api/v1/config")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert!(!config.writable);
    assert!(degraded.sse.iter().any(|route| {
        route.path == "/api/v1/logs/stream"
            && route
                .events
                .iter()
                .any(|ev| ev.event.as_deref() == Some("gap"))
    }));

    let unavailable = scenario("unavailable")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "unavailable missing".to_owned())?;
    let unavailable_status: StatusView = serde_json::from_value(
        find_route(&unavailable, "GET", "/api/v1/status")?
            .body
            .clone(),
    )
    .map_err(|error| error.to_string())?;
    assert_eq!(
        unavailable_status.runtime.health(),
        RuntimeHealth::Unavailable
    );
    assert!(!unavailable_status.capacity.is_host_visible);

    let oidc_only = scenario("oidc-only")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "oidc-only missing".to_owned())?;
    let oidc_meta: WebuiMeta =
        serde_json::from_value(find_route(&oidc_only, "GET", "/api/v1/meta")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert!(!oidc_meta.authdb_enabled && oidc_meta.oidc_enabled);

    let public = scenario("public-readonly")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "public-readonly missing".to_owned())?;
    let public_meta: WebuiMeta =
        serde_json::from_value(find_route(&public, "GET", "/api/v1/meta")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert!(public_meta.public_read_only);
    assert!(public_meta.user.is_none());
    assert_eq!(find_route(&public, "GET", "/api/v1/status")?.status, 200);
    assert_eq!(find_route(&public, "GET", "/api/v1/config")?.status, 401);

    let bootstrap = scenario("needs-bootstrap")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "needs-bootstrap missing".to_owned())?;
    let bootstrap_meta: WebuiMeta =
        serde_json::from_value(find_route(&bootstrap, "GET", "/api/v1/meta")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert!(bootstrap_meta.needs_bootstrap);

    let no_auth = scenario("no-auth")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "no-auth missing".to_owned())?;
    let no_auth_meta: WebuiMeta =
        serde_json::from_value(find_route(&no_auth, "GET", "/api/v1/meta")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert!(!no_auth_meta.authdb_enabled && !no_auth_meta.oidc_enabled);
    Ok(())
}

#[test]
fn signed_out_error_and_unknown_scenarios_match_contracts() -> Outcome {
    let signed_out = scenario("signed-out")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "signed-out missing".to_owned())?;
    let meta: WebuiMeta =
        serde_json::from_value(find_route(&signed_out, "GET", "/api/v1/meta")?.body.clone())
            .map_err(|error| error.to_string())?;
    assert!(meta.user.is_none());
    let status_route = find_route(&signed_out, "GET", "/api/v1/status")?;
    assert_eq!(status_route.status, 401);
    let body: WebuiErrorBody =
        serde_json::from_value(status_route.body.clone()).map_err(|error| error.to_string())?;
    assert_ne!(body.error, "");
    assert_eq!(
        find_route(&signed_out, "POST", "/api/v1/session")?.status,
        401
    );

    let err = scenario("error")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "error scenario missing".to_owned())?;
    let status_route = find_route(&err, "GET", "/api/v1/status")?;
    assert_eq!(status_route.status, 503);
    let body: WebuiErrorBody =
        serde_json::from_value(status_route.body.clone()).map_err(|error| error.to_string())?;
    assert_ne!(body.error, "");

    let boot_err = scenario("bootstrap-error")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "bootstrap-error scenario missing".to_owned())?;
    assert_eq!(find_route(&boot_err, "GET", "/api/v1/meta")?.status, 503);

    assert!(
        scenario("nonexistent")
            .map_err(|error| error.to_string())?
            .is_none()
    );
    Ok(())
}

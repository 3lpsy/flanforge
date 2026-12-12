use std::time::Duration;

use http::{HeaderMap, HeaderValue};
use opentelemetry::trace::TraceContextExt;

use crate::{
    DESTINATIONS, Operation, Unit, current_identity, is_allocation_id, is_plain_id,
    operation_result, parent, parse_parent, set_slow_query_threshold, slow_query_threshold,
};

mod capture;
mod line;

const PARENT: &str = "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";

#[test]
fn a_traceparent_is_taken_only_whole_lowercase_and_once() {
    let context = parse_parent(PARENT).unwrap_or_else(|| unreachable!("fixture"));
    assert_eq!(
        context.trace_id().to_string(),
        "0af7651916cd43dd8448eb211c80319c"
    );
    assert!(context.is_sampled() && context.is_remote());
    for refused in [
        "",
        "01-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01",
        "00-0AF7651916CD43DD8448EB211C80319C-b7ad6b7169203331-01",
        "00-00000000000000000000000000000000-b7ad6b7169203331-01",
        "00-0af7651916cd43dd8448eb211c80319c-0000000000000000-01",
        "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01-extra",
    ] {
        assert!(parse_parent(refused).is_none(), "{refused}");
    }

    let mut headers = HeaderMap::new();
    headers.append("traceparent", HeaderValue::from_static(PARENT));
    assert!(parent(&headers).span().span_context().is_valid());
    // Two parents are no parent: nothing says which one is the caller's.
    headers.append("traceparent", HeaderValue::from_static(PARENT));
    assert!(!parent(&headers).span().span_context().is_valid());
}

#[test]
fn every_operation_has_its_own_dotted_name() {
    let mut names: Vec<&str> = Operation::ALL.iter().map(|op| op.name()).collect();
    assert!(names.iter().all(|name| name.contains('.')));
    assert!(names.iter().all(|name| Operation::is_name(name)));
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), Operation::ALL.len());
    assert!(!Operation::is_name("GET /v1/allocations"));
}

#[test]
fn only_plain_ids_and_canonical_allocation_ids_may_ride_on_a_span() {
    assert!(is_plain_id("libvirt"));
    assert!(!is_plain_id(""));
    assert!(!is_plain_id("ci example"));
    assert!(!is_plain_id(&"a".repeat(129)));
    assert!(is_allocation_id("01234567-89ab-cdef-0123-456789abcdef"));
    assert!(!is_allocation_id("00000000-0000-0000-0000-000000000000"));
    assert!(!is_allocation_id("01234567-89AB-CDEF-0123-456789ABCDEF"));
    assert!(!is_allocation_id("ci-example-13003-1"));
}

#[tokio::test]
async fn a_unit_returns_what_its_future_does_with_no_provider_installed() {
    let unit = Unit::new(Operation::Allocation)
        .with_allocation(uuid::Uuid::new_v4())
        .with_ci_run(42, 1)
        .with_job("libvirt");
    assert_eq!(unit.run(async { 7 }).await, 7);
    let failed: Result<(), &str> =
        operation_result(Operation::GuestPrepare, async { Err("no") }).await;
    assert_eq!(failed, Err("no"));
    // Without a provider there is no trace to name on a log line.
    assert_eq!(current_identity(), None);
}

#[test]
fn the_slow_query_threshold_is_one_setting_for_the_process() {
    set_slow_query_threshold(Duration::from_millis(350));
    assert_eq!(slow_query_threshold(), Duration::from_millis(350));
    // No span is current, so this is only the warning's path.
    crate::database_query(Duration::from_millis(400));
}

#[test]
fn outbound_units_name_a_known_destination_kind_and_no_other_unit_does() {
    for operation in Operation::ALL {
        let name = operation.name();
        let expected = match name.split('.').next() {
            Some("forgejo") => Some("forgejo"),
            Some("oidc") => Some("openid"),
            Some("release") => Some("release"),
            Some("tart" | "libvirt" | "qemu_img") => Some("hypervisor"),
            Some("guest") if name != "guest.prepare" => Some("guest"),
            Some("host") => Some("host"),
            _ => None,
        };
        assert_eq!(operation.destination(), expected, "{name}");
        if let Some(destination) = expected {
            assert!(DESTINATIONS.contains(&destination));
        }
    }
}

#[tokio::test]
async fn outbound_notes_are_harmless_with_no_provider_installed() {
    let unit = Unit::new(Operation::ForgejoRequest);
    let answered = unit.run(async {
        crate::note_items(8);
        crate::note_status(200);
        crate::note_resends(2);
        "ok"
    });
    assert_eq!(answered.await, "ok");
}

#[tokio::test]
async fn statements_are_counted_for_the_scope_they_ran_in_and_for_the_one_around_it() {
    // Outside any scope a statement is counted nowhere.
    crate::database_query(Duration::from_millis(1));
    let (inner, outer) = crate::count_statements(async {
        crate::database_query(Duration::from_millis(2));
        let ((), inner) = crate::count_statements(async {
            crate::database_query(Duration::from_millis(3));
            tokio::task::yield_now().await;
            crate::database_query(Duration::from_millis(4));
        })
        .await;
        inner
    })
    .await;
    assert_eq!((inner.count, inner.elapsed_ms()), (2, 7));
    assert_eq!((outer.count, outer.elapsed_ms()), (3, 9));
}

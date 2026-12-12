//! The one line a unit logs when it ends, read back through a capturing subscriber.

use std::time::Duration;

use tracing::Level;

use super::capture::{Line, capture};
use crate::{
    Operation, Unit, note_peer, note_resends, note_status, note_upstream_code, operation_result,
    set_slow_outbound_threshold, slow_outbound_threshold,
};

// The slow threshold is one setting for the process, so tests that read a line wait in turn.
static LINES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const ALLOCATION: &str = "01234567-89ab-cdef-0123-456789abcdef";

fn text<'a>(line: &'a Line, field: &str) -> Option<&'a str> {
    line.fields.get(field).map(String::as_str)
}

fn allocation() -> uuid::Uuid {
    uuid::Uuid::parse_str(ALLOCATION).unwrap_or_else(|error| unreachable!("fixture: {error}"))
}

#[tokio::test]
async fn a_failed_outbound_call_is_one_warning_with_what_it_noted() {
    let _turn = LINES.lock().await;
    let (buffer, _guard) = capture();
    let unit = Unit::new(Operation::ForgejoRegister).with_allocation(allocation());
    let failed: Result<(), &str> = unit
        .run_result(async {
            note_peer(
                "forge.example:8443",
                Some("/api/actions/runner.v1.RunnerService/Register"),
            );
            note_status(503);
            note_resends(2);
            note_upstream_code("unavailable");
            Err("Forgejo answered 503")
        })
        .await;
    assert!(failed.is_err());
    let lines = buffer.taken();
    let [line] = &lines[..] else {
        unreachable!("one call is one line: {lines:?}");
    };
    assert_eq!(
        (line.level, line.message.as_str()),
        (Level::WARN, "outbound call failed")
    );
    assert_eq!(text(line, "op"), Some("forgejo.register"));
    assert_eq!(text(line, "destination"), Some("forgejo"));
    assert_eq!(text(line, "peer_host"), Some("forge.example:8443"));
    assert_eq!(
        text(line, "peer_path"),
        Some("/api/actions/runner.v1.RunnerService/Register")
    );
    assert_eq!(text(line, "upstream_code"), Some("unavailable"));
    assert_eq!(text(line, "error"), Some("Forgejo answered 503"));
    assert_eq!(text(line, "allocation_id"), Some(ALLOCATION));
    assert_eq!(text(line, "status"), Some("503"));
    assert_eq!(text(line, "attempts"), Some("3"));
    // No provider is installed, so there is no trace to name.
    assert!(!line.fields.contains_key("trace_id"));
}

#[tokio::test]
async fn an_answered_outbound_call_is_one_debug_line_and_a_refusal_a_warning() {
    let _turn = LINES.lock().await;
    let (buffer, _guard) = capture();
    let answered: Result<u16, &str> = operation_result(Operation::ReleaseFetch, async {
        note_peer("forge.example", None);
        note_status(200);
        Ok(200)
    })
    .await;
    assert_eq!(answered, Ok(200));
    // The call itself returned, but a redirect is no answer.
    let redirected: Result<u16, &str> = operation_result(Operation::ReleaseFetch, async {
        note_status(307);
        Ok(307)
    })
    .await;
    assert_eq!(redirected, Ok(307));
    let lines = buffer.taken();
    let [fine, refused] = &lines[..] else {
        unreachable!("two calls are two lines: {lines:?}");
    };
    assert_eq!(
        (fine.level, fine.message.as_str()),
        (Level::DEBUG, "outbound call finished")
    );
    assert_eq!(text(fine, "attempts"), Some("1"));
    assert_eq!(
        (refused.level, refused.message.as_str()),
        (Level::WARN, "outbound call failed")
    );
    assert_eq!(text(refused, "destination"), Some("release"));
    assert!(!refused.fields.contains_key("error"));
}

#[tokio::test]
async fn a_peer_with_a_credential_or_a_query_is_never_on_the_line() {
    let _turn = LINES.lock().await;
    let (buffer, _guard) = capture();
    Unit::new(Operation::OidcJwks)
        .run(async {
            // Userinfo is no host, and a query is no path.
            note_peer("planted-user:planted-secret@id.example", Some("/keys"));
            note_status(200);
        })
        .await;
    Unit::new(Operation::OidcJwks)
        .run(async {
            note_peer("id.example", Some("/keys?token=planted-secret"));
            note_upstream_code("a message that quotes planted-secret");
            note_status(200);
        })
        .await;
    let lines = buffer.taken();
    let [first, second] = &lines[..] else {
        unreachable!("two calls are two lines: {lines:?}");
    };
    assert!(!first.fields.contains_key("peer_host"));
    assert_eq!(text(second, "peer_host"), Some("id.example"));
    assert!(!second.fields.contains_key("peer_path"));
    for line in &lines {
        let all = format!("{} {:?}", line.message, line.fields);
        assert!(!all.contains("planted"), "a secret was logged: {all}");
    }
}

#[tokio::test]
async fn an_outbound_call_dropped_mid_flight_says_it_was_cancelled() {
    let _turn = LINES.lock().await;
    let (buffer, _guard) = capture();
    let call = Unit::new(Operation::GuestCommand).run(async {
        std::future::pending::<()>().await;
    });
    // A cancelled allocation drops its work the same way.
    let waited = tokio::time::timeout(Duration::from_millis(20), call).await;
    assert!(waited.is_err());
    let lines = buffer.taken();
    let [line] = &lines[..] else {
        unreachable!("one call is one line: {lines:?}");
    };
    assert_eq!(
        (line.level, line.message.as_str()),
        (Level::WARN, "outbound call cancelled")
    );
    assert_eq!(text(line, "op"), Some("guest.command"));
    assert_eq!(text(line, "destination"), Some("guest"));
}

#[tokio::test]
async fn a_slow_outbound_call_is_warned_about_above_the_threshold_only() {
    let _turn = LINES.lock().await;
    let (buffer, _guard) = capture();
    let before = slow_outbound_threshold();
    set_slow_outbound_threshold(Duration::from_millis(5));
    Unit::new(Operation::TartCommand)
        .run(tokio::time::sleep(Duration::from_millis(25)))
        .await;
    set_slow_outbound_threshold(Duration::ZERO);
    Unit::new(Operation::TartCommand)
        .run(tokio::time::sleep(Duration::from_millis(25)))
        .await;
    set_slow_outbound_threshold(before);
    let lines = buffer.taken();
    let [slow, unjudged] = &lines[..] else {
        unreachable!("two calls are two lines: {lines:?}");
    };
    assert_eq!(
        (slow.level, slow.message.as_str()),
        (Level::WARN, "slow outbound call")
    );
    assert_eq!(text(slow, "slow_outbound_ms"), Some("5"));
    assert_eq!(unjudged.message, "outbound call finished");
}

#[tokio::test]
async fn work_inside_the_process_keeps_its_debug_line_and_names_its_allocation() {
    let _turn = LINES.lock().await;
    let (buffer, _guard) = capture();
    Unit::new(Operation::Allocation)
        .with_allocation(allocation())
        .run(async {
            tracing::info!("allocation state changed");
        })
        .await;
    let lines = buffer.taken();
    let [inside, closing] = &lines[..] else {
        unreachable!("the unit's own line follows what it logged: {lines:?}");
    };
    assert_eq!(text(inside, "op"), Some("allocation.lifecycle"));
    assert_eq!(text(inside, "allocation_id"), Some(ALLOCATION));
    assert_eq!(
        (closing.level, closing.message.as_str()),
        (Level::DEBUG, "operation finished")
    );
    assert_eq!(text(closing, "failed"), Some("false"));
}

#[tokio::test]
async fn work_called_off_from_outside_ends_cancelled_and_any_other_error_failed() {
    let _turn = LINES.lock().await;
    let (buffer, _guard) = capture();
    let failed: Result<(), &str> = Unit::new(Operation::JobWait)
        .run_cancellable(|| false, async { Err("the runner exited") })
        .await;
    let cancelled: Result<(), &str> = Unit::new(Operation::JobWait)
        .run_cancellable(|| true, async { Err("allocation was cancelled") })
        .await;
    assert!(
        failed.is_err() && cancelled.is_err(),
        "each unit returns its own error"
    );
    let lines = buffer.taken();
    let [failure, cancellation] = &lines[..] else {
        unreachable!("one closing line per unit: {lines:?}");
    };
    assert_eq!(failure.message, "operation finished");
    assert_eq!(text(failure, "failed"), Some("true"));
    assert_eq!(cancellation.message, "operation cancelled");
    assert_eq!(text(cancellation, "failed"), None);
}

#[tokio::test]
async fn a_reported_failure_says_its_reason_and_never_the_error_text() {
    let _turn = LINES.lock().await;
    let (buffer, _guard) = capture();
    let failed: Result<(), &str> = Unit::new(Operation::LibvirtHelper)
        .run_reported(
            async { Err("cannot access storage file /var/lib/libvirt/images/private.qcow2") },
            |_: &&str| "the libvirt helper failed",
        )
        .await;
    assert!(failed.is_err(), "the caller still gets the error");
    let lines = buffer.taken();
    let [line] = &lines[..] else {
        unreachable!("one closing line: {lines:?}");
    };
    assert_eq!(line.message, "outbound call failed");
    assert_eq!(text(line, "error"), Some("the libvirt helper failed"));
    assert!(!format!("{line:?}").contains("/var/lib"));
}

#[tokio::test]
async fn a_forgejo_read_that_finds_nothing_is_an_answer_and_other_calls_refused() {
    let _turn = LINES.lock().await;
    let (buffer, _guard) = capture();
    for operation in [Operation::ForgejoRequest, Operation::ForgejoRegister] {
        Unit::new(operation)
            .run(async { crate::note_status(404) })
            .await;
    }
    let lines = buffer.taken();
    let [read, register] = &lines[..] else {
        unreachable!("one closing line per call: {lines:?}");
    };
    assert_eq!(
        (read.level, read.message.as_str()),
        (Level::DEBUG, "outbound call finished")
    );
    assert_eq!(
        (register.level, register.message.as_str()),
        (Level::WARN, "outbound call failed")
    );
}

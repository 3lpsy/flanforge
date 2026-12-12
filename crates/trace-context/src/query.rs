use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use opentelemetry::trace::{Span, SpanKind, TraceContextExt, Tracer};
use opentelemetry::{Context, KeyValue, global};

use crate::operation::SCOPE;

/// The span of one statement. It carries timing only.
pub const DATABASE_QUERY: &str = "database.query";

const DEFAULT_SLOW_QUERY_MS: u64 = 200;

/// One threshold for every database the process opens; 0 turns the warning off.
static SLOW_QUERY_MS: AtomicU64 = AtomicU64::new(DEFAULT_SLOW_QUERY_MS);

/// Sets what counts as a slow statement (`logging.slow_query_ms`). Zero means never warn.
pub fn set_slow_query_threshold(threshold: Duration) {
    let millis = u64::try_from(threshold.as_millis()).unwrap_or(u64::MAX);
    SLOW_QUERY_MS.store(millis, Ordering::Relaxed);
}

pub fn slow_query_threshold() -> Duration {
    Duration::from_millis(SLOW_QUERY_MS.load(Ordering::Relaxed))
}

/// Records one finished statement: a warning when it was slow, and a span under the current
/// one. Neither holds the statement or its values, which may hold a repository or a guest name.
pub fn database_query(elapsed: Duration) {
    crate::statements::count_statement(elapsed);
    let threshold = slow_query_threshold();
    if !threshold.is_zero() && elapsed >= threshold {
        let elapsed_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        let slow_query_ms = u64::try_from(threshold.as_millis()).unwrap_or(u64::MAX);
        tracing::warn!(elapsed_ms, slow_query_ms, "slow query");
    }
    let parent = Context::current();
    if !parent.span().span_context().is_valid() {
        return;
    }
    let ended = SystemTime::now();
    let tracer = global::tracer(SCOPE);
    let mut span = tracer
        .span_builder(DATABASE_QUERY)
        .with_kind(SpanKind::Client)
        .with_start_time(ended.checked_sub(elapsed).unwrap_or(ended))
        .with_attributes([KeyValue::new("db.system.name", "sqlite")])
        .start_with_context(&tracer, &parent);
    span.end_with_timestamp(ended);
}

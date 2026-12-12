use opentelemetry::trace::TraceContextExt;
use opentelemetry::{Context, KeyValue};

/// The allocation a request or a unit addresses: its UUID, never its VM name.
pub const ALLOCATION_ATTRIBUTE: &str = "flanforge.allocation_id";
/// The Forgejo run an allocation serves, and which attempt of it.
pub const RUN_ATTRIBUTE: &str = "flanforge.run_id";
pub const ATTEMPT_ATTRIBUTE: &str = "flanforge.run_attempt";

/// Whether a value is an id and nothing else: short, and only letters, digits, `.`, `_`, `-`.
/// What does not pass is never attached to a span.
#[must_use]
pub fn is_plain_id(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

/// Whether a value is a canonical, non-nil hyphenated UUID, the only shape an allocation id
/// takes on a span.
#[must_use]
pub fn is_allocation_id(value: &str) -> bool {
    value.len() == 36
        && value != "00000000-0000-0000-0000-000000000000"
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
        })
}

/// Names the allocation a request addresses, on the request's span and its log lines. Call
/// it where the request's own `tracing` span is current: the handler.
pub fn note_allocation(id: &str) {
    if is_allocation_id(id) {
        tracing::Span::current().record("allocation_id", id);
        Context::current()
            .span()
            .set_attribute(KeyValue::new(ALLOCATION_ATTRIBUTE, id.to_owned()));
    }
}

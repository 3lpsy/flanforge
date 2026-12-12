use flanforge_trace_context::{
    ALLOCATION_ATTRIBUTE, ATTEMPT_ATTRIBUTE, DATABASE_QUERY, DESTINATION_ATTRIBUTE, DESTINATIONS,
    EXIT_CODE_ATTRIBUTE, ITEMS_ATTRIBUTE, JOB_ATTRIBUTE, MAX_ITEMS, MAX_RESENDS, Operation,
    RESEND_ATTRIBUTE, RUN_ATTRIBUTE, SCOPE, STATEMENTS_ATTRIBUTE, STATUS_ATTRIBUTE,
    is_allocation_id, is_plain_id,
};
use opentelemetry::{Value, trace::Status};
use opentelemetry_sdk::trace::SpanData;

use crate::http::REQUEST_SPAN;

/// Whether a span is one this server names. Anything else stays in the process.
pub(crate) fn is_exported_name(name: &str) -> bool {
    name == REQUEST_SPAN || name == DATABASE_QUERY || Operation::is_name(name)
}

fn is_route(value: &str) -> bool {
    value == "unmatched"
        || (value.starts_with('/')
            && value.len() <= 256
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"/_-.:{}*".contains(&byte)))
}

/// Keeps the attributes on the allow-list and drops the rest, with every event and link.
pub(crate) fn sanitize(span: &mut SpanData) {
    span.events.events.clear();
    span.links.links.clear();
    span.attributes.retain(
        |attribute| match (attribute.key.as_str(), &attribute.value) {
            ("http.request.method", Value::String(value)) => matches!(
                value.as_str(),
                "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS" | "OTHER"
            ),
            ("http.route", Value::String(value)) => is_route(value.as_str()),
            (STATUS_ATTRIBUTE, Value::I64(value)) => (100..=599).contains(value),
            ("db.system.name", Value::String(value)) => value.as_str() == "sqlite",
            ("error.type", Value::String(value)) => matches!(
                value.as_str(),
                "http.server_error"
                    | "http.body_error"
                    | "http.cancelled"
                    | "operation.failed"
                    | "operation.cancelled"
            ),
            (ALLOCATION_ATTRIBUTE, Value::String(value)) => is_allocation_id(value.as_str()),
            (RUN_ATTRIBUTE | ATTEMPT_ATTRIBUTE, Value::I64(value)) => *value > 0,
            (JOB_ATTRIBUTE, Value::String(value)) => is_plain_id(value.as_str()),
            (DESTINATION_ATTRIBUTE, Value::String(value)) => DESTINATIONS.contains(&value.as_str()),
            (RESEND_ATTRIBUTE, Value::I64(value)) => (0..=MAX_RESENDS).contains(value),
            (ITEMS_ATTRIBUTE, Value::I64(value)) => (0..=MAX_ITEMS).contains(value),
            (EXIT_CODE_ATTRIBUTE, Value::I64(value)) => i32::try_from(*value).is_ok(),
            (STATEMENTS_ATTRIBUTE, Value::I64(value)) => *value >= 0,
            _ => false,
        },
    );
    if matches!(span.status, Status::Error { .. }) {
        let category = span
            .attributes
            .iter()
            .find(|attribute| attribute.key.as_str() == "error.type")
            .map_or_else(
                || "operation.failed".into(),
                |attribute| attribute.value.to_string(),
            );
        span.status = Status::error(category);
    }
    span.instrumentation_scope = opentelemetry::InstrumentationScope::builder(SCOPE).build();
}

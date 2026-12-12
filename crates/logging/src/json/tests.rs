use super::*;
use opentelemetry::{
    Context,
    trace::{TraceContextExt, Tracer, TracerProvider},
};
use std::{
    io,
    sync::{Arc, Mutex},
};
use tracing_subscriber::layer::SubscriberExt;

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);
impl io::Write for Buffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn json_uses_active_canonical_ids_and_keeps_existing_local_fields() {
    let buffer = Buffer::default();
    let sink = buffer.clone();
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .fmt_fields(tracing_subscriber::fmt::format::JsonFields::new())
            .event_format(CorrelatedJson)
            .with_writer(move || sink.clone()),
    );
    let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder().build();
    let context = Context::new().with_span(
        provider
            .tracer("flanforge.explicit")
            .start("allocation.lifecycle"),
    );
    let expected = flanforge_trace_context::TraceIdentity {
        trace_id: context.span().span_context().trace_id().to_string(),
        span_id: context.span().span_context().span_id().to_string(),
        trace_flags: context.span().span_context().trace_flags().to_u8(),
    };
    tracing::subscriber::with_default(subscriber, || {
        {
            let _guard = context.attach();
            tracing::info!(
                trace_id = "spoof",
                span_id = "spoof",
                trace_flags = 255,
                allocation_id = "local-id",
                "existing local message"
            );
        }
        tracing::info!(trace_id = "spoof", "outside trace");
    });
    let bytes = buffer
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let text = std::str::from_utf8(&bytes).unwrap_or_else(|error| unreachable!("{error}"));
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| unreachable!("{error}")))
        .collect();
    assert_eq!(lines[0]["trace_id"], expected.trace_id);
    assert_eq!(lines[0]["span_id"], expected.span_id);
    assert_eq!(lines[0]["trace_flags"], expected.trace_flags);
    assert_eq!(lines[0]["allocation_id"], "local-id");
    assert_eq!(lines[0]["message"], "existing local message");
    assert!(lines[1].get("trace_id").is_none());
}

use std::sync::{Arc, Mutex};

use flanforge_config_model::TracingSettings;
use opentelemetry::{
    Context, KeyValue,
    trace::{
        Span, SpanContext, SpanId, TraceContextExt, TraceFlags, TraceId, TraceState, Tracer,
        TracerProvider,
    },
};
use opentelemetry_sdk::{
    Resource,
    error::OTelSdkResult,
    trace::{Sampler, SdkTracerProvider, SpanData, SpanExporter},
};

use crate::{
    TracingRuntime, context, headers,
    processor::{Processor, State},
};

#[derive(Clone, Debug)]
struct Capture(Arc<Mutex<Vec<SpanData>>>);

impl SpanExporter for Capture {
    async fn export(&self, spans: Vec<SpanData>) -> OTelSdkResult {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(spans);
        Ok(())
    }
}

#[test]
fn disabled_runtime_does_not_read_export_credentials_or_create_a_worker() {
    let settings = TracingSettings {
        endpoint: "not a URL".into(),
        headers_file: Some("/does/not/exist".into()),
        sample_rate: f64::NAN,
        ..Default::default()
    };
    let runtime = TracingRuntime::new(&settings, "9.8.7", None)
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    assert!(!runtime.is_enabled());
    assert_eq!(runtime.statistics().queued, 0);
}

#[test]
fn traceparent_requires_the_exact_supported_format_and_nonzero_ids() {
    let valid = "00-0123456789abcdef0123456789abcdef-0123456789abcdef-01";
    let parent = context::parse_parent(valid).unwrap_or_else(|| unreachable!("fixture: none"));
    assert_eq!(
        parent.trace_id().to_string(),
        "0123456789abcdef0123456789abcdef"
    );
    assert!(parent.is_remote());
    for value in [
        "",
        "00-00000000000000000000000000000000-0123456789abcdef-01",
        "00-0123456789abcdef0123456789abcdef-0000000000000000-01",
        "01-0123456789abcdef0123456789abcdef-0123456789abcdef-01",
        "00-0123456789abcdef0123456789abcdef-0123456789abcdef-01,secret",
        "00-0123456789abcdef0123456789abcdeF-0123456789abcdef-01",
    ] {
        assert!(context::parse_parent(value).is_none(), "{value}");
    }
}

#[test]
fn duplicate_parent_headers_and_all_baggage_are_ignored() {
    let value = "00-0123456789abcdef0123456789abcdef-0123456789abcdef-01";
    let mut headers = http::HeaderMap::new();
    headers.append(
        "traceparent",
        value
            .parse()
            .unwrap_or_else(|error| unreachable!("fixture: {error:?}")),
    );
    headers.insert(
        "baggage",
        "email=private@example.invalid"
            .parse()
            .unwrap_or_else(|error| unreachable!("fixture: {error:?}")),
    );
    let context = context::parent(&headers);
    assert!(context.span().span_context().is_valid());
    headers.append(
        "traceparent",
        value
            .parse()
            .unwrap_or_else(|error| unreachable!("fixture: {error:?}")),
    );
    assert!(!context::parent(&headers).span().span_context().is_valid());
}

#[test]
fn private_headers_reject_duplicates_controls_transport_fields_and_non_strings() {
    for bytes in [
        br#"{"Authorization":"first","authorization":"second"}"#.as_slice(),
        br#"{"Authorization":"first","Authorization":"second"}"#,
        br#"{"Host":"redirect.example"}"#,
        br#"{"Authorization":"secret\r\nOther: value"}"#,
        br#"{"Authorization":123}"#,
    ] {
        assert!(headers::parse(bytes).is_err());
    }
    let parsed = headers::parse(br#"{"Authorization":"Bearer secret","stream-name":"traces"}"#)
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    assert_eq!(parsed["authorization"], "Bearer secret");
    assert!(parsed["authorization"].is_sensitive());
    assert!(!format!("{parsed:?}").contains("secret"));
}

#[test]
fn explicit_processor_filters_foreign_spans_and_private_attributes() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let state = Arc::new(State::default());
    let processor = Processor::new(
        Capture(captured.clone()),
        Resource::builder_empty().build(),
        state.clone(),
    )
    .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    let provider = SdkTracerProvider::builder()
        .with_sampler(Sampler::AlwaysOn)
        .with_span_processor(processor)
        .build();
    let tracer = provider.tracer("flanforge.explicit");
    let mut span = tracer.start("http.request.handle");
    span.set_attribute(KeyValue::new("http.route", "/api/v1/allocations/{id}"));
    span.set_attribute(KeyValue::new(
        "http.request.header.authorization",
        "Bearer secret",
    ));
    span.add_event(
        "private event",
        vec![KeyValue::new("email", "private@example.invalid")],
    );
    // What an outbound call may say of itself: its kind and counts, never where it went.
    span.set_attribute(KeyValue::new("flanforge.items", 8_i64));
    span.set_attribute(KeyValue::new("http.request.resend_count", 1_i64));
    span.set_attribute(KeyValue::new("flanforge.destination", "registry.example"));
    span.set_attribute(KeyValue::new("url.full", "https://forge.example/api/v1"));
    span.end();
    provider
        .tracer("foreign.library")
        .start("http.request.handle")
        .end();
    tracer.start("raw https://feed.example/?secret=value").end();
    provider
        .force_flush()
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    provider
        .shutdown()
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    let captured = captured
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(captured.len(), 1);
    assert_eq!(
        captured[0].attributes,
        vec![
            KeyValue::new("http.route", "/api/v1/allocations/{id}"),
            KeyValue::new("flanforge.items", 8_i64),
            KeyValue::new("http.request.resend_count", 1_i64),
        ]
    );
    assert_eq!(
        captured[0].events.events,
        [] as [opentelemetry::trace::Event; 0]
    );
    assert_eq!(state.statistics.snapshot().exported, 1);
}

#[test]
fn remote_sampled_flag_cannot_override_local_zero_sampling() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let state = Arc::new(State::default());
    let processor = Processor::new(
        Capture(captured.clone()),
        Resource::builder_empty().build(),
        state,
    )
    .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    let provider = SdkTracerProvider::builder()
        .with_sampler(Sampler::TraceIdRatioBased(0.0))
        .with_span_processor(processor)
        .build();
    let parent = SpanContext::new(
        TraceId::from(42),
        SpanId::from(7),
        TraceFlags::SAMPLED,
        true,
        TraceState::default(),
    );
    let context = Context::new().with_remote_span_context(parent);
    provider
        .tracer("flanforge.explicit")
        .start_with_context("http.request.handle", &context)
        .end();
    provider
        .force_flush()
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    provider
        .shutdown()
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    assert!(
        captured
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
    );
}

#[tokio::test]
async fn explicit_context_tracks_async_polls_without_leaking_afterwards() {
    use opentelemetry::context::FutureExt;
    let provider = SdkTracerProvider::builder().build();
    let span = provider
        .tracer("flanforge.explicit")
        .start("startup.recovery");
    let context = Context::new().with_span(span);
    let expected = context.span().span_context().trace_id().to_string();
    let identity = async {
        tokio::task::yield_now().await;
        flanforge_trace_context::current_identity().unwrap_or_else(|| unreachable!("fixture: none"))
    }
    .with_context(context)
    .await;
    assert_eq!(identity.trace_id, expected);
    assert!(flanforge_trace_context::current_identity().is_none());
    provider
        .shutdown()
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
}

#[test]
fn allocation_identifiers_are_validated_independently_of_untrusted_provider_attributes() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let state = Arc::new(State::default());
    let provider = SdkTracerProvider::builder()
        .with_sampler(Sampler::AlwaysOn)
        .with_span_processor(
            Processor::new(
                Capture(captured.clone()),
                Resource::builder_empty().build(),
                state,
            )
            .unwrap_or_else(|error| unreachable!("fixture: {error:?}")),
        )
        .build();
    let tracer = provider.tracer("flanforge.explicit");
    let mut span = tracer.start("allocation.lifecycle");
    span.set_attribute(KeyValue::new(
        "flanforge.allocation_id",
        "01234567-89ab-cdef-0123-456789abcdef",
    ));
    span.set_attribute(KeyValue::new("flanforge.run_id", 42_i64));
    span.set_attribute(KeyValue::new("flanforge.run_attempt", 1_i64));
    span.set_attribute(KeyValue::new("vm.name", "private-guest"));
    span.set_attribute(KeyValue::new("process.command_args", "--token secret"));
    span.end();
    let mut invalid = tracer.start("allocation.lifecycle");
    invalid.set_attribute(KeyValue::new("flanforge.allocation_id", "private-name"));
    invalid.set_attribute(KeyValue::new("flanforge.run_id", -1_i64));
    invalid.end();
    provider
        .force_flush()
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    provider
        .shutdown()
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    let captured = captured
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(captured.len(), 2);
    assert_eq!(captured[0].attributes.len(), 3);
    assert_eq!(captured[1].attributes, [] as [opentelemetry::KeyValue; 0]);
    let rendered = format!("{captured:?}");
    assert!(!rendered.contains("private-guest"));
    assert!(!rendered.contains("secret"));
    assert!(!rendered.contains("private-name"));
}

#[tokio::test]
async fn disabled_http_middleware_does_not_propagate_remote_context() {
    use tower::ServiceExt;
    let app = axum::Router::new()
        .route("/items/{id}", axum::routing::get(|| async { "ok" }))
        .layer(axum::middleware::from_fn_with_state(
            false,
            crate::trace_request,
        ));
    let response = app
        .oneshot(
            axum::http::Request::builder()
                .uri("/items/42?private=value")
                .header(
                    "traceparent",
                    "00-0123456789abcdef0123456789abcdef-0123456789abcdef-01",
                )
                .body(axum::body::Body::empty())
                .unwrap_or_else(|error| unreachable!("fixture: {error:?}")),
        )
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error:?}"));
    assert_eq!(response.status(), 200);
    assert!(!response.headers().contains_key("traceparent"));
}

use std::{
    convert::Infallible,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

use axum::{Router, body::Body, http::Request, middleware, routing::get};
use http_body::{Body as HttpBody, Frame};
use opentelemetry::{KeyValue, global, trace::Status};
use opentelemetry_sdk::{
    error::OTelSdkResult,
    trace::{Sampler, SdkTracerProvider, SpanData, SpanExporter},
};
use tokio::sync::Notify;
use tower::ServiceExt;

#[derive(Clone, Debug)]
struct Capture(Arc<Mutex<Vec<SpanData>>>);

impl SpanExporter for Capture {
    async fn export(&self, spans: Vec<SpanData>) -> OTelSdkResult {
        self.0.lock().unwrap().extend(spans);
        Ok(())
    }
}

struct PendingBody;

impl HttpBody for PendingBody {
    type Data = axum::body::Bytes;
    type Error = Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        Poll::Pending
    }
}

fn request(path: &str) -> Request<Body> {
    Request::builder().uri(path).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn request_lifetime_marks_handler_and_body_cancellation_without_marking_success() {
    let spans = Arc::new(Mutex::new(Vec::new()));
    let provider = SdkTracerProvider::builder()
        .with_sampler(Sampler::AlwaysOn)
        .with_simple_exporter(Capture(spans.clone()))
        .build();
    global::set_tracer_provider(provider.clone());
    let entered = Arc::new(Notify::new());
    let handler_entered = entered.clone();
    let app = Router::new()
        .route(
            "/pending",
            get(move || {
                let entered = handler_entered.clone();
                async move {
                    entered.notify_one();
                    std::future::pending::<&'static str>().await
                }
            }),
        )
        .route("/complete", get(|| async { "ok" }))
        .route("/body", get(|| async { Body::new(PendingBody) }))
        .layer(middleware::from_fn_with_state(
            true,
            flanforge_telemetry::trace_request,
        ));

    let mut pending = Box::pin(app.clone().oneshot(request("/pending?private=value")));
    tokio::select! {
        () = entered.notified() => {},
        result = &mut pending => panic!("pending handler returned: {}", result.is_ok()),
    }
    drop(pending);

    let complete = app.clone().oneshot(request("/complete")).await.unwrap();
    assert!(complete.headers().contains_key("traceparent"));
    assert_eq!(
        axum::body::to_bytes(complete.into_body(), 16)
            .await
            .unwrap(),
        "ok"
    );
    let body = app.oneshot(request("/body")).await.unwrap();
    assert!(body.headers().contains_key("traceparent"));
    drop(body);

    provider.force_flush().unwrap();
    provider.shutdown().unwrap();
    let spans = spans.lock().unwrap();
    assert_eq!(spans.len(), 3);
    for route in ["/pending", "/complete", "/body"] {
        let selected: Vec<_> = spans
            .iter()
            .filter(|span| {
                span.attributes
                    .contains(&KeyValue::new("http.route", route))
            })
            .collect();
        assert_eq!(selected.len(), 1, "{route}");
        let span = selected[0];
        let cancelled = span
            .attributes
            .contains(&KeyValue::new("error.type", "http.cancelled"));
        assert_eq!(cancelled, route != "/complete", "{route}");
        assert_eq!(
            matches!(span.status, Status::Error { .. }),
            cancelled,
            "{route}"
        );
        assert!(!format!("{:?}", span.attributes).contains("private"));
        let has_status = span
            .attributes
            .iter()
            .any(|attribute| attribute.key.as_str() == "http.response.status_code");
        assert_eq!(has_status, route != "/pending", "{route}");
    }
}

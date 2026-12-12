use std::{
    convert::Infallible,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    task::{Context, Poll},
};

use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    extract::ConnectInfo,
    middleware,
    response::Response,
    routing::get,
};
use http::Request;
use http_body::{Body as HttpBody, Frame};
use opentelemetry::trace::Status;
use opentelemetry_sdk::{
    error::OTelSdkResult,
    trace::{SdkTracerProvider, SpanData, SpanExporter},
};
use tower::ServiceExt;

const TRACE: &str = "0123456789abcdef0123456789abcdef";
const PARENT: &str = "0123456789abcdef";

#[derive(Debug, Clone)]
struct Capture(Arc<Mutex<Vec<SpanData>>>);
impl SpanExporter for Capture {
    async fn export(&self, spans: Vec<SpanData>) -> OTelSdkResult {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(spans);
        Ok(())
    }
}

/// An event stream that never sends: only the client closing ends it.
struct OpenStream;
impl HttpBody for OpenStream {
    type Data = Bytes;
    type Error = Infallible;
    fn poll_frame(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        Poll::Pending
    }
}

fn fixture<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("fixture: {error:?}"))
}

/// A request carrying a sampled parent, from `peer` when one is given.
fn request(path: &str, peer: Option<[u8; 4]>) -> Request<Body> {
    let mut request = fixture(
        Request::builder()
            .uri(path)
            .header("authorization", "Bearer secret")
            .header("baggage", "user=private")
            .header("traceparent", format!("00-{TRACE}-{PARENT}-01"))
            .body(Body::empty()),
    );
    if let Some(peer) = peer {
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from((peer, 40_000))));
    }
    request
}

fn span_for<'a>(spans: &'a [SpanData], route: &str) -> &'a SpanData {
    spans
        .iter()
        .find(|span| format!("{:?}", span.attributes).contains(route))
        .unwrap_or_else(|| unreachable!("no span for {route}: {spans:?}"))
}

// One test: the tracer provider is global to the process.
#[tokio::test]
async fn front_continues_a_trace_others_do_not_and_a_closed_event_stream_is_no_error() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let provider = SdkTracerProvider::builder()
        .with_simple_exporter(Capture(captured.clone()))
        .build();
    opentelemetry::global::set_tracer_provider(provider.clone());
    let router = Router::new()
        .route(
            "/api/v1/allocations/{id}",
            get(|| async {
                let identity = flanforge_trace_context::current_identity()
                    .unwrap_or_else(|| unreachable!("the request has no trace"));
                assert_eq!(identity.trace_id, TRACE);
                "ok"
            }),
        )
        .route("/remote", get(|| async { "ok" }))
        .route(
            "/events",
            get(|| async {
                fixture(
                    Response::builder()
                        .header("content-type", "text/event-stream")
                        .body(Body::new(OpenStream)),
                )
            }),
        )
        .route("/healthz", get(|| async { "ok" }))
        .layer(middleware::from_fn_with_state(
            true,
            flanforge_telemetry::trace_request,
        ));
    let send = |request| router.clone().oneshot(request);

    let front = fixture(
        send(request(
            "/api/v1/allocations/private-id?token=secret",
            Some([127, 0, 0, 1]),
        ))
        .await,
    );
    let header = fixture(front.headers()["traceparent"].to_str()).to_owned();
    assert!(header.starts_with(&format!("00-{TRACE}-")));
    fixture(to_bytes(front.into_body(), 128).await);

    // A runner on the network, and a request with no known peer, start their own trace.
    for peer in [Some([192, 0, 2, 10]), None] {
        let remote = fixture(send(request("/remote", peer)).await);
        let header = fixture(remote.headers()["traceparent"].to_str()).to_owned();
        assert!(!header.contains(TRACE), "a remote peer chose the trace");
        fixture(to_bytes(remote.into_body(), 128).await);
    }

    // The browser closes the stream: the span ended with the head and stays successful.
    let stream = fixture(send(request("/events", Some([127, 0, 0, 1]))).await);
    assert!(stream.headers().contains_key("traceparent"));
    drop(stream);

    let probe = fixture(send(request("/healthz", Some([127, 0, 0, 1]))).await);
    assert!(!probe.headers().contains_key("traceparent"));
    fixture(to_bytes(probe.into_body(), 128).await);
    fixture(provider.shutdown());

    let spans = captured.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(spans.len(), 4);
    let allocation = span_for(&spans, "/api/v1/allocations/{id}");
    assert_eq!(allocation.parent_span_id.to_string(), PARENT);
    let attributes = format!("{:?}", allocation.attributes);
    assert!(!attributes.contains("private") && !attributes.contains("secret"));
    for span in spans
        .iter()
        .filter(|span| format!("{:?}", span.attributes).contains("/remote"))
    {
        assert_ne!(span.span_context.trace_id().to_string(), TRACE);
    }
    let events = span_for(&spans, "/events");
    assert!(!matches!(events.status, Status::Error { .. }), "{events:?}");
    assert!(!format!("{:?}", events.attributes).contains("error.type"));
    assert!(flanforge_trace_context::current_identity().is_none());
}

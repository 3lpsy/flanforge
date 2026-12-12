use std::{convert::Infallible, time::Duration};

use axum::{
    http::StatusCode,
    response::sse::{Event as SseEvent, KeepAlive},
};
use tokio::sync::Semaphore;

use super::bound::bounded_sse_with;

fn endless() -> impl futures_util::Stream<Item = Result<SseEvent, Infallible>> + Send + 'static {
    futures_util::stream::pending()
}

/// Streams must never take the connection permits the allocation API needs.
#[tokio::test]
async fn a_full_stream_pool_refuses_and_a_closed_stream_frees_its_slot() {
    static SLOTS: Semaphore = Semaphore::const_new(1);
    let first = bounded_sse_with(&SLOTS, endless(), KeepAlive::new(), None);
    assert_eq!(first.status(), StatusCode::OK);
    let refused = bounded_sse_with(&SLOTS, endless(), KeepAlive::new(), None);
    assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);

    drop(first);
    assert_eq!(SLOTS.available_permits(), 1);
    let again = bounded_sse_with(&SLOTS, endless(), KeepAlive::new(), None);
    assert_eq!(again.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_stream_with_a_lifetime_ends_and_gives_its_slot_back() {
    static SLOTS: Semaphore = Semaphore::const_new(1);
    let response = bounded_sse_with(
        &SLOTS,
        endless(),
        KeepAlive::new(),
        Some(Duration::from_millis(50)),
    );
    let body = tokio::time::timeout(
        Duration::from_secs(5),
        axum::body::to_bytes(response.into_body(), 4_096),
    )
    .await;
    assert!(
        matches!(body, Ok(Ok(_))),
        "the stream outlived its lifetime"
    );
    assert_eq!(SLOTS.available_permits(), 1);
}

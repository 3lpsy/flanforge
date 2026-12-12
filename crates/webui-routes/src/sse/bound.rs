use std::{convert::Infallible, time::Duration};

use axum::response::{
    IntoResponse, Response,
    sse::{Event as SseEvent, KeepAlive, Sse},
};
use futures_util::{Stream, StreamExt};
use tokio::sync::Semaphore;

use crate::fault_response;

/// Streams share the listener's connection permits with the allocation API, so
/// they get a quarter of them and no more.
const MAX_STREAMS: usize = 32;

/// How long a read-tier stream lives before the browser's `EventSource`
/// reconnects, so a forgotten or finished stream gives its slot back.
pub(super) const READ_STREAM_LIFETIME: Duration = Duration::from_mins(15);

static STREAMS: Semaphore = Semaphore::const_new(MAX_STREAMS);

/// Serves `stream` as SSE while a stream slot is free, ending it after
/// `lifetime` when one is given; 503 when every slot is taken.
pub(super) fn bounded_sse<S>(
    stream: S,
    keep_alive: KeepAlive,
    lifetime: Option<Duration>,
) -> Response
where
    S: Stream<Item = Result<SseEvent, Infallible>> + Send + 'static,
{
    bounded_sse_with(&STREAMS, stream, keep_alive, lifetime)
}

pub(super) fn bounded_sse_with<S>(
    slots: &'static Semaphore,
    stream: S,
    keep_alive: KeepAlive,
    lifetime: Option<Duration>,
) -> Response
where
    S: Stream<Item = Result<SseEvent, Infallible>> + Send + 'static,
{
    let Ok(permit) = slots.try_acquire() else {
        return fault_response(&flanforge_handlers::WebuiFault::Unavailable(
            "too many open event streams",
        ));
    };
    // The permit lives in the stream, so the slot frees when the body drops.
    let held = stream.map(move |item| {
        let _slot = &permit;
        item
    });
    match lifetime {
        Some(lifetime) => Sse::new(held.take_until(tokio::time::sleep(lifetime)))
            .keep_alive(keep_alive)
            .into_response(),
        None => Sse::new(held).keep_alive(keep_alive).into_response(),
    }
}

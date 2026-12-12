//! Typed API client context, browser transport reporting, and SSE/timer helpers.

// Dioxus components use PascalCase function names.
#![allow(non_snake_case)]

mod context;
mod provider;
mod sleep;
mod sse;
mod transport;

pub use context::{ApiContext, WebApiClient};
pub use flanforge_apiclient::{ApiClientError, ApiFailure, Method, wire};
pub use provider::{ApiProvider, use_api};
pub use sleep::sleep_ms;
pub use sse::SseStream;
pub use transport::WebTransport;

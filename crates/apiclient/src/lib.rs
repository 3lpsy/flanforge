//! Typed `/api/v1` client for both the browser and native callers.

mod client;
mod error;
mod failure;
mod http;
mod request;
mod transport;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;

pub use client::ApiClient;
pub use error::ApiClientError;
pub use failure::ApiFailure;
pub use flanforge_wire as wire;
pub use http::HttpTransport;
pub use request::{ApiRequest, ApiResponse, Method};
pub use transport::Transport;

use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE};

use super::url::{CSRF_HEADER, base, join};
use crate::{ApiClientError, ApiRequest, ApiResponse, Method, Transport};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// HTTP through `reqwest` and rustls for native callers and tests.
#[derive(Clone, Debug)]
pub struct HttpTransport {
    http: reqwest::Client,
    base: String,
}

impl HttpTransport {
    /// Targets `base_url` (for example `http://127.0.0.1:8080`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiClientError::Transport`] when the underlying HTTP client fails to build.
    pub fn new(base_url: &str) -> Result<Self, ApiClientError> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(transport_error)?;
        Ok(Self {
            http,
            base: base(base_url),
        })
    }
}

impl Transport for HttpTransport {
    async fn send(&self, request: ApiRequest) -> Result<ApiResponse, ApiClientError> {
        let method = match request.method {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
            Method::Put => reqwest::Method::PUT,
            Method::Patch => reqwest::Method::PATCH,
            Method::Delete => reqwest::Method::DELETE,
        };
        let mut builder = self
            .http
            .request(method, join(&self.base, &request))
            .header(ACCEPT, "application/json");
        if request.method != Method::Get {
            builder = builder
                .header(CONTENT_TYPE, "application/json")
                .header(CSRF_HEADER, "1");
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        let response = builder.send().await.map_err(transport_error)?;
        let status = response.status().as_u16();
        let body = response.text().await.map_err(transport_error)?;
        Ok(ApiResponse { status, body })
    }
}

// Strip the URL from reqwest errors so callers never log query parameters or hosts.
fn transport_error(error: reqwest::Error) -> ApiClientError {
    ApiClientError::Transport(error.without_url().to_string())
}

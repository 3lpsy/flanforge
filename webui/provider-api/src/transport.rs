use flanforge_apiclient::{ApiClientError, ApiFailure, ApiRequest, ApiResponse, Transport};

/// Maximum characters of an error response body attached to a telemetry report.
const SERVER_BODY_LIMIT: usize = 2048;

/// Same-origin browser transport with RUM user clearing on 401 and error reporting.
#[derive(Clone, Debug)]
pub struct WebTransport {
    http: Http,
}

impl WebTransport {
    #[must_use]
    pub const fn same_origin() -> Self {
        Self {
            http: Http::same_origin(),
        }
    }
}

impl Transport for WebTransport {
    async fn send(&self, request: ApiRequest) -> Result<ApiResponse, ApiClientError> {
        let response = self.http.send(request).await?;
        // Stop telemetry on expired authentication without changing retained UI state.
        if response.status == 401 {
            flanforge_webui_rum::clear_user();
        }
        Ok(response)
    }

    fn report(&self, failure: &ApiFailure<'_>) {
        let method = failure.method.as_str();
        let url = failure.url();
        match failure.error {
            ApiClientError::Unauthorized | ApiClientError::Forbidden => {}
            ApiClientError::Http { status, .. } => {
                let body: String = failure
                    .body
                    .unwrap_or_default()
                    .chars()
                    .take(SERVER_BODY_LIMIT)
                    .collect();
                flanforge_webui_logging::error!(
                    target: "flanforge_webui_provider_api::server",
                    error_kind = "server",
                    http_status = *status,
                    http_method = method,
                    url = url.as_str(),
                    server_error = body.as_str(),
                    "{method} {url} failed with HTTP {status}: {body}"
                );
            }
            ApiClientError::Transport(message) => {
                flanforge_webui_logging::error!(
                    target: "flanforge_webui_provider_api::transport",
                    error_kind = "transport",
                    http_method = method,
                    url = url.as_str(),
                    "{method} {url} got no answer: {message}"
                );
            }
            ApiClientError::Decode(message) => {
                flanforge_webui_logging::error!(
                    target: "flanforge_webui_provider_api::decode",
                    http_method = method,
                    url = url.as_str(),
                    "{method} {url} returned a body the client cannot decode: {message}"
                );
            }
            ApiClientError::Request(message) => {
                flanforge_webui_logging::error!(
                    target: "flanforge_webui_provider_api::request",
                    http_method = method,
                    url = url.as_str(),
                    "{method} {url} refused locally: {message}"
                );
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
use flanforge_apiclient::HttpTransport as Http;

/// Host build stub so `--workspace` clippy and pure-logic tests compile outside a browser.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
struct Http;

#[cfg(not(target_arch = "wasm32"))]
impl Http {
    const fn same_origin() -> Self {
        Self
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Transport for Http {
    fn send(
        &self,
        _request: ApiRequest,
    ) -> impl Future<Output = Result<ApiResponse, ApiClientError>> {
        std::future::ready(Err(ApiClientError::Transport(
            "the web client runs in a browser only".to_owned(),
        )))
    }
}

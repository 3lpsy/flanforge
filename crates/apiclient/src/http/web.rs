use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Request, RequestCredentials, RequestInit, Response};

use super::url::{CSRF_HEADER, base, join};
use crate::{ApiClientError, ApiRequest, ApiResponse, Method, Transport};

/// Same-origin or explicit-origin HTTP through the browser's `fetch`.
#[derive(Clone, Debug)]
pub struct HttpTransport {
    base: String,
}

impl HttpTransport {
    /// Targets an explicit origin; returns `Result` to match the native constructor.
    ///
    /// # Errors
    ///
    /// Infallible on `wasm32`, kept fallible for API parity with native.
    pub fn new(base_url: &str) -> Result<Self, ApiClientError> {
        Ok(Self {
            base: base(base_url),
        })
    }

    /// Calls the page's own origin; cookies ride along via `credentials: same-origin`.
    #[must_use]
    pub const fn same_origin() -> Self {
        Self {
            base: String::new(),
        }
    }
}

impl Transport for HttpTransport {
    async fn send(&self, request: ApiRequest) -> Result<ApiResponse, ApiClientError> {
        let init = RequestInit::new();
        init.set_method(request.method.as_str());
        init.set_credentials(RequestCredentials::SameOrigin);
        if let Some(body) = request.body.as_deref() {
            init.set_body(&JsValue::from_str(body));
        }
        let target = join(&self.base, &request);
        let fetch_request = Request::new_with_str_and_init(&target, &init)
            .map_err(|error| ApiClientError::Transport(format!("{error:?}")))?;
        let headers = fetch_request.headers();
        let set = |name: &str, value: &str| {
            headers
                .set(name, value)
                .map_err(|error| ApiClientError::Transport(format!("{error:?}")))
        };
        set("accept", "application/json")?;
        if request.method != Method::Get {
            set("content-type", "application/json")?;
            set(CSRF_HEADER, "1")?;
        }

        let window =
            web_sys::window().ok_or_else(|| ApiClientError::Transport("no window".to_owned()))?;
        let response = JsFuture::from(window.fetch_with_request(&fetch_request))
            .await
            .map_err(|error| ApiClientError::Transport(format!("{error:?}")))?;
        let response: Response = response
            .dyn_into()
            .map_err(|_| ApiClientError::Transport("not a Response".to_owned()))?;
        let status = response.status();
        let body = match response.text() {
            Ok(promise) => JsFuture::from(promise)
                .await
                .ok()
                .and_then(|value| value.as_string())
                .unwrap_or_default(),
            Err(_) => String::new(),
        };
        Ok(ApiResponse { status, body })
    }
}

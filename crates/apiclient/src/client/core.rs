use serde::{Serialize, de::DeserializeOwned};

use crate::failure::Sent;
use crate::{ApiClientError, ApiRequest, HttpTransport, Method, Transport};

/// Typed client of one flanforge daemon over a pluggable [`Transport`].
#[derive(Clone, Debug)]
pub struct ApiClient<T = HttpTransport> {
    transport: T,
}

impl<T: Transport> ApiClient<T> {
    #[must_use]
    pub const fn new(transport: T) -> Self {
        Self { transport }
    }

    #[cfg(test)]
    pub(crate) const fn transport_ref_for_test(&self) -> &T {
        &self.transport
    }

    /// Sends a GET request and decodes the JSON response body.
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP status, or JSON decode errors.
    pub async fn get_json<R: DeserializeOwned>(&self, path: &str) -> Result<R, ApiClientError> {
        self.json(request_from_path(Method::Get, path)).await
    }

    /// Sends a request with a JSON body and decodes the JSON response body.
    ///
    /// # Errors
    ///
    /// Returns serialization, transport, HTTP status, or JSON decode errors.
    pub async fn send_json<B: Serialize, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
    ) -> Result<R, ApiClientError> {
        let mut request = request_from_path(method, path);
        let serialized = serde_json::to_string(body)
            .map_err(|_| ApiClientError::Request("request body could not be serialized as JSON"))?;
        request = request.with_body(serialized);
        self.json(request).await
    }

    /// Sends a request whose success carries no required response body.
    ///
    /// # Errors
    ///
    /// Returns serialization, transport, or HTTP status errors.
    pub async fn send_empty<B: Serialize>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<(), ApiClientError> {
        let mut request = request_from_path(method, path);
        if let Some(body) = body {
            let serialized = serde_json::to_string(body).map_err(|_| {
                ApiClientError::Request("request body could not be serialized as JSON")
            })?;
            request = request.with_body(serialized);
        }
        self.empty(request).await
    }

    pub(crate) async fn json<R: DeserializeOwned>(
        &self,
        request: ApiRequest,
    ) -> Result<R, ApiClientError> {
        let (sent, body) = self.execute(request).await?;
        serde_json::from_str(&body).map_err(|error| {
            self.failed(
                &sent,
                ApiClientError::Decode(error.to_string()),
                Some(&body),
            )
        })
    }

    pub(crate) async fn empty(&self, request: ApiRequest) -> Result<(), ApiClientError> {
        self.execute(request).await.map(|_| ())
    }

    async fn execute(&self, request: ApiRequest) -> Result<(Sent, String), ApiClientError> {
        let sent = Sent::of(&request);
        let response = match self.transport.send(request).await {
            Ok(response) => response,
            Err(error) => return Err(self.failed(&sent, error, None)),
        };
        if (200..300).contains(&response.status) {
            return Ok((sent, response.body));
        }
        let error = ApiClientError::from_response(response.status, &response.body);
        Err(self.failed(&sent, error, Some(&response.body)))
    }

    fn failed(&self, sent: &Sent, error: ApiClientError, body: Option<&str>) -> ApiClientError {
        self.transport.report(&sent.failure(&error, body));
        error
    }
}

fn request_from_path(method: Method, path: &str) -> ApiRequest {
    match path.split_once('?') {
        Some((base, query)) => ApiRequest::new(method, base).with_query(query),
        None => ApiRequest::new(method, path),
    }
}

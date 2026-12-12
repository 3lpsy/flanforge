use flanforge_wire::{LoginRequest, WebuiMeta};

use crate::{ApiClient, ApiClientError, ApiRequest, Method, Transport};

impl<T: Transport> ApiClient<T> {
    /// Fetches the SPA bootstrap document (`GET /api/v1/meta`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn meta(&self) -> Result<WebuiMeta, ApiClientError> {
        self.json(ApiRequest::new(Method::Get, "/api/v1/meta"))
            .await
    }

    /// Signs in with username and password (`POST /api/v1/session`).
    ///
    /// # Errors
    ///
    /// Returns transport or HTTP errors.
    pub async fn login(&self, request: &LoginRequest) -> Result<(), ApiClientError> {
        self.send_empty(Method::Post, "/api/v1/session", Some(request))
            .await
    }

    /// Signs out the current session (`DELETE /api/v1/session`).
    ///
    /// # Errors
    ///
    /// Returns transport or HTTP errors.
    pub async fn logout(&self) -> Result<(), ApiClientError> {
        self.empty(ApiRequest::new(Method::Delete, "/api/v1/session"))
            .await
    }
}

use flanforge_wire::{
    ConfigUpdate, ConfigUpdateResult, ConfigView, ProfileCreate, ProfileDelete, ProfileDeleteResult,
};

use crate::http::url::encode_segment;
use crate::{ApiClient, ApiClientError, ApiRequest, Method, Transport};

impl<T: Transport> ApiClient<T> {
    /// Fetches the schema-driven configuration document (`GET /api/v1/config`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn config(&self) -> Result<ConfigView, ApiClientError> {
        self.json(ApiRequest::new(Method::Get, "/api/v1/config"))
            .await
    }

    /// Applies versioned configuration edits (`PATCH /api/v1/config`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn update_config(
        &self,
        update: &ConfigUpdate,
    ) -> Result<ConfigUpdateResult, ApiClientError> {
        self.send_json(Method::Patch, "/api/v1/config", update)
            .await
    }

    /// Creates a new profile (`PUT /api/v1/profiles/{name}`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn create_profile(
        &self,
        name: &str,
        request: &ProfileCreate,
    ) -> Result<ConfigUpdateResult, ApiClientError> {
        let path = format!("/api/v1/profiles/{}", encode_segment(name));
        self.send_json(Method::Put, &path, request).await
    }

    /// Removes a profile (`DELETE /api/v1/profiles/{name}`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn delete_profile(
        &self,
        name: &str,
        request: &ProfileDelete,
    ) -> Result<ProfileDeleteResult, ApiClientError> {
        let path = format!("/api/v1/profiles/{}", encode_segment(name));
        self.send_json(Method::Delete, &path, request).await
    }
}

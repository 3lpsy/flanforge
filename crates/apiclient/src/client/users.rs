use flanforge_wire::{CreateUserRequest, SetPasswordRequest, WebuiUserInfo};

use crate::{ApiClient, ApiClientError, ApiRequest, Method, Transport};

impl<T: Transport> ApiClient<T> {
    /// Lists web UI user accounts (`GET /api/v1/users`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn users(&self) -> Result<Vec<WebuiUserInfo>, ApiClientError> {
        self.json(ApiRequest::new(Method::Get, "/api/v1/users"))
            .await
    }

    /// Creates a new local web UI account (`POST /api/v1/users`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn create_user(
        &self,
        request: &CreateUserRequest,
    ) -> Result<WebuiUserInfo, ApiClientError> {
        self.send_json(Method::Post, "/api/v1/users", request).await
    }

    /// Deletes a web UI user account (`DELETE /api/v1/users/{id}`).
    ///
    /// # Errors
    ///
    /// Returns transport or HTTP errors.
    pub async fn delete_user(&self, id: i64) -> Result<(), ApiClientError> {
        self.empty(ApiRequest::new(
            Method::Delete,
            format!("/api/v1/users/{id}"),
        ))
        .await
    }

    /// Resets a local user's password (`POST /api/v1/users/{id}/password`).
    ///
    /// # Errors
    ///
    /// Returns transport or HTTP errors.
    pub async fn set_user_password(
        &self,
        id: i64,
        request: &SetPasswordRequest,
    ) -> Result<(), ApiClientError> {
        self.send_empty(
            Method::Post,
            &format!("/api/v1/users/{id}/password"),
            Some(request),
        )
        .await
    }
}

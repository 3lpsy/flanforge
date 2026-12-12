use std::fmt::Write as _;

use flanforge_wire::{
    AllocationDetail, AllocationPage, AllocationView, EventPage, HotGuestView, HotRetireRequest,
    StatusView, WarmImageReapMode, WarmImageReapRequest, WarmImageReapResult, WarmImageView,
};

use crate::http::url::encode_segment;
use crate::{ApiClient, ApiClientError, ApiRequest, Method, Transport};

impl<T: Transport> ApiClient<T> {
    /// Fetches daemon runtime health, capacity, advisories, and warm images (`GET /api/v1/status`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn status(&self) -> Result<StatusView, ApiClientError> {
        self.json(ApiRequest::new(Method::Get, "/api/v1/status"))
            .await
    }

    /// Lists live allocations (`GET /api/v1/allocations`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn allocations(&self) -> Result<Vec<AllocationView>, ApiClientError> {
        self.json(ApiRequest::new(Method::Get, "/api/v1/allocations"))
            .await
    }

    /// Pages durable allocation history (`GET /api/v1/allocations/history`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn allocation_history(
        &self,
        limit: u64,
        before: Option<&str>,
    ) -> Result<AllocationPage, ApiClientError> {
        let mut query = format!("limit={limit}");
        if let Some(cursor) = before.filter(|value| !value.is_empty()) {
            let _ = write!(query, "&before={}", encode_segment(cursor));
        }
        self.json(ApiRequest::new(Method::Get, "/api/v1/allocations/history").with_query(query))
            .await
    }

    /// Fetches one allocation record, live projection, and timeline (`GET /api/v1/allocations/{id}`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn allocation_detail(&self, id: &str) -> Result<AllocationDetail, ApiClientError> {
        let path = format!("/api/v1/allocations/{}", encode_segment(id));
        self.json(ApiRequest::new(Method::Get, path)).await
    }

    /// Cancels a live allocation (`DELETE /api/v1/allocations/{id}`).
    ///
    /// # Errors
    ///
    /// Returns transport or HTTP errors.
    pub async fn cancel_allocation(&self, id: &str) -> Result<(), ApiClientError> {
        let path = format!("/api/v1/allocations/{}", encode_segment(id));
        self.empty(ApiRequest::new(Method::Delete, path)).await
    }

    /// Lists hot pool guests (`GET /api/v1/hot`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn hot_guests(&self) -> Result<Vec<HotGuestView>, ApiClientError> {
        self.json(ApiRequest::new(Method::Get, "/api/v1/hot")).await
    }

    /// Drains or evicts a hot guest (`POST /api/v1/hot/{name}/retire`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn retire_hot_guest(
        &self,
        name: &str,
        evict: bool,
    ) -> Result<Vec<HotGuestView>, ApiClientError> {
        let path = format!("/api/v1/hot/{}/retire", encode_segment(name));
        self.send_json(Method::Post, &path, &HotRetireRequest { evict })
            .await
    }

    /// Lists warm images (`GET /api/v1/warm`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn warm_images(&self) -> Result<Vec<WarmImageView>, ApiClientError> {
        self.json(ApiRequest::new(Method::Get, "/api/v1/warm"))
            .await
    }

    /// Reclaims unused warm generations for a profile (`POST /api/v1/warm-images/{profile}/reap`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn reap_warm_images(
        &self,
        profile: &str,
        mode: WarmImageReapMode,
    ) -> Result<WarmImageReapResult, ApiClientError> {
        let path = format!("/api/v1/warm-images/{}/reap", encode_segment(profile));
        self.send_json(Method::Post, &path, &WarmImageReapRequest { mode })
            .await
    }

    /// Pages durable daemon events (`GET /api/v1/events`).
    ///
    /// # Errors
    ///
    /// Returns transport, HTTP, or JSON decode errors.
    pub async fn events(
        &self,
        limit: u64,
        kind: Option<&str>,
        before: Option<i64>,
    ) -> Result<EventPage, ApiClientError> {
        let mut query = format!("limit={limit}");
        if let Some(kind) = kind.filter(|value| !value.is_empty()) {
            let _ = write!(query, "&kind={}", encode_segment(kind));
        }
        if let Some(before) = before {
            let _ = write!(query, "&before={before}");
        }
        self.json(ApiRequest::new(Method::Get, "/api/v1/events").with_query(query))
            .await
    }
}

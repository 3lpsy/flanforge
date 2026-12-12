//! Wire schema for `uishot` fixture bundles.

use std::collections::BTreeMap;

use flanforge_wire::WebuiErrorBody;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Current `uishot` fixture schema version.
pub const SCHEMA_VERSION: u32 = 1;

/// Full fixture bundle emitted by `--all` or no arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureBundle {
    pub schema_version: u32,
    pub base_path: String,
    pub scenarios: BTreeMap<String, Scenario>,
}

/// One mocked browser state and its API route responses and SSE streams.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scenario {
    pub description: String,
    pub cookies: BTreeMap<String, String>,
    pub local_storage: BTreeMap<String, String>,
    pub clock_epoch_ms: i64,
    pub routes: Vec<Route>,
    pub sse: Vec<SseRoute>,
}

/// One mocked HTTP response serialized from a real `flanforge-wire` DTO.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub method: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_contains: Option<String>,
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: Value,
}

impl Route {
    /// Constrains this mock route to requests whose body contains `needle`.
    #[must_use]
    pub fn with_body_contains(mut self, needle: impl Into<String>) -> Self {
        self.body_contains = Some(needle.into());
        self
    }

    /// Builds a 200 JSON GET route from a typed wire DTO.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if `data` fails to serialize.
    pub fn get_ok<T: Serialize>(
        path: impl Into<String>,
        data: &T,
    ) -> Result<Self, serde_json::Error> {
        Self::json("GET", path, 200, data)
    }

    /// Builds a 200 JSON POST route from a typed wire DTO.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if `data` fails to serialize.
    pub fn post_ok<T: Serialize>(
        path: impl Into<String>,
        data: &T,
    ) -> Result<Self, serde_json::Error> {
        Self::json("POST", path, 200, data)
    }

    /// Builds a 204 No Content POST route.
    #[must_use]
    pub fn post_empty(path: impl Into<String>) -> Self {
        Self::empty("POST", path)
    }

    /// Builds an error JSON GET route matching `/api/v1`'s `WebuiErrorBody` envelope.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the envelope fails to serialize.
    pub fn get_error(
        path: impl Into<String>,
        status: u16,
        message: impl Into<String>,
    ) -> Result<Self, serde_json::Error> {
        Self::error("GET", path, status, message)
    }

    /// Builds an error JSON POST route matching `/api/v1`'s `WebuiErrorBody` envelope.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the envelope fails to serialize.
    pub fn post_error(
        path: impl Into<String>,
        status: u16,
        message: impl Into<String>,
    ) -> Result<Self, serde_json::Error> {
        Self::error("POST", path, status, message)
    }

    /// Builds an error JSON PUT route matching `/api/v1`'s `WebuiErrorBody` envelope.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the envelope fails to serialize.
    pub fn put_error(
        path: impl Into<String>,
        status: u16,
        message: impl Into<String>,
    ) -> Result<Self, serde_json::Error> {
        Self::error("PUT", path, status, message)
    }

    /// Builds an error JSON PATCH route matching `/api/v1`'s `WebuiErrorBody` envelope.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the envelope fails to serialize.
    pub fn patch_error(
        path: impl Into<String>,
        status: u16,
        message: impl Into<String>,
    ) -> Result<Self, serde_json::Error> {
        Self::error("PATCH", path, status, message)
    }

    /// Builds a 204 No Content DELETE route.
    #[must_use]
    pub fn delete_empty(path: impl Into<String>) -> Self {
        Self::empty("DELETE", path)
    }

    /// Builds an error JSON DELETE route matching `/api/v1`'s `WebuiErrorBody` envelope.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the envelope fails to serialize.
    pub fn delete_error(
        path: impl Into<String>,
        status: u16,
        message: impl Into<String>,
    ) -> Result<Self, serde_json::Error> {
        Self::error("DELETE", path, status, message)
    }

    fn empty(method: &str, path: impl Into<String>) -> Self {
        Self {
            method: method.to_owned(),
            path: path.into(),
            body_contains: None,
            status: 204,
            headers: BTreeMap::new(),
            body: Value::Null,
        }
    }

    fn json<T: Serialize>(
        method: &str,
        path: impl Into<String>,
        status: u16,
        data: &T,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            method: method.to_owned(),
            path: path.into(),
            body_contains: None,
            status,
            headers: json_headers(),
            body: serde_json::to_value(data)?,
        })
    }

    fn error(
        method: &str,
        path: impl Into<String>,
        status: u16,
        message: impl Into<String>,
    ) -> Result<Self, serde_json::Error> {
        let envelope = WebuiErrorBody {
            error: message.into(),
        };
        Self::json(method, path, status, &envelope)
    }
}

/// One mocked SSE stream route delivering frames to an `EventSource` client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SseRoute {
    pub path: String,
    pub events: Vec<SseEvent>,
}

/// One mocked server-sent event frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SseEvent {
    pub event: Option<String>,
    pub id: Option<String>,
    pub data: Value,
}

impl SseEvent {
    /// Builds a default `"message"` SSE frame carrying a serialized wire payload.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if `payload` fails to serialize.
    pub fn message<T: Serialize>(
        id: impl Into<String>,
        payload: &T,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            event: None,
            id: Some(id.into()),
            data: serde_json::to_value(payload)?,
        })
    }

    /// Builds a named SSE frame (such as `"gap"`) carrying a JSON payload.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if `payload` fails to serialize.
    pub fn named<T: Serialize>(
        event: impl Into<String>,
        id: Option<String>,
        payload: &T,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            event: Some(event.into()),
            id,
            data: serde_json::to_value(payload)?,
        })
    }
}

fn json_headers() -> BTreeMap<String, String> {
    BTreeMap::from([("content-type".to_owned(), "application/json".to_owned())])
}

use flanforge_wire::WebuiErrorBody;

/// Failure returned by [`crate::ApiClient`] methods.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ApiClientError {
    /// 401 — offer login; never clear existing state over it.
    #[error("login required")]
    Unauthorized,
    /// 403 — caller is signed in but not allowed.
    #[error("not allowed")]
    Forbidden,
    /// Non-2xx response other than 401 or 403.
    #[error("{message} (HTTP {status})")]
    Http { status: u16, message: String },
    /// Transport or network failure before a response arrived.
    #[error("server unreachable: {0}")]
    Transport(String),
    /// Success response whose body could not be decoded as JSON.
    #[error("bad response: {0}")]
    Decode(String),
    /// Request refused locally before sending.
    #[error("{0}")]
    Request(&'static str),
}

impl ApiClientError {
    /// Parses a non-2xx response, unwrapping `{"error": "..."}` when present.
    pub(crate) fn from_response(status: u16, body: &str) -> Self {
        let message = serde_json::from_str::<WebuiErrorBody>(body)
            .map_or_else(|_| format!("HTTP {status}"), |envelope| envelope.error);
        match status {
            401 => Self::Unauthorized,
            403 => Self::Forbidden,
            _ => Self::Http { status, message },
        }
    }

    /// HTTP status code when the server answered.
    #[must_use]
    pub const fn status(&self) -> Option<u16> {
        match self {
            Self::Unauthorized => Some(401),
            Self::Forbidden => Some(403),
            Self::Http { status, .. } => Some(*status),
            Self::Transport(_) | Self::Decode(_) | Self::Request(_) => None,
        }
    }

    #[must_use]
    pub const fn is_unauthorized(&self) -> bool {
        matches!(self, Self::Unauthorized)
    }

    #[must_use]
    pub const fn is_forbidden(&self) -> bool {
        matches!(self, Self::Forbidden)
    }

    #[must_use]
    pub const fn is_not_found(&self) -> bool {
        matches!(self.status(), Some(404))
    }
}

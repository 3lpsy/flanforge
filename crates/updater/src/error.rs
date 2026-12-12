use flanforge_update::ReleaseError;

/// Each variant maps to one HTTP status; every message is safe to show the caller.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// The request itself is malformed (400).
    #[error("{0}")]
    Invalid(String),
    /// The daemon's state refuses it now (409).
    #[error("{0}")]
    Conflict(String),
    /// The release could not be fetched or did not verify (502).
    #[error("{0}")]
    Upstream(String),
    /// A local failure (500); the log carries the detail.
    #[error("{0}")]
    Internal(String),
}

impl From<ReleaseError> for UpdateError {
    fn from(error: ReleaseError) -> Self {
        match error {
            ReleaseError::Invalid(message) => Self::Invalid(message.to_owned()),
            ReleaseError::Rejected(message) => Self::Upstream(message.to_owned()),
        }
    }
}

impl From<std::io::Error> for UpdateError {
    fn from(error: std::io::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

pub(crate) fn conflict(message: impl Into<String>) -> UpdateError {
    UpdateError::Conflict(message.into())
}

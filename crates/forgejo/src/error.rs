use reqwest::StatusCode;
use thiserror::Error;

#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum ForgejoError {
    #[error("Forgejo is unavailable")]
    Unavailable,
    #[error("Forgejo returned a transient failure ({0})")]
    Transient(StatusCode),
    #[error("Forgejo has no such resource")]
    Absent,
    #[error("Forgejo returned a response this client cannot read")]
    Malformed,
    #[error("Forgejo rejected the runner operation")]
    Api,
    #[error("Forgejo configuration is invalid")]
    Configuration,
    #[error("Forgejo credential file is invalid")]
    Credential,
    #[error("Forgejo 15 or newer is required")]
    Unsupported,
    #[error("no runner registration token is configured for this repository")]
    MissingRegistrationToken,
    #[error("Forgejo refused the runner registration token for this repository; mint it again")]
    RegistrationRefused,
    #[error(
        "Forgejo 15 lists jobs only to repository owners: give the token's account admin on this repository through an organization team, or upgrade Forgejo to 16 or newer"
    )]
    OwnerRequired,
    #[error(
        "the Forgejo token cannot read this repository or its Actions; grant its account read access"
    )]
    ReadDenied,
}

impl ForgejoError {
    /// Whether polling the same request again can still succeed. A rejection,
    /// an absent resource, and an unreadable response cannot, so none of them
    /// is retryable.
    #[must_use]
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::Unavailable | Self::Transient(_))
    }

    /// Whether Forgejo refused this request, or the request can never be made
    /// at all. A response this client cannot read is neither: Forgejo answered,
    /// so the resource it describes may still be doing exactly what was asked.
    #[must_use]
    pub fn is_rejection(self) -> bool {
        matches!(
            self,
            Self::Absent
                | Self::Api
                | Self::Configuration
                | Self::Credential
                | Self::Unsupported
                | Self::MissingRegistrationToken
                | Self::RegistrationRefused
                | Self::OwnerRequired
                | Self::ReadDenied
        )
    }
}

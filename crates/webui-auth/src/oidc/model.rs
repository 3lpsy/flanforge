use thiserror::Error;
use url::Url;

/// Why a login leg failed. Callback errors surface to the browser only as a
/// generic retry hint; the specifics stay in the log.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum OidcError {
    #[error("identity provider unavailable: {0}")]
    Provider(&'static str),
    #[error("the login ticket is missing, expired, or replayed")]
    UnknownTicket,
    #[error("the id token was rejected: {0}")]
    Token(&'static str),
    #[error("cannot generate login material")]
    Entropy,
}

/// The relying-party settings, resolved from `[webui.oidc]` with the secret
/// already read from its file.
#[derive(Clone)]
pub struct OidcRpConfig {
    pub issuer: Url,
    pub client_id: String,
    pub client_secret: String,
    pub redirect_url: Url,
    pub scopes: Vec<String>,
    /// The id-token claim the access lists read group names from.
    pub groups_claim: String,
}

impl std::fmt::Debug for OidcRpConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OidcRpConfig")
            .field("issuer", &self.issuer.as_str())
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

/// Who the provider vouched for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedIdentity {
    pub subject: String,
    pub preferred_username: String,
    pub groups: Vec<String>,
}

/// A begun login: the browser gets the URL and carries `state` in a cookie.
#[derive(Debug)]
pub struct AuthorizeRedirect {
    pub url: Url,
    pub state: String,
}

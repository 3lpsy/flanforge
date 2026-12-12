use serde::{Deserialize, Serialize};

/// The login page's bootstrap document: what auth is available and who, if
/// anyone, is signed in. One call drives the SPA's navbar and route guards.
// Independent capability flags the client renders from; not a state machine.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WebuiMeta {
    /// Blank for anonymous callers on a private deployment.
    pub version: String,
    /// Blank for anonymous callers on a private deployment.
    pub backend: String,
    pub authdb_enabled: bool,
    pub oidc_enabled: bool,
    pub public_read_only: bool,
    /// True while authdb is on and no account exists: the login page shows
    /// the `flanforged webui user add` hint instead of a doomed form.
    pub needs_bootstrap: bool,
    pub user: Option<WebuiSessionUser>,
    /// Browser RUM settings, present only for a signed-in caller while RUM is on.
    pub rum: Option<WebuiRum>,
}

/// What the page's loader starts the SDK with. `site` empty means the page's own origin; `client_token` is public to
/// every signed-in viewer.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WebuiRum {
    #[serde(default)]
    pub tracing_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<String>,
    pub site: String,
    pub organization: String,
    pub client_token: String,
    pub service: String,
    pub env: String,
    pub version: String,
    pub session_sample_rate: u8,
}

/// The signed-in identity as pages render it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WebuiSessionUser {
    pub id: i64,
    pub username: String,
    pub auth_source: String,
}

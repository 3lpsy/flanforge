use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use url::Url;

use super::WebuiRumConfig;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebuiConfig {
    pub enabled: bool,
    pub public_read_only: bool,
    pub session_ttl_seconds: u64,
    pub request_body_limit_bytes: usize,
    /// Development override: serve the UI from this directory instead of the
    /// assets embedded at build time.
    pub dev_dist_dir: Option<PathBuf>,
    pub authdb: WebuiAuthdbConfig,
    pub oidc: WebuiOidcConfig,
    pub rum: WebuiRumConfig,
}

impl Default for WebuiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            public_read_only: false,
            session_ttl_seconds: 604_800,
            request_body_limit_bytes: 65_536,
            dev_dist_dir: None,
            authdb: WebuiAuthdbConfig::default(),
            oidc: WebuiOidcConfig::default(),
            rum: WebuiRumConfig::default(),
        }
    }
}

/// Password login against the daemon's own users table. Disable to run the
/// web UI on OIDC alone.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebuiAuthdbConfig {
    pub enabled: bool,
    pub initial_admin_password_file: Option<PathBuf>,
}

impl Default for WebuiAuthdbConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            initial_admin_password_file: None,
        }
    }
}

/// OIDC login for the web UI: the daemon is the relying party in a standard
/// authorization-code flow. Unrelated to `[oidc]`, which verifies workflow
/// tokens minted by the git server.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebuiOidcConfig {
    pub enabled: bool,
    pub issuer: Option<Url>,
    pub client_id: Option<String>,
    pub client_secret_file: Option<PathBuf>,
    pub redirect_url: Option<Url>,
    pub scopes: Vec<String>,
    /// Exact `sub` values that may sign in. Sign-in is refused unless this or
    /// `allowed_groups` admits the identity, so an issuer's whole user base is never admitted.
    pub allowed_subjects: Vec<String>,
    /// Names one of which `groups_claim` must carry.
    pub allowed_groups: Vec<String>,
    /// The id-token claim holding group or role names: a string, an array of
    /// strings, or an object whose keys are the names (Zitadel's role claim).
    pub groups_claim: String,
}

impl Default for WebuiOidcConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            issuer: None,
            client_id: None,
            client_secret_file: None,
            redirect_url: None,
            scopes: vec![
                "openid".to_owned(),
                "profile".to_owned(),
                "email".to_owned(),
            ],
            allowed_subjects: Vec::new(),
            allowed_groups: Vec::new(),
            groups_claim: "groups".to_owned(),
        }
    }
}

impl WebuiOidcConfig {
    /// Whether a verified identity may sign in: its subject is listed, or one
    /// of its groups is. Nothing listed admits nobody.
    #[must_use]
    pub fn is_admitted(&self, subject: &str, groups: &[String]) -> bool {
        self.allowed_subjects
            .iter()
            .any(|allowed| allowed == subject)
            || groups
                .iter()
                .any(|group| self.allowed_groups.contains(group))
    }

    /// Whether the access lists admit anyone at all.
    #[must_use]
    pub fn is_admitting_anyone(&self) -> bool {
        !self.allowed_subjects.is_empty() || !self.allowed_groups.is_empty()
    }

    /// The table without its access lists, which a reload applies live.
    #[must_use]
    pub fn relying_party(&self) -> Self {
        Self {
            allowed_subjects: Vec::new(),
            allowed_groups: Vec::new(),
            ..self.clone()
        }
    }
}

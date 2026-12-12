use std::fmt;

use serde::{Deserialize, Serialize};

/// Browser RUM for the web UI, off by default and restart-only. A signed-in page receives these values from the meta
/// document; `client_token` is public to every signed-in viewer, so it is a RUM-only token or a relay's placeholder.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebuiRumConfig {
    pub enabled: bool,
    pub organization: String,
    pub client_token: String,
    /// Host with an optional port; empty means the page's own origin.
    pub site: String,
    pub service: String,
    pub env: String,
    pub session_sample_rate: u32,
}

impl Default for WebuiRumConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            organization: String::new(),
            client_token: String::new(),
            site: String::new(),
            service: "flanforge".to_owned(),
            env: "production".to_owned(),
            session_sample_rate: 100,
        }
    }
}

/// The startup line, which never names the token.
impl fmt::Display for WebuiRumConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.enabled {
            return write!(formatter, "rum: off");
        }
        let site = if self.site.is_empty() {
            "self"
        } else {
            &self.site
        };
        write!(
            formatter,
            "rum: on, site {site}, organization {}",
            self.organization
        )
    }
}

impl WebuiRumConfig {
    /// The origin the CSP's `connect-src` must add: none while off, or while the page posts to its own origin.
    #[must_use]
    pub fn connect_origin(&self) -> Option<String> {
        (self.enabled && !self.site.is_empty()).then(|| format!("https://{}", self.site))
    }
}

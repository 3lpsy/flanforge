use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};

use flanforge_identifiers::ProfileName;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::ConfigOwned;

use super::{
    DbConfig, GuestConfig, Profile, RuntimeConfig, TailscaleConfig, WebuiConfig,
    guest::GuestDocument,
};

/// The resolved configuration. `ConfigDocument` below is the schema authority:
/// what is required, defaulted, or denied is declared there, not here.
#[derive(Clone, Debug, Serialize)]
pub struct Config {
    pub telemetry: super::Telemetry,
    pub logging: LoggingConfig,
    pub server: ServerConfig,
    pub db: DbConfig,
    pub webui: WebuiConfig,
    pub oidc: OidcConfig,
    pub forgejo: ForgejoConfig,
    pub runtime: RuntimeConfig,
    pub guest: GuestConfig,
    pub tailscale: TailscaleConfig,
    pub updater: super::UpdaterConfig,
    pub profiles: BTreeMap<ProfileName, Profile>,
    /// What the managed config owns; empty when none is in use. Not a
    /// setting, so the effective view and the override schema leave it out.
    #[serde(skip_serializing)]
    pub config_owned: ConfigOwned,
}

/// The document as written, and the whole schema: which tables are required,
/// which default, and that unknown keys are denied. Loosening anything here
/// loosens it everywhere, with nothing else to catch it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigDocument {
    #[serde(default)]
    telemetry: super::Telemetry,
    #[serde(default)]
    logging: LoggingConfig,
    server: ServerConfig,
    #[serde(default)]
    db: DbConfig,
    #[serde(default)]
    webui: WebuiConfig,
    oidc: OidcConfig,
    forgejo: ForgejoConfig,
    runtime: RuntimeConfig,
    guest: GuestDocument,
    #[serde(default)]
    tailscale: TailscaleConfig,
    #[serde(default)]
    updater: super::UpdaterConfig,
    profiles: BTreeMap<ProfileName, Profile>,
    #[serde(default)]
    config_owned: ConfigOwned,
}

/// Resolves `guest.channel` eagerly against the backend the same document
/// declares, so nothing downstream has to re-derive it or carry an unresolved
/// option. Each field deserializes into its own resolved type, so table order
/// in the file cannot change the outcome.
impl<'de> Deserialize<'de> for Config {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let document = ConfigDocument::deserialize(deserializer)?;
        let guest = document.guest.resolve(&document.runtime.backend);
        Ok(Self {
            telemetry: document.telemetry,
            logging: document.logging,
            server: document.server,
            db: document.db,
            webui: document.webui,
            oidc: document.oidc,
            forgejo: document.forgejo,
            runtime: document.runtime,
            guest,
            tailscale: document.tailscale,
            updater: document.updater,
            profiles: document.profiles,
            config_owned: document.config_owned,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoggingConfig {
    pub format: String,
    pub level: String,
    pub path: Option<PathBuf>,
    /// A database statement at least this slow is warned about; 0 never warns.
    pub slow_query_ms: u64,
    /// An outbound call (Forgejo, OIDC, release, hypervisor, guest) at least this slow is
    /// warned about; 0 never warns.
    pub slow_outbound_ms: u64,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            format: "text".to_owned(),
            level: "info".to_owned(),
            path: None,
            slow_query_ms: 200,
            slow_outbound_ms: 30_000,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    pub allow_privileged_profiles: bool,
    pub allow_nested_virtualization: bool,
    pub listen: SocketAddr,
    pub request_body_limit_bytes: usize,
    pub allocation_wait_seconds: u64,
    pub shutdown_grace_seconds: u64,
    /// A private file holding the bearer token of the provisioning API;
    /// unset, that API is not served.
    pub provisioning_token_file: Option<PathBuf>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            allow_privileged_profiles: false,
            allow_nested_virtualization: false,
            listen: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9_843),
            request_body_limit_bytes: 4_096,
            allocation_wait_seconds: 600,
            shutdown_grace_seconds: 30,
            provisioning_token_file: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OidcConfig {
    pub issuer: Url,
    pub audience: String,
    pub jwks_url: Url,
    #[serde(default = "default_jwks_cache_seconds")]
    pub jwks_cache_seconds: u64,
    #[serde(default = "default_clock_skew_seconds")]
    pub clock_skew_seconds: u64,
}

const fn default_jwks_cache_seconds() -> u64 {
    300
}

const fn default_clock_skew_seconds() -> u64 {
    30
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ForgejoConfig {
    pub api_url: Url,
    pub api_token_file: PathBuf,
    /// A JSON object mapping each served repository to its runner
    /// registration token.
    #[serde(default)]
    pub registration_tokens_file: Option<PathBuf>,
    #[serde(default = "default_http_timeout_seconds")]
    pub http_timeout_seconds: u64,
}

/// File name used when `forgejo.registration_tokens_file` is not set.
const DEFAULT_REGISTRATION_TOKENS_FILE_NAME: &str = "registration-tokens.json";

impl ForgejoConfig {
    /// The registration tokens file to read: the configured path, otherwise
    /// the default name in the directory of `api_token_file`.
    #[must_use]
    pub fn registration_tokens_path(&self) -> PathBuf {
        self.registration_tokens_file.clone().unwrap_or_else(|| {
            self.api_token_file
                .parent()
                .unwrap_or_else(|| Path::new("/"))
                .join(DEFAULT_REGISTRATION_TOKENS_FILE_NAME)
        })
    }
}

const fn default_http_timeout_seconds() -> u64 {
    15
}

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// `[updater]`: where signed releases live and who may ask the daemon to install one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdaterConfig {
    pub enabled: bool,
    /// HTTPS URL with `{version}` and `{artifact}`, such as a Forgejo release download.
    pub release_url_template: String,
    /// The `owner/name` the release statements are signed for.
    pub repository: String,
    /// Replaces the compiled-in release key: Ed25519 SPKI PEM or base64 of 32 bytes.
    pub public_key: Option<String>,
    /// The bearer credential for `/v1/host/updates`; without it only the host CLI may update.
    pub token_file: Option<PathBuf>,
    pub download_timeout_seconds: u64,
}

impl Default for UpdaterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            release_url_template: String::new(),
            repository: String::new(),
            public_key: None,
            token_file: None,
            download_timeout_seconds: 600,
        }
    }
}

impl UpdaterConfig {
    /// The key parse itself happens where the key is used, in `flanforge-update`.
    ///
    /// # Errors
    /// Returns the first unsafe setting by name.
    pub fn ensure_valid(&self) -> Result<(), super::super::ConfigError> {
        use super::super::ConfigError;
        if !self.enabled {
            return Ok(());
        }
        let field = "updater.release_url_template";
        let sample = self
            .release_url_template
            .replace("{version}", "1.0.0")
            .replace("{artifact}", "flanforged");
        let url = url::Url::parse(&sample).map_err(|_| ConfigError::UnsafeValue { field })?;
        if !self.release_url_template.contains("{version}")
            || !self.release_url_template.contains("{artifact}")
            || sample.contains(['{', '}'])
            || self.release_url_template.len() > 1_024
            || url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(ConfigError::UnsafeValue { field });
        }
        let parts: Vec<&str> = self.repository.split('/').collect();
        if parts.len() != 2
            || parts.iter().any(|part| {
                part.is_empty()
                    || !part.as_bytes()[0].is_ascii_alphanumeric()
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
        {
            return Err(ConfigError::UnsafeValue {
                field: "updater.repository",
            });
        }
        if self
            .public_key
            .as_ref()
            .is_some_and(|key| key.len() > 1_024)
        {
            return Err(ConfigError::UnsafeValue {
                field: "updater.public_key",
            });
        }
        if let Some(path) = &self.token_file {
            super::super::validate::ensure_path("updater.token_file", path)?;
        }
        if !(30..=3_600).contains(&self.download_timeout_seconds) {
            return Err(ConfigError::OutOfRange {
                field: "updater.download_timeout_seconds",
            });
        }
        Ok(())
    }
}

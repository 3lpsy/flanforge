use std::{collections::BTreeMap, path::Path};

use flanforge_identifiers::RepositoryName;

use flanforge_auth::read_private_file;

use crate::{ForgejoClient, ForgejoError};

pub(super) const MAX_FILE_BYTES: u64 = 65_536;
pub(super) const MAX_ENTRIES: usize = 256;

/// One runner registration token per served repository, read from the
/// operator's private JSON file. `Debug` prints repository names only.
pub struct RegistrationTokens {
    pub(super) tokens: BTreeMap<RepositoryName, String>,
}

impl std::fmt::Debug for RegistrationTokens {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_set()
            .entries(self.tokens.keys().map(RepositoryName::as_str))
            .finish()
    }
}

impl RegistrationTokens {
    /// Reads and validates the tokens file, warning with the failed check.
    ///
    /// # Errors
    ///
    /// Returns `Credential` for an unsafe, oversized or invalid file.
    pub async fn load(path: &Path) -> Result<Self, ForgejoError> {
        let parsed = match read_private_file(path, MAX_FILE_BYTES).await {
            Ok(raw) => Self::parse(&raw),
            Err(check) => Err(check),
        };
        parsed.map_err(|check| {
            tracing::warn!(
                path = %path.display(),
                check,
                "Forgejo registration tokens file is invalid"
            );
            ForgejoError::Credential
        })
    }

    /// Validates the document; the error names the failed check, never a value.
    pub(crate) fn parse(raw: &[u8]) -> Result<Self, &'static str> {
        let text = std::str::from_utf8(raw).map_err(|_| "utf8")?;
        let value: serde_json::Value = serde_json::from_str(text).map_err(|_| "json")?;
        let object = value.as_object().ok_or("object")?;
        if object.len() > MAX_ENTRIES {
            return Err("entries");
        }
        let mut tokens = BTreeMap::new();
        for (repository, token) in object {
            let repository = RepositoryName::new(repository.as_str()).map_err(|_| "repository")?;
            let token = token
                .as_str()
                .filter(|token| is_registration_token(token))
                .ok_or("token")?;
            tokens.insert(repository, token.to_owned());
        }
        Ok(Self { tokens })
    }

    /// The token for exactly this repository spelling, as authorization matches it.
    pub(crate) fn token(&self, repository: &RepositoryName) -> Option<&str> {
        self.tokens.get(repository).map(String::as_str)
    }

    #[must_use]
    pub fn is_served(&self, repository: &RepositoryName) -> bool {
        self.tokens.contains_key(repository)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }
}

/// Forgejo mints URL-safe base64 today and does not fix the length.
pub(super) fn is_registration_token(value: &str) -> bool {
    (20..=255).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

impl ForgejoClient {
    /// Reads the tokens file afresh, so a rotated token needs no restart.
    pub(crate) async fn registration_tokens(&self) -> Result<RegistrationTokens, ForgejoError> {
        RegistrationTokens::load(&self.config.registration_tokens_path()).await
    }

    /// Whether the tokens file holds a registration token for this repository.
    ///
    /// # Errors
    ///
    /// Returns `Credential` when the tokens file is missing or invalid.
    pub async fn is_repository_served(
        &self,
        repository: &RepositoryName,
    ) -> Result<bool, ForgejoError> {
        Ok(self.registration_tokens().await?.is_served(repository))
    }
}

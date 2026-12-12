use std::{collections::BTreeMap, path::Path};

use flanforge_identifiers::RepositoryName;
use tokio::io::AsyncWriteExt;

use super::tokens::{MAX_ENTRIES, MAX_FILE_BYTES, RegistrationTokens, is_registration_token};
use crate::ForgejoError;

/// Writes of the tokens file run one at a time, so two updates never lose
/// each other's entry.
static WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl RegistrationTokens {
    /// The served repositories, never their tokens.
    #[must_use]
    pub fn repositories(&self) -> Vec<String> {
        self.tokens.keys().map(ToString::to_string).collect()
    }

    /// Reads the tokens file; a missing file is an empty set.
    ///
    /// # Errors
    ///
    /// Returns `Credential` for an unsafe, oversized or invalid file.
    pub async fn load_or_empty(path: &Path) -> Result<Self, ForgejoError> {
        match tokio::fs::symlink_metadata(path).await {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self {
                tokens: BTreeMap::new(),
            }),
            _ => Self::load(path).await,
        }
    }

    /// Sets one repository's token and rewrites the file. True when the
    /// repository was not served before.
    ///
    /// # Errors
    ///
    /// Returns `Credential` for a token outside Forgejo's shape or a file that
    /// cannot be read or written safely.
    pub async fn store(
        path: &Path,
        repository: &RepositoryName,
        token: &str,
    ) -> Result<bool, ForgejoError> {
        if !is_registration_token(token) {
            return Err(ForgejoError::Credential);
        }
        let _write = WRITES.lock().await;
        let mut current = Self::load_or_empty(path).await?;
        let is_new = current
            .tokens
            .insert(repository.clone(), token.to_owned())
            .is_none();
        if current.tokens.len() > MAX_ENTRIES {
            return Err(ForgejoError::Credential);
        }
        current.save(path).await?;
        Ok(is_new)
    }

    /// Drops one repository's token and rewrites the file. False when the
    /// repository was not served.
    ///
    /// # Errors
    ///
    /// Returns `Credential` for a file that cannot be read or written safely.
    pub async fn forget(path: &Path, repository: &RepositoryName) -> Result<bool, ForgejoError> {
        let _write = WRITES.lock().await;
        let mut current = Self::load_or_empty(path).await?;
        if current.tokens.remove(repository).is_none() {
            return Ok(false);
        }
        current.save(path).await?;
        Ok(true)
    }

    /// Publishes the whole file at 0600 by rename, so a reader sees the old
    /// set or the new one, never a torn file.
    async fn save(&self, path: &Path) -> Result<(), ForgejoError> {
        let document: BTreeMap<&str, &str> = self
            .tokens
            .iter()
            .map(|(repository, token)| (repository.as_str(), token.as_str()))
            .collect();
        let bytes = serde_json::to_vec_pretty(&document).map_err(|_| ForgejoError::Credential)?;
        // A file the reader would refuse must never be written.
        if u64::try_from(bytes.len()).map_or(true, |length| length > MAX_FILE_BYTES) {
            return Err(ForgejoError::Credential);
        }
        write_private_atomically(path, &bytes).await.map_err(|error| {
            tracing::warn!(path = %path.display(), %error, "cannot write the registration tokens file");
            ForgejoError::Credential
        })
    }
}

async fn write_private_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("the tokens file has no directory"))?;
    let temporary = parent.join(format!(".registration-tokens-{}.tmp", uuid::Uuid::new_v4()));
    let mut options = tokio::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    options.mode(0o600);
    let result = async {
        let mut file = options.open(&temporary).await?;
        file.write_all(bytes).await?;
        file.sync_all().await?;
        tokio::fs::rename(&temporary, path).await
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&temporary).await;
    }
    result
}

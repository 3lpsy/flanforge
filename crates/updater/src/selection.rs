use std::time::{Duration, Instant};

use flanforge_config_model::UpdaterConfig;
use flanforge_update::{Version, artifact_url, checksum_from_file, verify_artifact};

use super::{UpdateError, error::conflict, fetch::Fetcher};

/// How long a check's selection stays installable.
pub(crate) const SELECTION_TTL: Duration = Duration::from_mins(10);

/// One release a check verified for this host.
#[derive(Clone, Debug)]
pub(crate) struct Checked {
    pub(crate) version: String,
    pub(crate) release_id: String,
    pub(crate) at: Instant,
}

impl Checked {
    pub(crate) fn is_fresh(&self) -> bool {
        self.at.elapsed() <= SELECTION_TTL
    }
}

/// Whether `requested` needs an install: the running version needs none, and an older one
/// only when the caller asked for a downgrade.
pub(crate) fn is_install_needed(
    current: &str,
    requested: &str,
    allow_downgrade: bool,
) -> Result<bool, UpdateError> {
    let requested = Version::parse(requested)?;
    let current = Version::parse(current)
        .map_err(|_| conflict("the running daemon has no release version"))?;
    if requested == current {
        return Ok(false);
    }
    if requested < current && !allow_downgrade {
        return Err(conflict(
            "the requested version is older than the running one; ask for a downgrade explicitly",
        ));
    }
    Ok(true)
}

/// The SHA-256 the release signs for `asset`. Its `.sha256` file names the digest and its
/// `.sig` must sign the statement for exactly that digest, so both have to agree.
pub(crate) async fn signed_digest(
    fetcher: &Fetcher,
    config: &UpdaterConfig,
    key: &str,
    asset: &str,
    version: &str,
) -> Result<String, UpdateError> {
    let template = &config.release_url_template;
    let checksum = fetcher
        .bytes(
            &artifact_url(template, version, &format!("{asset}.sha256"))?,
            4_096,
        )
        .await?;
    let signature = fetcher
        .bytes(
            &artifact_url(template, version, &format!("{asset}.sig"))?,
            64,
        )
        .await?;
    let checksum = std::str::from_utf8(&checksum)
        .map_err(|_| UpdateError::Upstream("the release checksum file is not text".into()))?;
    let digest = checksum_from_file(checksum, asset)?;
    verify_artifact(key, &config.repository, asset, version, &digest, &signature)?;
    Ok(digest)
}

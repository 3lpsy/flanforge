use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const FILE: &str = "server-update.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Downloading,
    Preparing,
    Replaced,
    Complete,
    Failed,
}

impl Phase {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Downloading => "downloading",
            Self::Preparing => "preparing",
            Self::Replaced => "replaced",
            Self::Complete => "complete",
            Self::Failed => "failed",
        }
    }

    /// From an accepted download until the restarted daemon settles the journal.
    #[must_use]
    pub fn is_in_progress(self) -> bool {
        matches!(self, Self::Downloading | Self::Preparing | Self::Replaced)
    }
}

/// The last install, kept in the state directory so it survives the restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub version: String,
    pub phase: Phase,
    pub message: String,
    #[serde(default)]
    pub staged: Option<PathBuf>,
}

impl Journal {
    /// # Errors
    ///
    /// Returns an error for an unreadable or malformed journal; absence is `None`.
    pub fn read(state_dir: &Path) -> std::io::Result<Option<Self>> {
        let path = state_dir.join(FILE);
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if !metadata.is_file() || metadata.len() > 64 * 1024 {
            return Err(std::io::Error::other(
                "the update journal is not a small regular file",
            ));
        }
        serde_json::from_slice(&std::fs::read(&path)?)
            .map(Some)
            .map_err(std::io::Error::other)
    }

    /// Writes beside the journal and renames, so a crash leaves the old or the new record.
    ///
    /// # Errors
    ///
    /// Returns an error when the state directory cannot be written.
    pub fn save(&self, state_dir: &Path) -> std::io::Result<()> {
        use std::io::Write;
        let mut file = tempfile::Builder::new()
            .prefix(".server-update-")
            .tempfile_in(state_dir)?;
        file.write_all(&serde_json::to_vec(self).map_err(std::io::Error::other)?)?;
        file.as_file().sync_all()?;
        file.persist(state_dir.join(FILE))
            .map_err(|error| error.error)?;
        std::fs::File::open(state_dir)?.sync_all()
    }

    pub(crate) fn record(
        state_dir: &Path,
        version: &str,
        phase: Phase,
        message: &str,
        staged: Option<PathBuf>,
    ) {
        let journal = Self {
            version: version.to_owned(),
            phase,
            message: message.to_owned(),
            staged,
        };
        if let Err(error) = journal.save(state_dir) {
            tracing::warn!(%error, phase = phase.as_str(), "cannot record the update journal");
        }
    }
}

/// Run once at startup: a replaced binary that now runs completes the install; any other
/// unfinished install failed, and its staged file is removed.
pub fn reconcile_at_start(state_dir: &Path, running: &str) -> Option<Journal> {
    let mut journal = match Journal::read(state_dir) {
        Ok(Some(journal)) => journal,
        Ok(None) => return None,
        Err(error) => {
            tracing::warn!(%error, "cannot read the update journal");
            return None;
        }
    };
    if !journal.phase.is_in_progress() {
        return Some(journal);
    }
    if let Some(staged) = journal.staged.take() {
        remove_staged(&staged);
    }
    (journal.phase, journal.message) = match journal.phase {
        Phase::Replaced if journal.version == running => {
            (Phase::Complete, "Running the installed release".to_owned())
        }
        Phase::Replaced => (
            Phase::Failed,
            format!("The daemon restarted on {running}, not {}", journal.version),
        ),
        _ => (
            Phase::Failed,
            "The daemon stopped before the update restarted it".to_owned(),
        ),
    };
    tracing::info!(version = %journal.version, phase = journal.phase.as_str(), "update journal settled");
    if let Err(error) = journal.save(state_dir) {
        tracing::warn!(%error, "cannot record the update journal");
    }
    Some(journal)
}

// Only a staged name this updater makes, never the installed binary or its previous copy.
fn remove_staged(path: &Path) {
    let is_staged = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(crate::target::STAGE_PREFIX));
    if is_staged
        && std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
        && let Err(error) = std::fs::remove_file(path)
    {
        tracing::warn!(%error, path = %path.display(), "cannot remove a staged update");
    }
}

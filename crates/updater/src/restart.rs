use std::{os::unix::process::CommandExt, path::PathBuf};

use super::{
    UpdateError,
    journal::{Journal, Phase},
    target::Target,
    trial::{Trial, arguments},
};

/// A verified binary staged beside the installed one, waiting for the daemon to drain.
#[derive(Debug)]
pub struct PendingInstall {
    pub(crate) staged: tempfile::TempPath,
    pub(crate) target: Target,
    pub(crate) version: String,
    pub(crate) state_dir: PathBuf,
}

impl PendingInstall {
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }

    /// Called after the daemon stopped and released its state lock: swaps the binary with one
    /// rename and execs it with the same arguments. It returns only on failure, after putting
    /// the previous binary back, so the supervisor restarts the release that was running.
    #[must_use]
    pub fn execute(self) -> UpdateError {
        let previous = match self.swap() {
            Ok(previous) => previous,
            Err(error) => return self.fail(&error),
        };
        Journal::record(
            &self.state_dir,
            &self.version,
            Phase::Replaced,
            "Verified binary installed; restarting",
            None,
        );
        tracing::info!(version = %self.version, "restarting into the installed release");
        let error = std::process::Command::new(&self.target.path)
            .args(std::env::args_os().skip(1))
            .exec();
        let restored = std::fs::rename(&previous, &self.target.path)
            .and_then(|()| std::fs::File::open(self.target.directory())?.sync_all());
        let message = match restored {
            Ok(()) => format!("Restart failed; the previous binary is back: {error}"),
            Err(restore) => format!(
                "Restart failed and the previous binary could not be put back ({restore}): {error}"
            ),
        };
        Journal::record(
            &self.state_dir,
            &self.version,
            Phase::Failed,
            &message,
            None,
        );
        UpdateError::Internal(message)
    }

    fn swap(&self) -> Result<PathBuf, UpdateError> {
        self.target.ensure_current()?;
        // Before the rename: a release that never reaches its listener is rolled back.
        Trial {
            version: self.version.clone(),
            state_dir: self.state_dir.clone(),
            arguments: arguments(),
            starts: 0,
        }
        .save(self.target.directory())?;
        let previous = self.target.keep_previous()?;
        std::fs::rename(&self.staged, &self.target.path)?;
        self.target.sync_directory()?;
        Ok(previous)
    }

    fn fail(self, error: &UpdateError) -> UpdateError {
        let message = format!("The binary was not replaced: {error}");
        Journal::record(
            &self.state_dir,
            &self.version,
            Phase::Failed,
            &message,
            None,
        );
        UpdateError::Internal(message)
    }
}

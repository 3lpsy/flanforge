use std::{
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{
    UpdateError,
    journal::{Journal, Phase},
    target::PREVIOUS,
};

const FILE: &str = ".flanforged-trial";

/// Starts a new binary gets to reach its listener before the previous one is put back.
pub(crate) const MAX_STARTS: u32 = 3;

/// Written beside a just-installed binary before the exec and removed once it serves. It needs
/// no configuration to find, so a binary that cannot even load its config still counts a start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Trial {
    pub(crate) version: String,
    pub(crate) state_dir: PathBuf,
    /// The daemon's arguments, so an operator's CLI call of the new binary counts no start.
    pub(crate) arguments: Vec<String>,
    pub(crate) starts: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Run,
    RollBack(Trial),
}

pub(crate) fn arguments() -> Vec<String> {
    std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

impl Trial {
    pub(crate) fn save(&self, directory: &Path) -> std::io::Result<()> {
        use std::io::Write;
        let mut file = tempfile::Builder::new()
            .prefix(".flanforged-trial-")
            .tempfile_in(directory)?;
        file.write_all(&serde_json::to_vec(self).map_err(std::io::Error::other)?)?;
        file.as_file().sync_all()?;
        file.persist(directory.join(FILE))
            .map_err(|error| error.error)?;
        std::fs::File::open(directory)?.sync_all()
    }

    fn read(directory: &Path) -> std::io::Result<Option<Self>> {
        let path = directory.join(FILE);
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && metadata.len() <= 64 * 1024 => {}
            Ok(_) => {
                return Err(std::io::Error::other(
                    "the update trial is not a small file",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
        serde_json::from_slice(&std::fs::read(&path)?)
            .map(Some)
            .map_err(std::io::Error::other)
    }
}

fn remove(directory: &Path) {
    match std::fs::remove_file(directory.join(FILE)) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "cannot remove the update trial"),
    }
}

/// Counts one start of `running` from `directory`. A marker for another version is stale and
/// dropped; after `MAX_STARTS` counted starts the next one rolls back.
pub(crate) fn next_step(directory: &Path, running: &str, arguments: &[String]) -> Step {
    let mut trial = match Trial::read(directory) {
        Ok(Some(trial)) => trial,
        Ok(None) => return Step::Run,
        Err(error) => {
            tracing::warn!(%error, "dropping an unreadable update trial");
            remove(directory);
            return Step::Run;
        }
    };
    if trial.version != running {
        remove(directory);
        return Step::Run;
    }
    if trial.arguments != arguments {
        return Step::Run;
    }
    if trial.starts >= MAX_STARTS {
        return Step::RollBack(trial);
    }
    trial.starts += 1;
    if let Err(error) = trial.save(directory) {
        tracing::warn!(%error, "cannot count a start of the installed release");
    }
    Step::Run
}

/// Puts the kept previous binary back over `executable` and journals the failed install.
pub(crate) fn roll_back(executable: &Path, trial: &Trial) -> Result<(), UpdateError> {
    let directory = executable
        .parent()
        .ok_or_else(|| UpdateError::Internal("the executable has no directory".into()))?;
    std::fs::rename(directory.join(PREVIOUS), executable)?;
    std::fs::File::open(directory)?.sync_all()?;
    remove(directory);
    Journal::record(
        &trial.state_dir,
        &trial.version,
        Phase::Failed,
        &format!(
            "{} did not start in {MAX_STARTS} attempts; the previous binary is back",
            trial.version
        ),
        None,
    );
    Ok(())
}

/// Run first in `daemon run`, before the configuration loads: counts a start of a just-installed
/// release, and once it has failed too often puts the previous binary back and execs it.
///
/// # Errors
///
/// Returns an error only when the rollback or its exec fails.
pub fn ensure_trial_start(running: &str) -> Result<(), UpdateError> {
    let Ok(executable) = std::env::current_exe().and_then(std::fs::canonicalize) else {
        return Ok(());
    };
    let Some(directory) = executable.parent() else {
        return Ok(());
    };
    let Step::RollBack(trial) = next_step(directory, running, &arguments()) else {
        return Ok(());
    };
    tracing::error!(version = %trial.version, starts = trial.starts, "the installed release never started; restoring the previous binary");
    roll_back(&executable, &trial)?;
    let error = std::process::Command::new(&executable)
        .args(std::env::args_os().skip(1))
        .exec();
    Err(UpdateError::Internal(format!(
        "the previous binary is back but could not be started: {error}"
    )))
}

/// Called once the daemon listens: the installed release started, so its trial ends.
pub fn confirm_trial(running: &str) {
    let Ok(executable) = std::env::current_exe().and_then(std::fs::canonicalize) else {
        return;
    };
    if let Some(directory) = executable.parent()
        && Trial::read(directory)
            .is_ok_and(|trial| trial.is_some_and(|trial| trial.version == running))
    {
        remove(directory);
    }
}

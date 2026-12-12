use std::{
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

use super::{UpdateError, error::conflict};

/// Staged downloads beside the binary start with this, so cleanup can tell them apart.
pub(crate) const STAGE_PREFIX: &str = ".flanforged-update-";
pub(crate) const PREVIOUS: &str = ".flanforged-previous";

/// The installed executable, checked replaceable by this process: it owns the file and its
/// directory, nobody else can write either, and a rename in that directory swaps it.
#[derive(Debug)]
pub(crate) struct Target {
    pub(crate) path: PathBuf,
    identity: (u64, u64),
    pub(crate) mode: u32,
}

impl Target {
    /// # Errors
    ///
    /// Returns a conflict naming why this install cannot replace itself.
    pub(crate) fn current() -> Result<Self, UpdateError> {
        let path = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .map_err(|_| conflict("the daemon cannot locate its own executable"))?;
        let target = Self::at(&path)?;
        // Linux can prove the file on disk is the one running; macOS has no /proc.
        #[cfg(target_os = "linux")]
        {
            let running = std::fs::metadata("/proc/self/exe")?;
            if (running.dev(), running.ino()) != target.identity {
                return Err(conflict(
                    "the installed executable changed since the daemon started",
                ));
            }
        }
        Ok(target)
    }

    pub(crate) fn at(path: &Path) -> Result<Self, UpdateError> {
        let refuse = || {
            conflict(
                "the daemon does not own its executable and directory; its image or package manager updates it",
            )
        };
        let directory = path.parent().ok_or_else(refuse)?;
        let file = std::fs::symlink_metadata(path)?;
        let folder = std::fs::symlink_metadata(directory)?;
        // A file this process creates carries its effective uid, with no unsafe call to ask.
        let probe = tempfile::Builder::new()
            .prefix(STAGE_PREFIX)
            .tempfile_in(directory)
            .map_err(|_| refuse())?;
        let uid = probe.as_file().metadata()?.uid();
        drop(probe);
        if !file.is_file()
            || file.uid() != uid
            || file.mode() & 0o6022 != 0
            || file.mode() & 0o111 == 0
            || !folder.is_dir()
            || folder.mode() & 0o022 != 0
            || (folder.uid() != uid && folder.uid() != 0)
        {
            return Err(refuse());
        }
        Ok(Self {
            path: path.to_path_buf(),
            identity: (file.dev(), file.ino()),
            mode: file.mode() & 0o777,
        })
    }

    pub(crate) fn directory(&self) -> &Path {
        self.path.parent().unwrap_or_else(|| Path::new("/"))
    }

    pub(crate) fn stage(&self) -> Result<tempfile::NamedTempFile, UpdateError> {
        Ok(tempfile::Builder::new()
            .prefix(STAGE_PREFIX)
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempfile_in(self.directory())?)
    }

    pub(crate) fn ensure_current(&self) -> Result<(), UpdateError> {
        let metadata = std::fs::symlink_metadata(&self.path)?;
        if (metadata.dev(), metadata.ino()) == self.identity {
            Ok(())
        } else {
            Err(conflict(
                "the installed executable changed during the update",
            ))
        }
    }

    /// Keeps a hard link to the running binary, so a failed exec can put it back.
    pub(crate) fn keep_previous(&self) -> Result<PathBuf, UpdateError> {
        let previous = self.directory().join(PREVIOUS);
        match std::fs::remove_file(&previous) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        std::fs::hard_link(&self.path, &previous)?;
        Ok(previous)
    }

    pub(crate) fn sync_directory(&self) -> Result<(), UpdateError> {
        std::fs::File::open(self.directory())?.sync_all()?;
        Ok(())
    }
}

use std::path::Path;

use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use super::ManagedConfigError;

/// The same bound as the live file, across every fragment together.
const MAX_MANAGED_BYTES: u64 = 1_048_576;
const MAX_MANAGED_FILES: usize = 64;

/// A regular file, or a directory's `*.toml` entries in name order. Hidden
/// entries are skipped: Kubernetes keeps its `..data` generations there.
pub(super) async fn read_files(path: &Path) -> Result<Vec<(String, String)>, ManagedConfigError> {
    let root = tokio::fs::canonicalize(path)
        .await
        .map_err(|error| read_error(path, &error))?;
    let metadata = tokio::fs::metadata(&root)
        .await
        .map_err(|error| read_error(path, &error))?;
    let mut budget = MAX_MANAGED_BYTES;
    if metadata.is_file() {
        let name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        return Ok(vec![(name, read_bounded(&root, None, &mut budget).await?)]);
    }
    if !metadata.is_dir() {
        return Err(ManagedConfigError::NotRegular {
            path: path.to_owned(),
        });
    }
    let mut names = Vec::new();
    let mut entries = tokio::fs::read_dir(&root)
        .await
        .map_err(|error| read_error(path, &error))?;
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|error| read_error(path, &error))?
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.')
            && Path::new(&name)
                .extension()
                .is_some_and(|extension| extension == "toml")
        {
            names.push(name);
        }
    }
    names.sort();
    if names.len() > MAX_MANAGED_FILES {
        return Err(ManagedConfigError::TooManyFiles);
    }
    let mut files = Vec::with_capacity(names.len());
    for name in names {
        let text = read_bounded(&root.join(&name), Some(&root), &mut budget).await?;
        files.push((name, text));
    }
    Ok(files)
}

/// Follows symlinks, as `ConfigMap` mounts need, but only to a regular file
/// that stays inside the directory and that only its owner may write.
async fn read_bounded(
    path: &Path,
    root: Option<&Path>,
    budget: &mut u64,
) -> Result<String, ManagedConfigError> {
    let resolved = tokio::fs::canonicalize(path).await.map_err(|error| {
        // A directory entry gone since the listing is a ConfigMap swap in progress.
        if root.is_some() && error.kind() == std::io::ErrorKind::NotFound {
            ManagedConfigError::Changing
        } else {
            read_error(path, &error)
        }
    })?;
    if root.is_some_and(|root| !resolved.starts_with(root)) {
        return Err(ManagedConfigError::Outside {
            path: path.to_owned(),
        });
    }
    let mut options = tokio::fs::OpenOptions::new();
    options.read(true);
    // A FIFO must fail the regular-file check below, not block the open.
    #[cfg(unix)]
    options.custom_flags(libc::O_NONBLOCK);
    let file = options
        .open(&resolved)
        .await
        .map_err(|error| read_error(path, &error))?;
    let metadata = file
        .metadata()
        .await
        .map_err(|error| read_error(path, &error))?;
    if !metadata.is_file() {
        return Err(ManagedConfigError::NotRegular {
            path: path.to_owned(),
        });
    }
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o022 != 0 {
        return Err(ManagedConfigError::Writable {
            path: path.to_owned(),
        });
    }
    let mut bytes = Vec::new();
    file.take(*budget + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|error| read_error(path, &error))?;
    let length = bytes.len() as u64;
    if length > *budget {
        return Err(ManagedConfigError::TooLarge);
    }
    *budget -= length;
    String::from_utf8(bytes).map_err(|_| ManagedConfigError::Read {
        path: path.to_owned(),
        reason: "not UTF-8".to_owned(),
    })
}

fn read_error(path: &Path, error: &std::io::Error) -> ManagedConfigError {
    ManagedConfigError::Read {
        path: path.to_owned(),
        reason: error.to_string(),
    }
}

pub(super) fn digest(files: &[(String, String)]) -> String {
    let mut hasher = Sha256::new();
    for (name, text) in files {
        hasher.update((name.len() as u64).to_be_bytes());
        hasher.update(name.as_bytes());
        hasher.update((text.len() as u64).to_be_bytes());
        hasher.update(text.as_bytes());
    }
    hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut output, byte| {
            use std::fmt::Write;
            let _ = write!(output, "{byte:02x}");
            output
        })
}

use std::path::Path;
use tokio::io::AsyncReadExt;

/// Reads a bounded credential from a private regular file.
///
/// # Errors
///
/// Returns the failed check without exposing the path or credential.
pub async fn read_private_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, &'static str> {
    let mut options = tokio::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    #[cfg(not(unix))]
    if tokio::fs::symlink_metadata(path)
        .await
        .map_err(|_| "unreadable")?
        .is_symlink()
    {
        return Err("regular_file");
    }
    let file = options.open(path).await.map_err(|_| "unreadable")?;
    let metadata = file.metadata().await.map_err(|_| "unreadable")?;
    if !metadata.is_file() {
        return Err("regular_file");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("permissions");
        }
    }
    if metadata.len() > max_bytes {
        return Err("size");
    }
    let mut raw = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut raw)
        .await
        .map_err(|_| "unreadable")?;
    if u64::try_from(raw.len()).map_or(true, |length| length > max_bytes) {
        return Err("size");
    }
    Ok(raw)
}

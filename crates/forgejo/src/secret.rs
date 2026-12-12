use std::path::Path;

use flanforge_auth::read_private_file;

use super::ForgejoError;

/// Reads a short credential from a private regular file.
///
/// # Errors
///
/// Returns an error for insecure permissions, invalid bytes, or I/O failure.
pub async fn read_secret_file(path: &Path) -> Result<String, ForgejoError> {
    let raw = read_private_file(path, 1_024)
        .await
        .map_err(|_| ForgejoError::Credential)?;
    let value = std::str::from_utf8(&raw)
        .map_err(|_| ForgejoError::Credential)?
        .trim_end();
    if !(20..=512).contains(&value.len())
        || value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || !byte.is_ascii_graphic())
    {
        return Err(ForgejoError::Credential);
    }
    Ok(value.to_owned())
}

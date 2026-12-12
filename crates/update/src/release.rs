use sha2::{Digest, Sha256};
use url::Url;

use super::{ReleaseError, ensure_release_version};

/// Far above a daemon's size; bounds a download whose length nothing signs.
pub const ARTIFACT_MAX_BYTES: u64 = 512 * 1024 * 1024;

/// The release asset this build replaces itself with, by the names `.forgejo/ci.toml` publishes.
pub const HOST_ASSET: Option<&str> = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("flanforged-linux-x86_64")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("flanforged-darwin-arm64")
} else {
    None
};

/// # Errors
///
/// Returns `Invalid` unless the value is 64 lowercase hex digits.
pub fn ensure_digest(value: &str) -> Result<(), ReleaseError> {
    if value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(())
    } else {
        Err(ReleaseError::Invalid("invalid SHA-256 digest"))
    }
}

#[must_use]
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Reads the digest from a `sha256sum` line that names exactly this asset.
///
/// # Errors
///
/// Returns `Rejected` for any other content.
pub fn checksum_from_file(text: &str, asset: &str) -> Result<String, ReleaseError> {
    let rejected = ReleaseError::Rejected("release checksum file is malformed");
    let line = text.strip_suffix('\n').unwrap_or(text);
    let (sum, name) = line.split_at_checked(64).ok_or(rejected.clone())?;
    let name = name
        .strip_prefix(" *")
        .or_else(|| name.strip_prefix("  "))
        .or_else(|| name.strip_prefix(' '))
        .ok_or(rejected.clone())?;
    if name != asset || ensure_digest(sum).is_err() {
        return Err(rejected);
    }
    Ok(sum.to_owned())
}

/// # Errors
///
/// Returns `Invalid` unless the value is `owner/name` from the statement's character set.
pub fn ensure_repository(value: &str) -> Result<(), ReleaseError> {
    let parts: Vec<&str> = value.split('/').collect();
    if value.len() <= 200
        && parts.len() == 2
        && parts.iter().all(|part| {
            !part.is_empty()
                && *part != "."
                && *part != ".."
                && part.as_bytes()[0].is_ascii_alphanumeric()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
    {
        Ok(())
    } else {
        Err(ReleaseError::Invalid(
            "release repository must be owner/name",
        ))
    }
}

/// # Errors
///
/// Returns `Invalid` unless the URL is HTTPS with a host, no credentials and no fragment.
pub fn ensure_https(value: &str) -> Result<Url, ReleaseError> {
    let invalid = ReleaseError::Invalid("release URLs need HTTPS without credentials or fragments");
    if value.len() > 4_096 {
        return Err(invalid);
    }
    let url = Url::parse(value).map_err(|_| invalid.clone())?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid);
    }
    Ok(url)
}

/// Fills `{version}` and `{artifact}` in the configured template.
///
/// # Errors
///
/// Returns `Invalid` for a bad version, an unknown placeholder, or a URL that is not plain HTTPS.
pub fn artifact_url(template: &str, version: &str, artifact: &str) -> Result<Url, ReleaseError> {
    ensure_release_version(version)?;
    if !template.contains("{version}") || !template.contains("{artifact}") {
        return Err(ReleaseError::Invalid(
            "the release URL template needs {version} and {artifact}",
        ));
    }
    let value = template
        .replace("{version}", version)
        .replace("{artifact}", artifact);
    if value.contains(['{', '}']) {
        return Err(ReleaseError::Invalid(
            "the release URL template has an unknown placeholder",
        ));
    }
    ensure_https(&value)
}

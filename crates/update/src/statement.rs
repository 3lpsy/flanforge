use super::{ReleaseError, ensure_digest, ensure_release_version, ensure_repository, public_key};

/// forge-ci's label for a detached artifact signature; the statement follows a NUL.
pub const ARTIFACT_LABEL: &str = "forge-ci-artifact-v1";

/// The exact bytes forge-ci's release job signs for one released file.
///
/// # Errors
///
/// Returns `Invalid` for a field outside the statement's closed character set.
pub fn statement(
    repository: &str,
    name: &str,
    version: &str,
    sha256: &str,
) -> Result<Vec<u8>, ReleaseError> {
    ensure_repository(repository)?;
    ensure_release_version(version)?;
    ensure_digest(sha256)?;
    if name.is_empty()
        || name.len() > 200
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(ReleaseError::Invalid("invalid release artifact name"));
    }
    Ok(format!(
        "{ARTIFACT_LABEL}\0{{\"repository\":\"{repository}\",\"kind\":\"file\",\"name\":\"{name}\",\"version\":\"{version}\",\"sha256\":\"{sha256}\"}}"
    )
    .into_bytes())
}

/// Verifies a file's detached signature against the pinned key. Only after this
/// passes is `sha256` a trusted claim about the release.
///
/// # Errors
///
/// Returns `Invalid` for bad inputs or key, `Rejected` for a signature that does not verify.
pub fn verify_artifact(
    key: &str,
    repository: &str,
    name: &str,
    version: &str,
    sha256: &str,
    signature: &[u8],
) -> Result<(), ReleaseError> {
    let message = statement(repository, name, version, sha256)?;
    if signature.len() != 64 {
        return Err(ReleaseError::Rejected("release signature is not 64 bytes"));
    }
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public_key(key)?)
        .verify(&message, signature)
        .map_err(|_| ReleaseError::Rejected("release signature does not verify"))
}

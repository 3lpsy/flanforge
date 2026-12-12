use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

use super::ReleaseError;

/// The release signing trust root; a host's `updater.public_key` may replace it.
pub const DEFAULT_PUBLIC_KEY: &str = include_str!("../release-public-key.pem");

// The DER prefix of an Ed25519 SubjectPublicKeyInfo; the 32 key bytes follow it.
const ED25519_SPKI: &[u8] = &[
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// Parses an Ed25519 public key from `SubjectPublicKeyInfo` PEM or base64 of its 32 bytes.
///
/// # Errors
///
/// Returns `Invalid` for anything else.
pub fn public_key(value: &str) -> Result<[u8; 32], ReleaseError> {
    let value = value.trim();
    if value.is_empty() || value.len() > 1_024 {
        return Err(ReleaseError::Invalid(
            "release public key is empty or too long",
        ));
    }
    let bytes = if let Some(pem) = value.strip_prefix("-----BEGIN PUBLIC KEY-----") {
        let body = pem
            .trim()
            .strip_suffix("-----END PUBLIC KEY-----")
            .ok_or(ReleaseError::Invalid("release public key PEM is malformed"))?;
        let body: String = body.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        let der = STANDARD
            .decode(body)
            .map_err(|_| ReleaseError::Invalid("release public key PEM is not base64"))?;
        if der.len() != 44 || !der.starts_with(ED25519_SPKI) {
            return Err(ReleaseError::Invalid(
                "release public key PEM must hold an Ed25519 key",
            ));
        }
        der[12..].to_vec()
    } else {
        STANDARD
            .decode(value)
            .map_err(|_| ReleaseError::Invalid("release public key is not base64"))?
    };
    bytes
        .try_into()
        .map_err(|_| ReleaseError::Invalid("release public key must hold 32 bytes"))
}

/// `SHA256:<base64>` of the raw key, for logs and status.
///
/// # Errors
///
/// Returns `Invalid` when the key does not parse.
pub fn fingerprint(key: &str) -> Result<String, ReleaseError> {
    Ok(format!(
        "SHA256:{}",
        STANDARD.encode(Sha256::digest(public_key(key)?))
    ))
}

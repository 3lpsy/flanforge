use std::sync::OnceLock;

use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng},
};
use thiserror::Error;
use tokio::sync::Semaphore;

// Argon2id holds 19 MiB for tens of milliseconds per call. Two at a time keeps a
// login flood off the async workers and bounds the memory it can take.
static HASHING: Semaphore = Semaphore::const_new(2);

#[derive(Debug, Error)]
pub enum CredentialError {
    #[error("password hashing failed")]
    Hash,
}

/// Hashes a password into an argon2id PHC string with a fresh salt.
///
/// # Errors
///
/// Returns an error when hashing itself fails; never for a weak password —
/// policy belongs to the caller.
pub fn hash_password(password: &str) -> Result<String, CredentialError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| CredentialError::Hash)
}

/// Verifies a password against a stored PHC string. A malformed stored hash
/// reads as a mismatch, never a match.
#[must_use]
pub fn verify_password(password: &str, phc: &str) -> bool {
    PasswordHash::new(phc).is_ok_and(|parsed| {
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
}

/// Verifies against the stored hash when one exists, and against a cached
/// dummy hash otherwise, so probing a username costs the same as a wrong
/// password and the result for a missing credential is always false.
#[must_use]
pub fn verify_password_or_dummy(password: &str, phc: Option<&str>) -> bool {
    static DUMMY: OnceLock<String> = OnceLock::new();
    if let Some(phc) = phc {
        return verify_password(password, phc);
    }
    let dummy =
        DUMMY.get_or_init(|| hash_password("flanforge-timing-equalizer").unwrap_or_default());
    let _ = verify_password(password, dummy);
    false
}

/// `verify_password_or_dummy` on the blocking pool, at most two at a time. The
/// permit travels with the work, so an abandoned request still holds its slot.
pub async fn verify_password_or_dummy_bounded(password: String, phc: Option<String>) -> bool {
    let Ok(permit) = HASHING.acquire().await else {
        return false;
    };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        verify_password_or_dummy(&password, phc.as_deref())
    })
    .await
    .unwrap_or(false)
}

/// `hash_password` on the blocking pool, under the same bound.
///
/// # Errors
///
/// Returns an error when hashing fails or its task cannot run.
pub async fn hash_password_bounded(password: String) -> Result<String, CredentialError> {
    let permit = HASHING.acquire().await.map_err(|_| CredentialError::Hash)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        hash_password(&password)
    })
    .await
    .map_err(|_| CredentialError::Hash)?
}

//! Signed release checks shared by the daemon's updater and its CLI.

mod error;
mod key;
mod release;
mod statement;
mod version;

pub use error::ReleaseError;
pub use key::{DEFAULT_PUBLIC_KEY, fingerprint, public_key};
pub use release::{
    ARTIFACT_MAX_BYTES, HOST_ASSET, artifact_url, checksum_from_file, digest, ensure_digest,
    ensure_https, ensure_repository,
};
pub use statement::{ARTIFACT_LABEL, statement, verify_artifact};
pub use version::{Version, ensure_release_version};

#[cfg(test)]
mod tests;

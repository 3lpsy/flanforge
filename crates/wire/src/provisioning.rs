//! The provisioning API's bodies: what a declarative client sends and reads
//! back. Secrets travel inbound only; no view carries one.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use validator::{Validate, ValidationError};

use crate::webui::{validate_changes, validate_password, validate_profile_object};

/// The running daemon, for a version floor and for drift reads.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DaemonView {
    pub version: String,
    /// `tart` or `libvirt`.
    pub backend: String,
}

/// Configuration keys to set, from the web UI's allowlist; `null` clears one.
/// The daemon applies them against its current version.
#[derive(Clone, Debug, Deserialize, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct SettingsUpdate {
    #[validate(custom(function = "validate_changes"))]
    pub changes: BTreeMap<String, serde_json::Value>,
}

/// A whole profile table; it replaces any profile of the same name.
#[derive(Clone, Debug, Deserialize, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct ProfilePut {
    #[validate(custom(function = "validate_profile_object"))]
    pub profile: serde_json::Value,
}

/// One profile as the daemon resolves it: every field, defaults filled, so
/// two reads of the same table compare equal.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProfileView {
    pub name: String,
    pub profile: serde_json::Value,
    /// Owned by the managed config, so the API refuses to change it.
    pub managed: bool,
}

/// A password account's password; the account is created when missing.
#[derive(Clone, Deserialize, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct AccountPut {
    #[validate(custom(function = "validate_password"))]
    pub password: String,
}

/// One repository's runner registration token.
#[derive(Clone, Deserialize, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct RegistrationTokenPut {
    #[validate(custom(function = "validate_registration_token"))]
    pub token: String,
}

impl std::fmt::Debug for RegistrationTokenPut {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("RegistrationTokenPut { token: [redacted] }")
    }
}

impl std::fmt::Debug for AccountPut {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("AccountPut { password: [redacted] }")
    }
}

/// The repositories the daemon holds a registration token for; never a token.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RegistrationTokensView {
    pub repositories: Vec<String>,
}

/// Forgejo mints URL-safe base64 and does not fix the length.
///
/// # Errors
///
/// Returns a validation error for anything outside that shape.
pub fn validate_registration_token(value: &str) -> Result<(), ValidationError> {
    let is_valid = (20..=255).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    if is_valid {
        Ok(())
    } else {
        Err(ValidationError::new("token"))
    }
}

#[cfg(test)]
mod tests {
    use validator::Validate;

    use super::{AccountPut, RegistrationTokenPut};

    #[test]
    fn debug_output_never_carries_a_secret() {
        let token = RegistrationTokenPut {
            token: "abcdefghijklmnopqrstuvwxyz".to_owned(),
        };
        let account = AccountPut {
            password: "correct horse battery".to_owned(),
        };
        assert!(!format!("{token:?}").contains("abcdefghij"));
        assert!(!format!("{account:?}").contains("horse"));
    }

    #[test]
    fn a_token_outside_the_forgejo_shape_is_refused() {
        let short = RegistrationTokenPut {
            token: "short".to_owned(),
        };
        let spaced = RegistrationTokenPut {
            token: "abcdefghij klmnopqrstuvwxyz".to_owned(),
        };
        assert!(short.validate().is_err());
        assert!(spaced.validate().is_err());
    }
}

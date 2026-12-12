use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use flanforge_identifiers::ProfileName;

use super::{ConfigError, validate::ensure_range};

/// The live file's `[config_owned]` table: what the managed config owns here.
/// Only the daemon's reconcile writes it, in the same atomic replace as the
/// values it describes, so values and ownership can never disagree on disk.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfigOwned {
    /// Whole profiles; never single fields inside one.
    pub profiles: BTreeSet<ProfileName>,
    /// Dotted keys outside `profiles`, one setting at a time.
    pub settings: BTreeSet<String>,
    /// Owned profiles the managed config dropped: new allocations are refused
    /// and the profile is removed once its running allocations finish.
    pub retiring: BTreeSet<ProfileName>,
}

impl ConfigOwned {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty() && self.settings.is_empty() && self.retiring.is_empty()
    }

    #[must_use]
    pub fn is_profile_owned(&self, name: &str) -> bool {
        self.profiles.iter().any(|owned| owned.as_str() == name)
    }

    #[must_use]
    pub fn is_setting_owned(&self, key: &str) -> bool {
        self.settings.contains(key)
    }

    #[must_use]
    pub fn is_retiring(&self, name: &str) -> bool {
        self.retiring
            .iter()
            .any(|retiring| retiring.as_str() == name)
    }
}

/// Shape only: the reconcile writes this table, and a hand edit that breaks
/// its cross-references must not stop the daemon from starting.
pub(super) fn ensure_ownership_valid(owned: &ConfigOwned) -> Result<(), ConfigError> {
    let field = "config_owned.settings";
    ensure_range(field, &owned.settings.len(), 0, 4_096)?;
    for key in &owned.settings {
        let is_safe = (1..=200).contains(&key.len())
            && key.split('.').all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            })
            && !key.starts_with("profiles.")
            && !key.starts_with("config_owned.");
        if !is_safe {
            return Err(ConfigError::UnsafeValue { field });
        }
    }
    Ok(())
}

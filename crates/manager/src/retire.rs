use flanforge_config_model::Config;
use flanforge_core::unix_time;
use flanforge_identifiers::ProfileName;

use super::{AllocationManager, ManagerError};

/// How long a drained profile outlives its last allocation, so the allocator
/// job that releases it after the guest job ends still finds the profile.
const RELEASE_GRACE_SECONDS: u64 = 600;

/// Refuses a profile its managed config is removing; checked before any
/// admission side effect, such as a hot yield, runs.
pub(super) fn ensure_not_retiring(
    config: &Config,
    profile: &ProfileName,
) -> Result<(), ManagerError> {
    if config.config_owned.is_retiring(profile.as_str()) {
        return Err(ManagerError::ProfileRetiring(profile.to_string()));
    }
    Ok(())
}

impl AllocationManager {
    /// Admission's final word under the entries lock, against a fresh read:
    /// a profile that is retiring, or already gone while this request was
    /// being prepared, admits nothing. That ordering is what makes
    /// `is_profile_drained` safe to act on.
    pub(super) fn ensure_profile_admissible(
        &self,
        profile: &ProfileName,
    ) -> Result<(), ManagerError> {
        let config = self.inner.config.current();
        if !config.profiles.contains_key(profile) {
            return Err(ManagerError::UnknownProfile(profile.to_string()));
        }
        ensure_not_retiring(&config, profile)
    }

    /// True once the running configuration marks the profile retiring, no
    /// allocation on it is unfinished and none finished within the release
    /// grace. Under the lock admission holds, so an allocation admitted
    /// before the mark is counted and none comes after.
    pub async fn is_profile_drained(&self, profile: &ProfileName) -> bool {
        let entries = self.inner.entries.lock().await;
        if !self
            .inner
            .config
            .current()
            .config_owned
            .is_retiring(profile.as_str())
        {
            return false;
        }
        let now = unix_time();
        !entries.values().any(|entry| {
            let allocation = &entry.allocation;
            allocation.request.profile == *profile
                && (!allocation.state.is_terminal()
                    || allocation
                        .updated_at_unix
                        .saturating_add(RELEASE_GRACE_SECONDS)
                        > now)
        })
    }
}

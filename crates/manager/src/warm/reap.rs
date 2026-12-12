use std::sync::atomic::Ordering;

use flanforge_core::{AllocationMode, AllocationState, WarmImageState};
use flanforge_identifiers::ProfileName;
use flanforge_wire::WarmImageReapMode;

use crate::{AllocationManager, ManagerError, RetiredImage};

impl AllocationManager {
    /// Retires this profile's unused generations while admission is paused.
    ///
    /// # Errors
    /// Refuses preparation or regeneration races, unknown records, and failed proofs.
    pub async fn reap_warm(
        &self,
        profile: &ProfileName,
        mode: WarmImageReapMode,
    ) -> Result<Vec<RetiredImage>, ManagerError> {
        let _guard = self.inner.image_operations.write().await;
        if self.inner.is_closing.load(Ordering::Acquire) {
            return Err(ManagerError::ShuttingDown);
        }
        {
            let entries = self.inner.entries.lock().await;
            if entries.values().any(|entry| {
                let allocation = &entry.allocation;
                allocation.request.profile == *profile
                    && !allocation.state.is_terminal()
                    && (allocation.mode == AllocationMode::Regenerate
                        || matches!(
                            allocation.state,
                            AllocationState::Requested
                                | AllocationState::Preparing
                                | AllocationState::Booting
                        ))
            }) {
                return Err(ManagerError::WarmImageReapBusy);
            }
        }
        let mut record = self
            .inner
            .images
            .load(profile)
            .await?
            .ok_or_else(|| ManagerError::UnknownWarmImage(profile.to_string()))?;
        if record.state == WarmImageState::Staging {
            return Err(ManagerError::WarmImageReapBusy);
        }
        let config = self.inner.config.current();
        let previous = record
            .previous_name()
            .map_err(|_| ManagerError::InvalidRequest)?;
        let targets = [&record.warm_template, &previous];
        let protected = config.profiles.iter().any(|(name, configured)| {
            targets.contains(&&configured.template)
                || configured.warm_template.as_ref().is_some_and(|warm| {
                    (name != profile || warm != &record.warm_template)
                        && [
                            Some(warm.clone()),
                            warm.with_suffix(flanforge_identifiers::PREVIOUS_SUFFIX)
                                .ok(),
                            warm.with_suffix(flanforge_identifiers::STAGING_SUFFIX).ok(),
                        ]
                        .iter()
                        .flatten()
                        .any(|reserved| targets.contains(&reserved))
                })
        });
        if protected {
            return Err(ManagerError::WarmImageReapProtected);
        }
        // Persist intent first: a crash during deletion must never restore an old image.
        let mut intent = record.clone();
        intent.state = WarmImageState::Retired;
        self.inner.images.save(&intent).await?;
        let outcome = self
            .inner
            .worker
            .reap_warm(&record, config.profiles.get(profile), mode)
            .await
            .map_err(ManagerError::WarmImageReapFailed)?;
        if outcome.is_empty {
            self.inner.images.remove(profile).await?;
            self.inner.quarantined.lock().await.remove(profile);
        } else {
            record.state = if outcome.is_current_removed {
                WarmImageState::Retired
            } else {
                WarmImageState::Promoted
            };
            if record.previous.as_ref().is_some_and(|previous| {
                outcome
                    .retired
                    .iter()
                    .any(|item| item.generation == previous.generation && item.is_deleted)
            }) {
                record.previous = None;
            }
            self.inner.images.save(&record).await?;
        }
        Ok(outcome.retired)
    }
}

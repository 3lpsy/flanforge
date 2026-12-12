use std::time::Duration;

use flanforge_config_model::{Config, LIBVIRT_MIN_CLEANUP_TIMEOUT_SECONDS, Profile};
use flanforge_identifiers::VmName;

use super::{
    super::{AllocationManager, ManagerError, ReapRequest},
    plan::{ReapAuthorization, ReapCandidate, ReapInputs, plan_sweep, reserved_image_names},
};

impl AllocationManager {
    /// Deletes one candidate after re-planning against a fresh listing and the
    /// current configuration, so a name claimed since the plan was computed is
    /// left alone. This narrows the window rather than closing it: a reload can
    /// still land between the re-plan and the deletion.
    pub(super) async fn reap(&self, candidate: &ReapCandidate) -> Result<bool, ManagerError> {
        let Ok(name) = VmName::new(candidate.name.clone()) else {
            return Ok(false);
        };
        let config = self.inner.config.current();
        let images = self.inner.images.load_all().await?;
        // Re-read: a hot guest provisioned since the plan must claim its name
        // here, or the sweep deletes a machine that was just created.
        let hot = self.inner.hot.load_all().await?;
        let allocations = self.allocation_snapshot().await;
        let fresh = plan_sweep(ReapInputs {
            config: &config,
            machines: &self.inner.worker.machines().await?,
            allocations: &allocations,
            images: &images,
            hot: &hot,
        });
        if !fresh.iter().any(|current| {
            current.name == candidate.name && current.authorization == candidate.authorization
        }) {
            tracing::info!(name = %candidate.name, "reaper candidate was claimed before deletion");
            return Ok(false);
        }
        let profile_name = match &candidate.authorization {
            ReapAuthorization::Staging(profile) | ReapAuthorization::Image(profile) => {
                Some(profile)
            }
            ReapAuthorization::Record(_) | ReapAuthorization::Prefix => None,
        };
        let reaped = match &candidate.authorization {
            ReapAuthorization::Record(id) => {
                allocations.iter().find(|allocation| allocation.id == *id)
            }
            _ => None,
        };
        let profile = match reaped {
            Some(allocation) => config.profiles.get(&allocation.request.profile),
            None => profile_name.and_then(|profile| config.profiles.get(profile)),
        };
        self.inner
            .worker
            .delete_vm(ReapRequest {
                name: &name,
                authorization: &candidate.authorization,
                profile,
                record: profile_name
                    .and_then(|profile| images.iter().find(|record| &record.profile == profile)),
                reserved: &reserved_image_names(&config),
                budget: self.teardown_budget(cleanup_allowance(&config, profile)),
            })
            .await?;
        tracing::info!(name = %candidate.name, authorization = ?candidate.authorization, age_seconds = candidate.age_seconds, "reaper deleted an unreferenced VM");
        Ok(true)
    }
}

/// The teardown allowance a deletion gets. A guest one of the daemon's
/// profiles still names is torn down on that profile's allowance; an orphan
/// none names gets the widest configured one, because the shared minimum
/// cannot cover a stop, an undefine, and two volume deletes. A running
/// shutdown caps whatever this returns.
fn cleanup_allowance(config: &Config, profile: Option<&Profile>) -> Duration {
    let seconds = profile
        .map(|profile| profile.cleanup_timeout_seconds)
        .or_else(|| {
            config
                .profiles
                .values()
                .map(|profile| profile.cleanup_timeout_seconds)
                .max()
        })
        .unwrap_or(LIBVIRT_MIN_CLEANUP_TIMEOUT_SECONDS)
        .max(LIBVIRT_MIN_CLEANUP_TIMEOUT_SECONDS);
    Duration::from_secs(seconds)
}

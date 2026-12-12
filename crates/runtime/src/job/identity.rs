use std::time::Duration;

use flanforge_config_model::Profile;
use flanforge_manager::WorkerError;

use super::{GuestJob, RunnerDelivery};
use crate::GuestSession;

impl GuestJob {
    /// Selects the job identity after authorization and ordinary guest readiness.
    ///
    /// # Errors
    /// Returns an error when the identity, transport, or private home is unavailable.
    pub async fn for_profile(
        &self,
        profile: &Profile,
        session: &GuestSession,
    ) -> Result<Self, WorkerError> {
        let mut job = self.clone();
        job.guest = self.guest.for_profile(profile)?;
        if profile.privileged && matches!(self.delivery(), RunnerDelivery::HostCopy(_)) {
            tokio::time::timeout(
                Duration::from_secs(profile.boot_timeout_seconds),
                job.guest.ensure_runner_home(session),
            )
            .await
            .map_err(|_| {
                WorkerError::new("privileged runner home lookup exceeded its timeout")
            })??;
        }
        Ok(job)
    }
}

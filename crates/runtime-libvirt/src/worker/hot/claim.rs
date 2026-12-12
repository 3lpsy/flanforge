use std::time::Duration;

use flanforge_config_model::Profile;
use flanforge_identifiers::VmName;
use flanforge_manager::WorkerError;
use tokio_util::sync::CancellationToken;

use super::super::{LibvirtWorker, model::PreparedGuest};

impl LibvirtWorker {
    /// Binds a pool machine and joins it to the tailnet, the one readiness step
    /// a reused machine still owes. `bind_hot` stays join-free for the gate.
    pub(in crate::worker) async fn claim_hot(
        &self,
        name: &VmName,
        profile: &Profile,
        cancellation: &CancellationToken,
    ) -> Result<PreparedGuest, WorkerError> {
        let deadline =
            tokio::time::Instant::now() + Duration::from_secs(profile.boot_timeout_seconds);
        let prepared = self
            .bind_hot(name, &profile.template, cancellation, deadline)
            .await?;
        prepared.ensure_joined(cancellation, deadline).await?;
        Ok(prepared)
    }
}

use std::{path::PathBuf, sync::Arc, time::Duration};

use flanforge_config_model::{Config, RuntimeBackendKind};
use flanforge_core::Allocation;
use flanforge_forgejo::{BoundJob, ForgejoClient};
use flanforge_manager::WorkerError;

use super::RunnerRegistration;
use crate::{
    channel::{GuestChannel, GuestFileTransfer, GuestProcess},
    guest::{GuestControl, GuestSession, RunnerLog},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RunnerDelivery {
    HostCopy(PathBuf),
    Image,
}

/// A started guest runner, the job it was handed, and what waiting for that job
/// left of the idle TTL, so supervision continues one idle budget, not two.
#[derive(Debug)]
pub struct StartedRunner {
    pub process: Box<dyn GuestProcess>,
    pub job: BoundJob,
    pub idle_deadline: tokio::time::Instant,
    /// Where the runner's own output can be read, when anything keeps it.
    pub log: Option<RunnerLog>,
}

#[derive(Clone, Debug)]
pub struct GuestJob {
    pub(super) guest: GuestControl,
    registration: RunnerRegistration,
    poll: Duration,
    backend: RuntimeBackendKind,
    delivery: RunnerDelivery,
    /// Tart accepts an unpinned session only while this is off.
    is_host_key_verified: bool,
}

impl GuestJob {
    /// # Errors
    /// Returns an error when the guest configuration cannot drive SSH.
    pub fn new(
        config: &Config,
        forgejo: ForgejoClient,
        delivery: RunnerDelivery,
    ) -> Result<Self, WorkerError> {
        Ok(Self {
            guest: GuestControl::new_for_backend(
                config.guest.clone(),
                config.tailscale.clone(),
                config.runtime.ssh_path.clone(),
                config.runtime.scp_path.clone(),
                config.runtime.backend_kind(),
            )?,
            registration: RunnerRegistration::new(forgejo),
            poll: Duration::from_secs(config.runtime.poll_seconds),
            backend: config.runtime.backend_kind(),
            delivery,
            is_host_key_verified: is_host_key_verified(config),
        })
    }

    /// Binds one caller-built channel. A backend whose channel is per-domain
    /// cannot build the job once at open time, so it builds one per allocation
    /// and reuses the registration it opened with.
    #[must_use]
    pub fn with_channel(
        config: &Config,
        registration: RunnerRegistration,
        delivery: RunnerDelivery,
        channel: Arc<dyn GuestChannel>,
        transfer: Option<Arc<dyn GuestFileTransfer>>,
    ) -> Self {
        Self {
            guest: GuestControl::with_channel(
                &config.guest,
                config.tailscale.clone(),
                config.runtime.backend_kind(),
                channel,
                transfer,
            ),
            registration,
            poll: Duration::from_secs(config.runtime.poll_seconds),
            backend: config.runtime.backend_kind(),
            delivery,
            is_host_key_verified: is_host_key_verified(config),
        }
    }

    /// Admits an allocation only when its repository has a registration token.
    ///
    /// # Errors
    ///
    /// Returns an error when the tokens file is unreadable or has no entry for
    /// the allocation's repository.
    pub async fn ensure_repository_served(
        &self,
        allocation: &Allocation,
    ) -> Result<(), WorkerError> {
        self.registration.ensure_repository_served(allocation).await
    }

    pub(super) const fn registration(&self) -> &RunnerRegistration {
        &self.registration
    }

    pub(crate) const fn forgejo_client(&self) -> &ForgejoClient {
        self.registration.client()
    }

    pub(crate) const fn poll(&self) -> Duration {
        self.poll
    }

    pub(super) const fn guest(&self) -> &GuestControl {
        &self.guest
    }

    /// Whether this job joins guests to the configured tailnet.
    #[must_use]
    pub const fn is_tailscale_managed(&self) -> bool {
        self.guest.is_tailscale_managed()
    }

    pub(super) const fn delivery(&self) -> &RunnerDelivery {
        &self.delivery
    }

    pub(super) fn ensure_session(&self, session: &GuestSession) -> Result<(), WorkerError> {
        // A host-copied runner needs a file transport, and a channel without
        // one would otherwise leave the guest with no runner at all.
        if matches!(self.delivery, RunnerDelivery::HostCopy(_)) && !self.guest.is_transfer_bound() {
            return Err(WorkerError::new(
                "the guest control channel cannot deliver a host-copied runner",
            ));
        }
        // Both backends pin a key generated per machine; Tart drops the pin
        // only when the operator turned verification off.
        let is_pinned = session.is_allocation_pinned();
        let compatible = match (&self.backend, &self.delivery) {
            (RuntimeBackendKind::Tart, _) => is_pinned || !self.is_host_key_verified,
            (RuntimeBackendKind::Libvirt, RunnerDelivery::Image) => is_pinned,
            (RuntimeBackendKind::Libvirt, RunnerDelivery::HostCopy(_)) => false,
        };
        if compatible {
            Ok(())
        } else {
            Err(WorkerError::new(
                "guest trust or runner delivery does not match the runtime backend",
            ))
        }
    }
}

fn is_host_key_verified(config: &Config) -> bool {
    config
        .guest
        .ssh
        .as_ref()
        .is_some_and(|ssh| ssh.verify_host_key)
}

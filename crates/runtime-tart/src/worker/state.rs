use std::{collections::HashMap, future::Future, sync::Arc};

use flanforge_config_model::Config;
use flanforge_forgejo::ForgejoClient;
use flanforge_identifiers::ProfileName;
use flanforge_manager::WorkerError;
use flanforge_runtime::{GuestJob, RunnerDelivery};
use tokio::sync::{Mutex, OwnedMutexGuard};
use tokio_util::sync::CancellationToken;

use super::{
    super::{host_key::HostKeyStore, tart::TartClient},
    pool::HotPool,
};

#[derive(Clone, Debug)]
pub struct FlanForgeWorker {
    pub(crate) tart: TartClient,
    pub(crate) job: GuestJob,
    image_locks: Arc<ImageLocks>,
    /// Holds the `tart run` child of every machine the pool keeps. `tart run`
    /// is a child of `flanforged`, so this is what lets a guest outlive the
    /// worker that built it — and why a daemon restart takes the pool with it.
    pub(super) hot: Arc<HotPool>,
    pub(super) host_keys: HostKeyStore,
    /// Off only by the operator's choice; no machine is then pinned at all.
    pub(super) is_host_key_verified: bool,
}

#[derive(Debug, Default)]
struct ImageLocks {
    profiles: Mutex<HashMap<ProfileName, Arc<Mutex<()>>>>,
    #[cfg(test)]
    attempts: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    attempted: tokio::sync::Notify,
}

impl FlanForgeWorker {
    /// Preserves the existing Tart constructor for callers that already
    /// selected and validated the backend.
    #[must_use]
    pub fn new(config: &Config, forgejo: ForgejoClient) -> Self {
        Self::try_new(config, forgejo).unwrap_or_else(|error| unreachable!("Tart worker: {error}"))
    }

    /// Builds the Tart backend from a configuration selected for Tart.
    ///
    /// # Errors
    ///
    /// Returns an error when composition attempts to use another backend.
    pub fn try_new(config: &Config, forgejo: ForgejoClient) -> Result<Self, WorkerError> {
        let tart = config
            .runtime
            .tart()
            .ok_or_else(|| WorkerError::new("Tart worker requires the Tart backend"))?;
        // No host path means the base image bakes the runner, as on libvirt.
        let delivery = match &tart.runner_host_path {
            Some(source) => RunnerDelivery::HostCopy(source.clone()),
            None => RunnerDelivery::Image,
        };
        Ok(Self {
            tart: TartClient::new(config.runtime.clone()),
            job: GuestJob::new(config, forgejo, delivery)?,
            image_locks: Arc::new(ImageLocks::default()),
            hot: Arc::new(HotPool::default()),
            host_keys: HostKeyStore::new(&config.runtime.state_dir),
            is_host_key_verified: config
                .guest
                .ssh
                .as_ref()
                .is_some_and(|ssh| ssh.verify_host_key),
        })
    }

    pub(crate) async fn lock_profile_image(&self, profile: &ProfileName) -> OwnedMutexGuard<()> {
        #[cfg(test)]
        {
            self.image_locks
                .attempts
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.image_locks.attempted.notify_waiters();
        }
        let lock = self
            .image_locks
            .profiles
            .lock()
            .await
            .entry(profile.clone())
            .or_default()
            .clone();
        lock.lock_owned().await
    }

    #[cfg(test)]
    pub(crate) async fn wait_for_image_lock_attempts(&self, expected: usize) {
        loop {
            let notified = self.image_locks.attempted.notified();
            if self
                .image_locks
                .attempts
                .load(std::sync::atomic::Ordering::SeqCst)
                >= expected
            {
                return;
            }
            notified.await;
        }
    }

    pub(crate) async fn phase<T, F>(
        cancellation: &CancellationToken,
        deadline: tokio::time::Instant,
        timeout_message: &'static str,
        future: F,
    ) -> Result<T, WorkerError>
    where
        F: Future<Output = Result<T, WorkerError>>,
    {
        GuestJob::phase(cancellation, deadline, timeout_message, future).await
    }

    #[cfg(test)]
    pub(crate) async fn wait_for_job_handle(
        &self,
        allocation: &flanforge_core::Allocation,
        profile: &flanforge_config_model::Profile,
        cancellation: &CancellationToken,
        deadline: tokio::time::Instant,
    ) -> Result<flanforge_forgejo::BoundJob, WorkerError> {
        self.job
            .wait_for_job_handle(allocation, profile, cancellation, deadline)
            .await
    }

    #[cfg(test)]
    pub(crate) async fn supervise(
        &self,
        started: flanforge_runtime::StartedRunner,
        allocation: &flanforge_core::Allocation,
        profile: &flanforge_config_model::Profile,
        reporter: &flanforge_manager::AllocationReporter,
        cancellation: &CancellationToken,
    ) -> Result<(), WorkerError> {
        self.job
            .supervise(started, allocation, profile, reporter, cancellation)
            .await
    }
}

use std::time::Duration;

use async_trait::async_trait;
use flanforge_config_model::Profile;
use flanforge_core::{Allocation, AllocationState, BaseFingerprint, CloneSource, WarmImageRecord};
use flanforge_identifiers::{ProfileName, VmName};
use flanforge_manager::{
    AllocationReporter, AllocationWorker, CleanupBudget, HostMachine, HotReset, HotRetainRequest,
    ReapRequest, WorkerError,
};
use flanforge_wire::{RuntimeHealth, RuntimeStatus};
use tokio_util::sync::CancellationToken;

use super::FlanForgeWorker;

#[async_trait]
impl AllocationWorker for FlanForgeWorker {
    async fn reap_warm(
        &self,
        record: &WarmImageRecord,
        profile: Option<&Profile>,
        mode: flanforge_wire::WarmImageReapMode,
    ) -> Result<flanforge_manager::WarmImageReapOutcome, WorkerError> {
        let budget =
            Duration::from_secs(profile.map_or(120, |profile| profile.cleanup_timeout_seconds));
        tokio::time::timeout(budget, self.reap_warm_images(record, profile, mode))
            .await
            .map_err(|_| WorkerError::new("warm image retirement exceeded its budget"))?
    }

    fn is_clone_source_evidence_deferred(&self) -> bool {
        true
    }

    async fn run(
        &self,
        mut allocation: Allocation,
        profile: Profile,
        reporter: AllocationReporter,
        cancellation: CancellationToken,
    ) -> Result<(), WorkerError> {
        tracing::info!(allocation_id = %allocation.id, profile = %allocation.request.profile, "allocation worker started");
        self.job.ensure_repository_served(&allocation).await?;
        let boot_timeout = Duration::from_secs(profile.boot_timeout_seconds);
        // A reused machine is already up, so the clone, the boot, and the
        // readiness wait are skipped; the tailnet join is not. The manager
        // proved it live and moved the allocation to `Preparing` first.
        let (mut vm, session) = if let Some(pooled) = allocation.origin.hot_vm_name() {
            (
                None,
                self.claim_hot(pooled, &cancellation, boot_timeout).await?,
            )
        } else {
            reporter
                .transition(AllocationState::Preparing)
                .await
                .map_err(|error| WorkerError::new(error.to_string()))?;
            let boot_deadline = tokio::time::Instant::now() + boot_timeout;
            let (vm, session) = self
                .prepare_vm(
                    &mut allocation,
                    &profile,
                    &reporter,
                    &cancellation,
                    boot_deadline,
                    boot_timeout,
                )
                .await?;
            (Some(vm), session)
        };
        reporter
            .transition(AllocationState::Registering)
            .await
            .map_err(|error| WorkerError::new(error.to_string()))?;
        let mut job_worker = self.clone();
        job_worker.job = self.job.for_profile(&profile, &session).await?;
        let started = job_worker
            .start_runner(
                &mut allocation,
                &profile,
                &reporter,
                &cancellation,
                &session,
            )
            .await?;
        let supervised = job_worker
            .job
            .supervise(started, &allocation, &profile, &reporter, &cancellation)
            .await;
        // Warm retention runs while the guest is still up and before the Tart
        // child is dropped; it reports an outcome and never fails the
        // allocation.
        if let Some(vm) = &mut vm
            && supervised.is_ok()
        {
            job_worker
                .ensure_retained(
                    &allocation,
                    &profile,
                    vm,
                    &session,
                    &reporter,
                    &cancellation,
                )
                .await;
        }
        // The guest this allocation cloned is handed to the pool before `run`
        // returns and `kill_on_drop` takes the VM with it. Parked, not claimed:
        // the manager decides whether to keep it, and cleanup drops whatever it
        // declined so nothing is left running with no supervisor.
        if let Some(vm) = vm
            && allocation.hot_lane.is_some()
            && supervised.is_ok()
        {
            self.hot.park(&allocation.vm_name, vm).await;
        }
        supervised
    }

    async fn machines(&self) -> Result<Vec<HostMachine>, WorkerError> {
        self.tart.host_machines().await
    }

    /// Probes with the bounded listing, so a missing or wedged `tart` binary
    /// reports Unavailable instead of the neutral default's silent Healthy.
    async fn runtime_status(&self) -> RuntimeStatus {
        match self.tart.list().await {
            Ok(_) => RuntimeStatus::tart(RuntimeHealth::Healthy, None),
            Err(error) => RuntimeStatus::tart(RuntimeHealth::Unavailable, Some(&error.to_string())),
        }
    }

    async fn base_fingerprint(&self, template: &VmName) -> Option<BaseFingerprint> {
        self.tart.fingerprint(template).await
    }

    /// The source is one of this profile's own declared names, so its disk is
    /// measured from the library the `tart` child itself reads.
    async fn base_storage_mb(&self, _profile: &ProfileName, source: &CloneSource) -> Option<u64> {
        self.tart.base_storage_mb(source.name.as_str()).await
    }

    async fn delete_vm(&self, request: ReapRequest<'_>) -> Result<(), WorkerError> {
        self.reap_vm(request).await
    }

    /// Clones the retained `<warm>.previous` generation back over the live
    /// name. The presence check lives here rather than in the manager, which
    /// has no business computing a name-shaped fact for a backend.
    async fn ensure_warm_restored(
        &self,
        profile: &Profile,
        record: &WarmImageRecord,
    ) -> Result<(), WorkerError> {
        let previous = record
            .previous_name()
            .map_err(|error| WorkerError::new(error.to_string()))?;
        if self.tart.is_absent_image(&previous).await {
            return Err(WorkerError::new(
                "no warm image survives this profile; allocations boot cold",
            ));
        }
        // Runs during startup recovery, where a wedged `tart clone` would
        // otherwise hang the daemon before it ever binds the listener.
        tokio::time::timeout(
            Duration::from_secs(profile.cleanup_timeout_seconds),
            self.tart
                .clone_image(&previous, &record.warm_template, profile, None),
        )
        .await
        .map_err(|_| WorkerError::new("warm image restore exceeded its timeout"))?
    }

    /// Runs before any allocation: no pre-restart machine is reused, so no
    /// pre-restart key is needed.
    async fn ensure_recovered(&self) -> Result<(), WorkerError> {
        self.host_keys.ensure_all_removed().await
    }

    async fn ensure_hot_retained(&self, request: HotRetainRequest<'_>) -> Result<(), WorkerError> {
        self.retain_hot(request).await
    }

    async fn ensure_hot_reset(
        &self,
        guest: &flanforge_core::HotGuest,
        reset: HotReset,
    ) -> Result<(), WorkerError> {
        self.reset_hot(guest, reset).await
    }

    async fn is_hot_live(&self, guest: &flanforge_core::HotGuest) -> bool {
        self.is_hot_alive(guest).await
    }

    async fn ensure_hot_evicted(
        &self,
        guest: &flanforge_core::HotGuest,
        budget: CleanupBudget,
    ) -> Result<(), WorkerError> {
        self.evict_hot(guest, budget).await
    }

    async fn cleanup(
        &self,
        allocation: Allocation,
        budget: CleanupBudget,
    ) -> Result<(), WorkerError> {
        tracing::info!(allocation_id = %allocation.id, "allocation cleanup started");
        // A machine the pool kept is not this allocation's to destroy, and a
        // reused one was never this allocation's at all. Anything the pool
        // parked but declined is dropped here, which kills its VM — so a
        // machine is never left running with nothing supervising it.
        let is_pooled = if allocation.origin.is_hot_reuse() {
            true
        } else {
            self.hot.release_unclaimed(&allocation.vm_name).await;
            self.hot.is_claimed(&allocation.vm_name).await
        };
        if is_pooled {
            tracing::info!(allocation_id = %allocation.id, vm_name = %allocation.vm_name, "the guest is the pool's; cleanup leaves it running");
            return Ok(());
        }
        tokio::time::timeout(budget.timeout(), self.tart.remove_owned(&allocation))
            .await
            .map_err(|_| WorkerError::new("Tart cleanup exceeded its timeout"))??;
        self.forget_host_key(&allocation.vm_name).await;
        Ok(())
    }
}

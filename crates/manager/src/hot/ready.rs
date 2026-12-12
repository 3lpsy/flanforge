use flanforge_core::{Allocation, AllocationId, AllocationState, HotDrainReason};

use super::super::{AllocationManager, AllocationReporter, WorkerError};

impl AllocationManager {
    /// Checks that the machine this allocation claimed is still there, before
    /// the backend's own `run` is entered.
    ///
    /// This is the whole of what a hot claim still pays for. There is nothing
    /// to build: the pool holds only machines a previous allocation left
    /// behind, so a claim either finds one alive or finds nothing.
    ///
    /// # Errors
    ///
    /// Returns an error when the claimed machine is not live. The machine is
    /// evicted and this allocation fails, rather than the daemon silently
    /// re-cloning under an allocation the operator was told reused a guest.
    pub(crate) async fn ensure_hot_ready(
        &self,
        allocation: &Allocation,
        reporter: &AllocationReporter,
    ) -> Result<(), WorkerError> {
        let Some(vm_name) = allocation.origin.hot_vm_name() else {
            return Ok(());
        };
        flanforge_trace_context::Unit::new(flanforge_trace_context::Operation::HotReady)
            .with_allocation(allocation.id.into_uuid())
            .run_result(self.claimed_hot_ready(vm_name, reporter))
            .await
    }

    async fn claimed_hot_ready(
        &self,
        vm_name: &flanforge_identifiers::VmName,
        reporter: &AllocationReporter,
    ) -> Result<(), WorkerError> {
        let guest = match self.inner.hot.load(vm_name).await {
            Ok(Some(guest)) => guest,
            Ok(None) => {
                return Err(WorkerError::new(
                    "the hot guest record this allocation claimed is gone",
                ));
            }
            Err(error) => return Err(WorkerError::new(error.to_string())),
        };
        // `Preparing` is where a hot allocation and a cold one still agree;
        // what happens next is the whole saving.
        reporter
            .transition(AllocationState::Preparing)
            .await
            .map_err(|error| WorkerError::new(error.to_string()))?;
        if !self.inner.worker.is_hot_live(&guest).await {
            self.ensure_hot_evicted(&guest, HotDrainReason::MachineGone)
                .await;
            return Err(WorkerError::new("the claimed hot guest is no longer live"));
        }
        tracing::info!(
            vm_name = %guest.vm_name,
            jobs_served = guest.jobs_served,
            "claimed a hot guest; the clone, the boot, and the readiness wait are all skipped"
        );
        Ok(())
    }

    /// Evicts a hot claim's machine when the claim ended still in `Preparing`,
    /// since the recycle gate cannot judge the tailnet state it left behind.
    pub(crate) async fn ensure_failed_claim_evicted(&self, id: AllocationId) {
        let Ok(allocation) = self.get(id).await else {
            return;
        };
        let Some(vm_name) = allocation.origin.hot_vm_name() else {
            return;
        };
        if allocation.state != AllocationState::Preparing {
            return;
        }
        // Only this allocation's own claim is its to evict; a record already
        // gone was evicted when the claim found the machine dead.
        let guest = match self.inner.hot.load(vm_name).await {
            Ok(Some(guest)) if guest.claimed_by == Some(id) => guest,
            Ok(_) => return,
            Err(error) => {
                tracing::error!(%vm_name, %error, "cannot read the hot record of a failed claim");
                return;
            }
        };
        tracing::warn!(
            vm_name = %guest.vm_name,
            allocation_id = %id,
            "a hot claim failed before registering; its machine is evicted"
        );
        self.ensure_hot_evicted(&guest, HotDrainReason::ResetFailed)
            .await;
    }
}

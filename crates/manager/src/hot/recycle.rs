use std::time::Duration;

use flanforge_config_model::Profile;
use flanforge_core::{
    Allocation, AllocationState, HotDrainReason, HotGuest, HotLane, HotRelease, HotState, unix_time,
};

use super::{
    super::{AllocationManager, HotReset, HotRetainRequest},
    claim::retained_record,
};

impl AllocationManager {
    /// Hands a machine to the pool once its job has ended, or lets teardown
    /// destroy it, and returns which it was for the allocation's record.
    ///
    /// Two ways in, one way out. An allocation that reused a machine releases
    /// it; one that was flagged for retention hands over the guest it cloned,
    /// once its job completed. Both then run the recycle gate, and both fail
    /// the same way: anything but a clean pass destroys the machine and the
    /// next request clones. Recycling never fails a job; the job is already over.
    ///
    /// The backend is told the outcome by whether it holds the machine, which
    /// is what its own `cleanup` reads. Idempotent, because `ensure_terminal`
    /// is: a pass that fails at its final transition leaves the allocation
    /// non-terminal, and a later cancel re-enters. Both arms below decide from
    /// the durable record, so a second pass finds the release already made,
    /// does nothing and returns `None`, as does a pass with no machine to judge.
    pub(crate) async fn ensure_hot_released(
        &self,
        allocation: &Allocation,
        profile: &Profile,
        outcome: AllocationState,
    ) -> Option<HotRelease> {
        if let Some(vm_name) = allocation.origin.hot_vm_name() {
            return self
                .ensure_hot_recycled(allocation, vm_name.clone(), profile)
                .await;
        }
        let lane = allocation.hot_lane?;
        if outcome != AllocationState::Completed {
            return self.hot_retention_refused(allocation).await;
        }
        self.ensure_hot_retained(allocation, profile, lane).await
    }

    /// Only a completed job proves its guest passed readiness, so no other
    /// outcome hands a guest over; Tart parks a completed job's guest alone too.
    async fn hot_retention_refused(&self, allocation: &Allocation) -> Option<HotRelease> {
        // Nothing to judge, or an earlier pass that saw the job complete already decided.
        if !allocation.vm_created
            || allocation.hot_release.is_some()
            || matches!(self.inner.hot.load(&allocation.vm_name).await, Ok(Some(_)))
        {
            return None;
        }
        Some(HotRelease::TornDown {
            reason: HotDrainReason::Unverifiable,
        })
    }

    /// Releases the machine this allocation reused back into the pool.
    async fn ensure_hot_recycled(
        &self,
        allocation: &Allocation,
        vm_name: flanforge_identifiers::VmName,
        profile: &Profile,
    ) -> Option<HotRelease> {
        let guest = match self.inner.hot.load(&vm_name).await {
            Ok(Some(guest)) => guest,
            Ok(None) => {
                tracing::warn!(%vm_name, "the hot record this allocation claimed is gone");
                return None;
            }
            Err(error) => {
                tracing::error!(%vm_name, %error, "cannot read the hot record to release it");
                return None;
            }
        };
        // Only this allocation's own claim is this allocation's to release. A
        // record already back in the pool means an earlier pass released it,
        // and evicting on that would destroy a machine the pool legitimately
        // holds — possibly one another allocation has since claimed.
        if guest.claimed_by != Some(allocation.id) {
            tracing::debug!(%vm_name, allocation_id = %allocation.id, state = ?guest.state, "the hot claim was already released");
            return None;
        }
        let mut guest = guest;
        if guest.ensure_released().is_err() {
            return Some(
                self.ensure_hot_discarded(&guest, HotDrainReason::ResetFailed)
                    .await,
            );
        }
        if let Err(error) = self.inner.hot.save(&guest).await {
            tracing::error!(%vm_name, %error, "cannot record the hot release; evicting the machine");
            return Some(
                self.ensure_hot_discarded(&guest, HotDrainReason::ResetFailed)
                    .await,
            );
        }
        Some(self.ensure_hot_gated(guest, profile, None).await)
    }

    /// Takes over the guest a hot-flagged allocation cloned. The backend keeps
    /// the machine alive past the worker that built it, which on Tart is the
    /// whole difference: the `tart run` child has to leave the worker's scope.
    async fn ensure_hot_retained(
        &self,
        allocation: &Allocation,
        profile: &Profile,
        lane: HotLane,
    ) -> Option<HotRelease> {
        if !allocation.vm_created {
            return None;
        }
        // Each refusal below leaves the guest to the ordinary teardown.
        let torn_down = |reason| Some(HotRelease::TornDown { reason });
        let Some(hot) = profile.hot.filter(|hot| hot.enabled) else {
            return torn_down(HotDrainReason::ConfigReloaded);
        };
        // A record already naming this machine is an earlier pass's retention;
        // overwriting it would reset the machine's history and re-run the gate
        // over a guest the pool is already serving from.
        if matches!(self.inner.hot.load(&allocation.vm_name).await, Ok(Some(_))) {
            tracing::debug!(allocation_id = %allocation.id, vm_name = %allocation.vm_name, "the guest was already retained");
            return None;
        }
        let Some(guest) = retained_record(allocation, lane) else {
            tracing::warn!(allocation_id = %allocation.id, "a hot allocation recorded no size or source, so its guest cannot be retained");
            return torn_down(HotDrainReason::Unverifiable);
        };
        // The record is written before the machine is anyone else's, so a
        // machine the pool holds is never a machine with no record.
        if let Err(error) = self.inner.hot.save(&guest).await {
            tracing::error!(vm_name = %guest.vm_name, %error, "cannot record a retained hot guest; it is torn down as usual");
            return torn_down(HotDrainReason::ResetFailed);
        }
        let reset = HotReset {
            simulator_reset: hot.simulator_reset,
            budget: self.teardown_budget(Duration::from_secs(hot.reset_timeout_seconds)),
        };
        if let Err(error) = self
            .inner
            .worker
            .ensure_hot_retained(HotRetainRequest {
                guest: &guest,
                allocation,
                profile,
                reset,
            })
            .await
        {
            tracing::warn!(vm_name = %guest.vm_name, %error, "the backend could not take the guest into the pool; it is torn down as usual");
            if let Err(error) = self.inner.hot.remove(&guest.vm_name).await {
                tracing::error!(vm_name = %guest.vm_name, %error, "a withdrawn retention left its record behind");
                // `Provisioning` has no edge to `Draining`, so without a reason
                // stamped on it this record would hold a slot and a size until
                // the daemon restarts.
                self.ensure_hot_eviction_pending(&guest, HotDrainReason::ResetFailed)
                    .await;
            }
            return torn_down(HotDrainReason::ResetFailed);
        }
        Some(self.ensure_hot_gated(guest, profile, Some(reset)).await)
    }

    /// The one gate both paths run through: reset, then join the pool or be
    /// destroyed. `already_reset` carries the retention's own pass so the gate
    /// is not run twice over one machine.
    async fn ensure_hot_gated(
        &self,
        mut guest: HotGuest,
        profile: &Profile,
        already_reset: Option<HotReset>,
    ) -> HotRelease {
        let Some(hot) = profile.hot.filter(|hot| hot.enabled) else {
            // The profile stopped naming hot while this machine was claimed.
            return self
                .ensure_hot_discarded(&guest, HotDrainReason::ConfigReloaded)
                .await;
        };
        if already_reset.is_none() {
            let reset = HotReset {
                simulator_reset: hot.simulator_reset,
                budget: self.teardown_budget(Duration::from_secs(hot.reset_timeout_seconds)),
            };
            if let Err(error) = self.inner.worker.ensure_hot_reset(&guest, reset).await {
                tracing::warn!(vm_name = %guest.vm_name, %error, "the recycle gate did not pass; the machine is evicted and the next request clones");
                return self
                    .ensure_hot_discarded(&guest, HotDrainReason::ResetFailed)
                    .await;
            }
        }
        // A drain stamped while the gate ran — `hot: "evict"`, a reload, the
        // global kill switch — is the answer, not this pass's clean verdict.
        // `Recycling` has no edge to `Draining`, so this read is the only place
        // that request can be honoured before the machine serves another job.
        if let Some(reason) = self.hot_drain_pending(&guest.vm_name).await {
            tracing::info!(vm_name = %guest.vm_name, ?reason, "a hot guest was drained while its recycle gate ran; it does not rejoin the pool");
            return self.ensure_hot_discarded(&guest, reason).await;
        }
        // A machine past its lifetime, its job count or its base would only
        // join the pool for the sweep below to retire it, so it goes here.
        if let Some(reason) = self
            .hot_bound_reached(&guest, &hot, &profile.template, unix_time())
            .await
        {
            tracing::info!(vm_name = %guest.vm_name, ?reason, "a recycled hot guest reached a bound; it does not rejoin the pool");
            return self.ensure_hot_discarded(&guest, reason).await;
        }
        if guest.ensure_state(HotState::Idle).is_err() || self.inner.hot.save(&guest).await.is_err()
        {
            tracing::error!(vm_name = %guest.vm_name, "a reset machine could not join the pool; evicting it rather than leaving it unclaimable");
            return self
                .ensure_hot_discarded(&guest, HotDrainReason::ResetFailed)
                .await;
        }
        tracing::info!(
            vm_name = %guest.vm_name,
            profile = %guest.profile,
            lane = ?guest.lane,
            jobs_served = guest.jobs_served,
            "hot guest is in the pool"
        );
        self.emit(
            flanforge_store::Event::new(flanforge_store::EventKind::HotRecycled)
                .with_vm_name(guest.vm_name.clone())
                .with_profile(guest.profile.clone())
                .with_payload(
                    &serde_json::json!({"lane": guest.lane, "jobs_served": guest.jobs_served}),
                ),
        )
        .await;
        // The machine it just joined may now be one too many for its lane.
        self.ensure_hot_bounded().await;
        HotRelease::Kept
    }

    /// Destroys a machine the release could not keep and says why.
    async fn ensure_hot_discarded(&self, guest: &HotGuest, reason: HotDrainReason) -> HotRelease {
        self.ensure_hot_evicted(guest, reason).await;
        HotRelease::TornDown { reason }
    }
}

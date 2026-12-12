use std::{collections::HashMap, sync::atomic::Ordering};

use flanforge_core::{
    Allocation, AllocationId, AllocationRequest, ForgejoClaims, HotDrainReason, HotGuest, HotState,
    RequestOptions,
};
use flanforge_identifiers::RunnerLabel;
use tokio::sync::{MutexGuard, watch};
use tokio_util::sync::CancellationToken;

use flanforge_store::{Event, EventKind};

use super::super::{
    AllocationManager, BusyReason, ManagerError, admission,
    hot::{self, HotClaim},
    resolve::vm_name,
    retire,
    state::prune_terminal_history,
};
use super::{
    authorize::{Resolved, with_selected_job},
    decision::HotDecision,
    model::{CreateAllocation, Entry},
};

impl AllocationManager {
    /// Gives a claim back when the allocation it was made for never became
    /// durable, under the entries lock the claim was saved under. The machine
    /// drains with its claim cleared and is destroyed once the lock is released,
    /// rather than guessing that it is still clean.
    async fn abandon_hot_claim(
        &self,
        entries: MutexGuard<'_, HashMap<AllocationId, Entry>>,
        claim: Option<&HotClaim>,
    ) {
        let Some(HotClaim::Reused { guest, .. }) = claim else {
            return;
        };
        let mut draining = HotGuest::clone(guest);
        draining.claimed_by = None;
        if draining.ensure_state(HotState::Draining).is_err() {
            return;
        }
        draining.drain_reason = Some(HotDrainReason::ResetFailed);
        if let Err(error) = self.inner.hot.save(&draining).await {
            tracing::error!(vm_name = %draining.vm_name, %error, "an abandoned hot claim was not released");
            return;
        }
        drop(entries);
        self.ensure_hot_evicted(&draining, HotDrainReason::ResetFailed)
            .await;
    }

    async fn save_hot_claim(
        &self,
        allocation_id: AllocationId,
        claim: Option<&HotClaim>,
    ) -> Result<(), ManagerError> {
        if let Some(HotClaim::Reused { guest, .. }) = claim {
            self.inner.hot.save(guest).await?;
            self.emit(
                Event::new(EventKind::HotClaimed)
                    .with_allocation(allocation_id)
                    .with_vm_name(guest.vm_name.clone())
                    .with_profile(guest.profile.clone())
                    .with_payload(&serde_json::json!({"jobs_served": guest.jobs_served})),
            )
            .await;
        }
        Ok(())
    }

    /// Creates an authorized allocation or returns its idempotent predecessor.
    ///
    /// # Errors
    ///
    /// Returns an error for policy denial, conflicting active work, invalid VM
    /// names, or persistence failures.
    pub async fn create(
        &self,
        request: AllocationRequest,
        options: RequestOptions,
        claims: &ForgejoClaims,
    ) -> Result<CreateAllocation, ManagerError> {
        flanforge_trace_context::operation_result(
            flanforge_trace_context::Operation::Admission,
            async {
                let _image_guard = self.inner.image_operations.read().await;
                let config = self.inner.config.current();
                let resolved = self.authorize(&config, &request, options, claims).await?;
                let request = with_selected_job(request, &resolved.profile);
                if let Err(refusal) = retire::ensure_not_retiring(&config, &request.profile) {
                    // A job already admitted still gets its own allocation back.
                    let entries = self.inner.entries.lock().await;
                    return idempotent(&entries, &request, &resolved.profile.job_name)
                        .ok_or(refusal);
                }
                let hot_context = self
                    .prepare_hot(&config, &request, &resolved, options)
                    .await;
                let Resolved {
                    profile,
                    size,
                    mode,
                    source,
                    lane,
                    age_seconds,
                } = resolved;

                // Probed before the lock; classified under it, against this snapshot.
                // Read after both evictions above, so the snapshot cannot charge a
                // slot this request just freed.
                let machines = self.host_machines().await;

                let mut entries = self.inner.entries.lock().await;
                // The records are read under the lock every drain commits under, so a
                // claim is never planned on a machine a concurrent pass already drained.
                let hot = self.inner.hot.load_all().await;
                if self.inner.is_closing.load(Ordering::Acquire) {
                    return Err(ManagerError::ShuttingDown);
                }
                if let Some(existing) = idempotent(&entries, &request, &profile.job_name) {
                    return Ok(existing);
                }
                self.ensure_profile_admissible(&request.profile)?;
                Self::ensure_sole_producer(&entries, &request.profile, mode)?;
                let machines =
                    machines.map_err(|_| admission::busy(BusyReason::ProbeFailed, None))?;
                let hot = admission::hot_snapshot(hot, &config)?;
                Self::ensure_capacity(&entries, &config, size, &machines, &hot)?;

                let runner_label =
                    RunnerLabel::new(format!("{}-{}", profile.runner_label, uuid::Uuid::new_v4()))
                        .map_err(|error| ManagerError::InvalidRunnerLabel(error.to_string()))?;
                let vm_name = vm_name(&config, &request, &profile)?;
                let mut allocation = Allocation::new(request, vm_name, runner_label, mode, size);
                if !self.inner.worker.is_clone_source_evidence_deferred() {
                    allocation.set_clone_source(source.source, source.warm_generation);
                }
                // The claim itself is a pure state decision against the snapshot and
                // the names live entries already hold; only its commit touches a store,
                // beside the allocation's own commit so one decision leaves one pair of
                // records or neither.
                let claim = hot_context.as_ref().and_then(|context| {
                    hot::plan_hot_claim(&entries, &hot, context, allocation.id)
                });
                let decision = HotDecision {
                    claim: claim.as_ref(),
                    context: hot_context.as_ref(),
                    lane,
                    age_seconds,
                    mode,
                    max_hot_vms: config.runtime.max_hot_vms,
                };
                decision.apply(&mut allocation, options, &profile);
                self.save_hot_claim(allocation.id, claim.as_ref()).await?;
                if let Err(error) = self.inner.store.save(&allocation).await {
                    self.abandon_hot_claim(entries, claim.as_ref()).await;
                    return Err(error.into());
                }
                let (sender, receiver) = watch::channel(allocation.clone());
                let cancellation = CancellationToken::new();
                entries.insert(
                    allocation.id,
                    Entry {
                        allocation: allocation.clone(),
                        sender,
                        cancellation: cancellation.clone(),
                        is_supervised: true,
                        is_terminalizing: false,
                    },
                );
                prune_terminal_history(&mut entries, self.inner.tuning.history_limit);
                drop(entries);

                tracing::info!(
                    allocation_id = %allocation.id,
                    repository = %allocation.request.repository,
                    profile = %allocation.request.profile,
                    run_id = allocation.request.run_id,
                    run_attempt = allocation.request.run_attempt,
                    vm_name = %allocation.vm_name,
                    hot = ?allocation.origin.hot_vm_name(),
                    "allocation created"
                );
                self.spawn_worker(allocation.clone(), profile, cancellation);
                Ok(CreateAllocation {
                    allocation,
                    receiver,
                    is_new: true,
                })
            },
        )
        .await
    }
}

/// Preferences cannot create another worker for the same selected job attempt.
fn idempotent(
    entries: &HashMap<AllocationId, Entry>,
    request: &AllocationRequest,
    default_job_name: &str,
) -> Option<CreateAllocation> {
    let entry = entries.values().find(|entry| {
        !entry.allocation.state.is_terminal()
            && entry
                .allocation
                .request
                .is_same_attempt(request, default_job_name)
    })?;
    tracing::info!(
        allocation_id = %entry.allocation.id,
        state = ?entry.allocation.state,
        "returning idempotent allocation"
    );
    Some(CreateAllocation {
        allocation: entry.allocation.clone(),
        receiver: entry.sender.subscribe(),
        is_new: false,
    })
}

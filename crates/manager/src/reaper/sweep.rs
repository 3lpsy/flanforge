use std::collections::{BTreeSet, HashSet};

use flanforge_core::{Allocation, AllocationMode, unix_time};
use flanforge_identifiers::ProfileName;
use serde::{Deserialize, Serialize};

use super::{
    super::{AllocationManager, HostMachine, ManagerError, RetiredImage},
    plan::{ReapCandidate, ReapInputs, plan_sweep, unaged_candidates},
};

/// Why a pass could plan nothing, so an empty report is not read as a clean
/// host when the daemon simply cannot tell.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SweepInertReason {
    /// No machine age is determinable. On Tart that is a library location
    /// that cannot be derived or read at all; on libvirt it is no domain
    /// carrying an ownership manifest.
    AgeUndeterminable,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct SweepReport {
    pub planned: Vec<ReapCandidate>,
    pub deleted: Vec<String>,
    pub skipped: Vec<String>,
    /// Prefix-owned names dropped for want of a determinable age. The sweep
    /// cannot apply its age gate to them, so it never collects them.
    #[serde(default)]
    pub unaged: Vec<String>,
    /// Warm image records dropped because nothing they name survives.
    #[serde(default)]
    pub pruned_records: Vec<ProfileName>,
    /// Warm generations the backend considered for retirement. Populated on a
    /// dry run too, with `is_deleted` false.
    #[serde(default)]
    pub retired_images: Vec<RetiredImage>,
    #[serde(default)]
    pub inert_reason: Option<SweepInertReason>,
    pub finished_at_unix: u64,
}

impl AllocationManager {
    /// Sweeps unreferenced clones and images; a dry run reports and deletes
    /// nothing, and does not replace the record of the last deleting pass.
    ///
    /// # Errors
    ///
    /// Returns an error when the host cannot be listed or the image records
    /// cannot be read; a single failed deletion is reported as skipped.
    pub async fn sweep(&self, is_dry_run: bool) -> Result<SweepReport, ManagerError> {
        flanforge_trace_context::operation_result(
            flanforge_trace_context::Operation::WorkerSweep,
            self.sweep_now(is_dry_run),
        )
        .await
    }

    async fn sweep_now(&self, is_dry_run: bool) -> Result<SweepReport, ManagerError> {
        // Lifecycle bounds first, and only on a deleting pass: a machine past
        // max_lifetime or idle_ttl must give its slot back without an operator
        // asking, and a dry run reports rather than acts.
        if !is_dry_run {
            self.ensure_hot_bounded().await;
        }
        let config = self.inner.config.current();
        let images = self.inner.images.load_all().await?;
        let hot = self.inner.hot.load_all().await?;
        let machines = self.inner.worker.machines().await?;
        let inert_reason = inert_reason(&machines);
        let allocations = self.allocation_snapshot().await;
        let inputs = ReapInputs {
            config: &config,
            machines: &machines,
            allocations: &allocations,
            images: &images,
            hot: &hot,
        };
        let planned = plan_sweep(inputs);
        let unaged = unaged_candidates(inputs);
        if !unaged.is_empty() {
            tracing::warn!(
                names = ?unaged,
                "prefix-owned VMs have no determinable age, so the sweep can never collect them"
            );
        }
        tracing::info!(
            candidates = planned.len(),
            unaged = unaged.len(),
            hot_protected = hot
                .iter()
                .filter(|guest| guest.state.is_holding_machine())
                .count(),
            is_dry_run,
            ?inert_reason,
            "reaper sweep planned"
        );

        let (deleted, skipped) = if is_dry_run {
            (Vec::new(), Vec::new())
        } else {
            let outcome = self.reap_planned(&planned).await;
            self.ensure_tombstones_pruned(&allocations).await;
            outcome
        };
        // A dry run must see the same candidates a real run would, so the
        // prune is planned either way and only applied when asked.
        let plan = self.plan_pruned_records(&images, &machines).await;
        let pruned_records = if is_dry_run {
            Vec::new()
        } else {
            self.apply_pruned_records(&plan.prunable).await
        };
        let retired_images = self.sweep_warm_images(is_dry_run, &plan.claimed).await;

        let report = SweepReport {
            planned,
            deleted,
            skipped,
            unaged,
            pruned_records,
            retired_images,
            inert_reason,
            finished_at_unix: unix_time(),
        };
        // The machines the pass planned for, dry run or not: the size of the sweep.
        flanforge_trace_context::note_items(report.planned.len());
        tracing::info!(
            deleted = report.deleted.len(),
            skipped = report.skipped.len(),
            unaged = report.unaged.len(),
            pruned_records = report.pruned_records.len(),
            retired_images = report.retired_images.len(),
            "reaper sweep finished"
        );
        if !is_dry_run {
            *self.inner.last_sweep.lock().await = Some(report.clone());
            for name in &report.deleted {
                self.emit(
                    flanforge_store::Event::new(flanforge_store::EventKind::ReaperDeleted)
                        .with_payload(&serde_json::json!({"name": name})),
                )
                .await;
            }
            self.emit(
                flanforge_store::Event::new(flanforge_store::EventKind::ReaperSweep).with_payload(
                    &serde_json::json!({
                        "planned": report.planned.len(),
                        "deleted": report.deleted.len(),
                        "skipped": report.skipped.len(),
                        "unaged": report.unaged.len(),
                        "pruned_records": report.pruned_records.len(),
                        "retired_images": report.retired_images.len(),
                    }),
                ),
            )
            .await;
        }
        Ok(report)
    }

    #[must_use]
    pub async fn last_sweep(&self) -> Option<SweepReport> {
        self.inner.last_sweep.lock().await.clone()
    }

    pub(super) async fn regenerating_profiles(&self) -> BTreeSet<ProfileName> {
        self.allocation_snapshot()
            .await
            .into_iter()
            .filter(|allocation| {
                !allocation.state.is_terminal() && allocation.mode == AllocationMode::Regenerate
            })
            .map(|allocation| allocation.request.profile)
            .collect()
    }

    /// Deletes each planned candidate, answering the names deleted and those
    /// skipped; a failed deletion is logged and skipped, never fatal.
    async fn reap_planned(&self, planned: &[ReapCandidate]) -> (Vec<String>, Vec<String>) {
        let mut deleted = Vec::new();
        let mut skipped = Vec::new();
        for candidate in planned {
            match self.reap(candidate).await {
                Ok(true) => deleted.push(candidate.name.clone()),
                Ok(false) => skipped.push(candidate.name.clone()),
                Err(error) => {
                    tracing::warn!(name = %candidate.name, %error, "reaper deletion failed");
                    skipped.push(candidate.name.clone());
                }
            }
        }
        (deleted, skipped)
    }

    /// Lets the backend drop the cleanup evidence no record can retry. Every
    /// non-terminal allocation is in memory, so the snapshot names them all.
    async fn ensure_tombstones_pruned(&self, allocations: &[Allocation]) {
        let live = allocations
            .iter()
            .filter(|allocation| !allocation.state.is_terminal())
            .map(|allocation| allocation.id)
            .collect::<HashSet<_>>();
        match self.inner.worker.ensure_tombstones_pruned(&live).await {
            Ok(0) => {}
            Ok(pruned) => tracing::info!(pruned, "reaper sweep pruned cleanup tombstones"),
            Err(error) => tracing::warn!(%error, "cleanup tombstones were not pruned"),
        }
    }

    pub(crate) async fn allocation_snapshot(&self) -> Vec<Allocation> {
        self.inner
            .entries
            .lock()
            .await
            .values()
            .map(|entry| entry.allocation.clone())
            .collect()
    }
}

/// A backend that can age nothing at all leaves the planner nothing to work
/// with, so the pass is inert rather than clean.
fn inert_reason(machines: &[HostMachine]) -> Option<SweepInertReason> {
    (!machines.is_empty() && machines.iter().all(|machine| machine.age_seconds.is_none()))
        .then_some(SweepInertReason::AgeUndeterminable)
}

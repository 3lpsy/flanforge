use std::{
    collections::HashSet,
    path::Path,
    time::{Duration, SystemTime},
};

use flanforge_core::AllocationId;
use flanforge_identifiers::VmName;
use flanforge_libvirt_wire::OwnershipManifest;
use flanforge_manager::{CleanupBudget, ReapAuthorization, WorkerError};
use uuid::Uuid;

use crate::manifest::{
    ensure_reapable, find_by_domain, load, path, prune_tombstones, record_cleanup,
};

use super::{LibvirtWorker, cleanup::remove_authority_files};

impl LibvirtWorker {
    /// Destroys everything one ownership manifest claims, then retires that
    /// manifest's durable authority.
    ///
    /// The reaper and hot eviction share this: they differ only in the evidence
    /// that resolved the manifest, never in what deletion means. Ownership is
    /// re-checked here rather than trusted from the caller.
    pub(super) async fn ensure_reaped(
        &self,
        allocation_id: Uuid,
        name: &VmName,
        budget: CleanupBudget,
    ) -> Result<(), WorkerError> {
        let manifest = load_owned(&self.state_dir, allocation_id).await?;
        ensure_reapable(&manifest, allocation_id, name, &self.state_dir)?;
        let timeout = budget
            .at_least(Duration::from_secs(
                flanforge_config_model::LIBVIRT_MIN_CLEANUP_TIMEOUT_SECONDS,
            ))
            .timeout();
        self.actor.cleanup(manifest.clone(), timeout).await?;
        let state_dir = self.state_dir.clone();
        tokio::task::spawn_blocking(move || record_cleanup(&state_dir, &manifest))
            .await
            .map_err(|_| WorkerError::new("cleanup tombstone task failed"))??;
        remove_authority_files(&self.state_dir, allocation_id).await
    }

    /// Removes the directories finished allocations leave behind, so the orphan
    /// lookup above never walks a growing pile of them.
    pub(super) async fn prune_finished(
        &self,
        live: &HashSet<AllocationId>,
    ) -> Result<usize, WorkerError> {
        let state_dir = self.state_dir.clone();
        let live = live.iter().map(|id| id.into_uuid()).collect::<HashSet<_>>();
        tokio::task::spawn_blocking(move || prune_tombstones(&state_dir, &live, SystemTime::now()))
            .await
            .map_err(|_| WorkerError::new("tombstone prune task failed"))?
            .map_err(Into::into)
    }
}

/// The allocation a deletion may act on. A record names one directly; a
/// prefix-authorized orphan is resolved from the durable manifest that still
/// claims the domain, which is the ownership evidence a name cannot forge.
pub(super) async fn reapable_allocation(
    state_dir: &Path,
    authorization: &ReapAuthorization,
    name: &VmName,
) -> Result<uuid::Uuid, WorkerError> {
    match authorization {
        ReapAuthorization::Record(allocation_id) => Ok(allocation_id.into_uuid()),
        ReapAuthorization::Prefix => find_allocation(state_dir, name).await,
        ReapAuthorization::Staging(_) | ReapAuthorization::Image(_) => Err(WorkerError::new(
            "libvirt retires images on the sweep, never through a deletion",
        )),
    }
}

/// The allocation whose durable manifest still claims this domain. That
/// manifest is ownership evidence a name cannot forge, and it is the only way
/// to reach a machine whose own allocation record has aged out.
pub(super) async fn find_allocation(state_dir: &Path, name: &VmName) -> Result<Uuid, WorkerError> {
    let state_dir = state_dir.to_path_buf();
    let domain = name.as_str().to_owned();
    Ok(
        tokio::task::spawn_blocking(move || find_by_domain(&state_dir, &domain))
            .await
            .map_err(|_| WorkerError::new("ownership lookup task failed"))??,
    )
}

/// The ownership manifest one allocation wrote, which is the only authority
/// over the domain and volumes it claims.
pub(super) async fn load_owned(
    state_dir: &Path,
    allocation_id: Uuid,
) -> Result<OwnershipManifest, WorkerError> {
    let manifest_path = path(state_dir, allocation_id);
    tokio::task::spawn_blocking(move || load(&manifest_path))
        .await
        .map_err(|_| WorkerError::new("ownership load task failed"))?
        .map_err(Into::into)
}

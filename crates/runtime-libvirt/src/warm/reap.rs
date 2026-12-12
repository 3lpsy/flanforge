use flanforge_core::WarmImageRecord;
use flanforge_identifiers::ProfileName;
use flanforge_libvirt_wire::{PublishedWarm, VolumePointer};
use flanforge_manager::{RetiredImage, WarmImageReapOutcome, WorkerError};
use flanforge_wire::WarmImageReapMode;

use crate::worker::LibvirtWorker;

use super::{
    capture::unix_time,
    pointer,
    retire::{RETIREMENT_TIMEOUT, report},
};

impl LibvirtWorker {
    pub(crate) async fn reap_profile_warm(
        &self,
        record: &WarmImageRecord,
        mode: WarmImageReapMode,
    ) -> Result<WarmImageReapOutcome, WorkerError> {
        let _guard = self.pointer_guard().await;
        let Some(document) = self.load_pointer(&record.profile).await? else {
            return Ok(WarmImageReapOutcome {
                retired: Vec::new(),
                is_current_removed: true,
                is_empty: true,
            });
        };
        if document.logical_name() != record.warm_template.as_str()
            || document.generation() != record.generation
        {
            return Err(WorkerError::new(
                "warm image changed; refresh before retiring it",
            ));
        }
        let candidates = selected(&document, mode);
        let retired = self
            .retire_selected(&document, &record.profile, candidates)
            .await?;
        let remaining = self.load_pointer(&record.profile).await?;
        Ok(WarmImageReapOutcome {
            retired,
            is_current_removed: remaining
                .as_ref()
                .is_none_or(PublishedWarm::is_current_retired),
            is_empty: remaining.is_none(),
        })
    }

    /// Rotation has no age delay: the backing-reference proof decides eligibility.
    pub(crate) async fn ensure_profile_rotated(
        &self,
        profile: &ProfileName,
    ) -> Result<Vec<RetiredImage>, WorkerError> {
        let _guard = self.pointer_guard().await;
        let Some(document) = self.load_pointer(profile).await? else {
            return Ok(Vec::new());
        };
        self.retire_selected(&document, profile, document.superseded().to_vec())
            .await
    }

    async fn retire_selected(
        &self,
        document: &PublishedWarm,
        profile: &ProfileName,
        candidates: Vec<VolumePointer>,
    ) -> Result<Vec<RetiredImage>, WorkerError> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let state_dir = self.state_dir.clone();
        let documents = tokio::task::spawn_blocking(move || pointer::load_all(&state_dir))
            .await
            .map_err(|_| WorkerError::new("warm pointer load task failed"))??;
        let others = documents
            .into_iter()
            .filter(|other| other.profile() != document.profile())
            .collect::<Vec<_>>();
        let mut protected = self.protected_pointers(&others).await?;
        protected.extend(
            document
                .pointers()
                .into_iter()
                .filter(|pointer| {
                    !candidates
                        .iter()
                        .any(|candidate| candidate.is_same_volume(pointer))
                })
                .cloned(),
        );
        let deleted = self
            .actor
            .warm_retire(candidates.clone(), protected, RETIREMENT_TIMEOUT)
            .await?;
        self.ensure_pointer_updated(document, profile, &deleted)
            .await?;
        let now = unix_time();
        Ok(candidates
            .iter()
            .map(|pointer| {
                let is_deleted = deleted.iter().any(|key| key == pointer.volume_key());
                report(
                    profile,
                    pointer,
                    now,
                    is_deleted,
                    if is_deleted {
                        "proven unreferenced and deleted"
                    } else {
                        "pinned by a live or recoverable overlay"
                    },
                )
            })
            .collect())
    }
}

pub(super) fn selected(document: &PublishedWarm, mode: WarmImageReapMode) -> Vec<VolumePointer> {
    let mut pointers = document.pointers().into_iter().cloned().collect::<Vec<_>>();
    pointers.sort_by_key(|pointer| (pointer.produced_at_unix(), pointer.generation()));
    if mode == WarmImageReapMode::Oldest {
        pointers.truncate(1);
    }
    pointers
}

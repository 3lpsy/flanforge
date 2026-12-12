use flanforge_core::{RetentionOutcome, RetentionResult, WarmImageState};
use flanforge_manager::{AllocationReporter, WorkerError};

use super::{
    super::worker::FlanForgeWorker,
    authority::{FailedAuthority, failed_authority},
    request::{Names, RetentionRequest, Stopped, outcome},
};

impl FlanForgeWorker {
    /// Reconciles the physical live name and durable authority while the
    /// caller still excludes consumers and promotions for this profile.
    pub(super) async fn rollback(
        &self,
        request: &RetentionRequest<'_>,
        names: &Names,
        stopped: Stopped<'_>,
        reporter: &AllocationReporter,
    ) -> RetentionOutcome {
        let (phase, error, deadline) = (stopped.phase, stopped.error, stopped.deadline);
        self.drop_candidate(request, names, deadline).await;
        let is_live = !self.tart.is_absent_image(&names.warm).await;
        let restored = match failed_authority(phase, is_live) {
            FailedAuthority::Unchanged => {
                return outcome(
                    RetentionResult::Failed,
                    phase,
                    error.to_string(),
                    request.generation,
                );
            }
            FailedAuthority::CandidateLive => {
                return self
                    .finalize_live_candidate(request, names, stopped, reporter)
                    .await;
            }
            FailedAuthority::PreviousLive => Ok(()),
            FailedAuthority::LiveAbsent => {
                self.ensure_previous_restored(request, names, deadline)
                    .await
            }
        };
        match restored {
            Ok(()) => {
                self.persist_previous(request, names, stopped, reporter)
                    .await
            }
            Err(restore_error) => {
                tracing::error!(allocation_id = %request.allocation.id, %restore_error, "retention could not restore the previous generation; no warm image survives");
                outcome(
                    RetentionResult::Failed,
                    phase,
                    format!("{error}; restore failed: {restore_error}"),
                    request.generation,
                )
            }
        }
    }

    /// Publication can fail after the verified candidate acquired the live
    /// name. In that state the candidate, not `.previous`, is authoritative.
    async fn finalize_live_candidate(
        &self,
        request: &RetentionRequest<'_>,
        names: &Names,
        stopped: Stopped<'_>,
        reporter: &AllocationReporter,
    ) -> RetentionOutcome {
        match self
            .record(request, names, reporter, WarmImageState::Promoted)
            .await
        {
            Ok(()) => {
                tracing::warn!(allocation_id = %request.allocation.id, "retention finalized a candidate that reached the live name before publication failed");
                outcome(
                    RetentionResult::Promoted,
                    stopped.phase,
                    format!(
                        "warm image promoted; cleanup recovered after: {}",
                        stopped.error
                    ),
                    request.generation,
                )
            }
            Err(record_error) => {
                tracing::error!(allocation_id = %request.allocation.id, %record_error, "cannot persist the live candidate generation");
                outcome(
                    RetentionResult::Failed,
                    stopped.phase,
                    format!("{}; candidate record failed: {record_error}", stopped.error),
                    request.generation,
                )
            }
        }
    }

    async fn persist_previous(
        &self,
        request: &RetentionRequest<'_>,
        names: &Names,
        stopped: Stopped<'_>,
        reporter: &AllocationReporter,
    ) -> RetentionOutcome {
        let Some(previous) = request.previous.as_ref() else {
            if let Err(record_error) = reporter
                .ensure_warm_reverted(&request.allocation.request.profile, &names.warm, None)
                .await
            {
                return outcome(
                    RetentionResult::Failed,
                    stopped.phase,
                    format!(
                        "{}; authority cleanup failed: {record_error}",
                        stopped.error
                    ),
                    request.generation,
                );
            }
            return RetentionOutcome::new(
                RetentionResult::Failed,
                stopped.phase,
                stopped.error.to_string(),
                None,
            );
        };
        if let Err(record_error) = reporter
            .ensure_warm_reverted(
                &request.allocation.request.profile,
                &names.warm,
                Some(previous),
            )
            .await
        {
            return outcome(
                RetentionResult::Failed,
                stopped.phase,
                format!("{}; rollback record failed: {record_error}", stopped.error),
                request.generation,
            );
        }
        tracing::warn!(allocation_id = %request.allocation.id, generation = previous.generation, "retention rolled back to the previous generation");
        RetentionOutcome::new(
            RetentionResult::RolledBack,
            stopped.phase,
            stopped.error.to_string(),
            Some(previous.generation),
        )
    }

    pub(super) async fn drop_candidate(
        &self,
        request: &RetentionRequest<'_>,
        names: &Names,
        deadline: tokio::time::Instant,
    ) {
        let _ = within_rollback_budget(
            deadline,
            self.tart
                .delete_image(&names.staging, Some(request.profile), None),
        )
        .await;
    }

    /// Reports whether the previous generation is physically live again.
    /// Durable authority is reconciled by `rollback` before it reports success.
    #[cfg(test)]
    pub(super) async fn restore_outcome(
        &self,
        request: &RetentionRequest<'_>,
        names: &Names,
        stopped: Stopped<'_>,
    ) -> RetentionOutcome {
        let (phase, error, deadline) = (stopped.phase, stopped.error, stopped.deadline);
        if !self.tart.is_absent_image(&names.warm).await {
            return outcome(
                RetentionResult::RolledBack,
                phase,
                error.to_string(),
                request.generation,
            );
        }
        if self.tart.is_absent_image(&names.previous).await {
            return outcome(
                RetentionResult::Failed,
                phase,
                error.to_string(),
                request.generation,
            );
        }
        match self
            .ensure_previous_restored(request, names, deadline)
            .await
        {
            Ok(()) => {
                tracing::warn!(allocation_id = %request.allocation.id, "retention rolled back to the previous generation");
                outcome(
                    RetentionResult::RolledBack,
                    phase,
                    error.to_string(),
                    request.generation,
                )
            }
            Err(restore_error) => {
                tracing::error!(allocation_id = %request.allocation.id, %restore_error, "retention could not restore the previous generation; no warm image survives");
                outcome(
                    RetentionResult::Failed,
                    phase,
                    format!("{error}; restore failed: {restore_error}"),
                    request.generation,
                )
            }
        }
    }

    /// Restores only when the live name is actually gone: a clone onto a
    /// surviving image would fail, and a delete-then-clone would replace a good
    /// generation with an older one. One flat result, so an elapsed budget is a
    /// failed restore rather than a successful one.
    async fn ensure_previous_restored(
        &self,
        request: &RetentionRequest<'_>,
        names: &Names,
        deadline: tokio::time::Instant,
    ) -> Result<(), WorkerError> {
        if request.previous.is_none() {
            return Err(WorkerError::new(
                "no previous generation is authorized for restoration",
            ));
        }
        if !self.tart.is_absent_image(&names.warm).await {
            return Ok(());
        }
        within_rollback_budget(
            deadline,
            self.tart
                .clone_image(&names.previous, &names.warm, request.profile, None),
        )
        .await
    }
}

pub(super) async fn within_rollback_budget<T>(
    deadline: tokio::time::Instant,
    operation: impl Future<Output = Result<T, WorkerError>>,
) -> Result<T, WorkerError> {
    let expired = || WorkerError::new("retention rollback exceeded its budget");
    // timeout_at polls the operation first. A Tart command can spawn its child on that poll.
    if tokio::time::Instant::now() >= deadline {
        return Err(expired());
    }
    tokio::time::timeout_at(deadline, operation)
        .await
        .map_err(|_| expired())?
}

use flanforge_config_model::Profile;
use flanforge_core::Allocation;
use flanforge_forgejo::{BoundJob, JobBinding, JobDiagnosis, JobPoll};
use flanforge_manager::WorkerError;
use tokio_util::sync::CancellationToken;

use super::GuestJob;

const NOT_READY: &str = "authorized Forgejo job did not become ready";

/// The signed identity the allocation's job must carry, for binding and observation alike.
pub(crate) fn job_binding<'a>(allocation: &'a Allocation, profile: &'a Profile) -> JobBinding<'a> {
    JobBinding {
        label: allocation.runner_label.as_str(),
        job_name: allocation
            .request
            .job_name
            .as_deref()
            .unwrap_or(&profile.job_name),
        run_id: allocation.request.run_id,
    }
}

impl GuestJob {
    /// Polls for the one job this allocation is authorized to run.
    ///
    /// # Errors
    /// Returns an error when the dependent job is queued with a `runs-on` the
    /// search can never return, when the job does not appear before the
    /// deadline, or when the wait is cancelled. A timeout names the last
    /// observed reason so it is not confused with the others.
    pub async fn wait_for_job_handle(
        &self,
        allocation: &Allocation,
        profile: &Profile,
        cancellation: &CancellationToken,
        deadline: tokio::time::Instant,
    ) -> Result<BoundJob, WorkerError> {
        flanforge_trace_context::operation_cancellable(
            flanforge_trace_context::Operation::JobWait,
            || cancellation.is_cancelled(),
            async {
                let binding = job_binding(allocation, profile);
                // The borrow of `observed` ends with this block, so the timeout message
                // below can read what the wait last saw.
                let mut observed: Option<&'static str> = None;
                {
                    let poll = self.poll_for_job_handle(allocation, &binding, &mut observed);
                    tokio::select! {
                        () = cancellation.cancelled() => {
                            return Err(WorkerError::new("allocation was cancelled"));
                        }
                        outcome = tokio::time::timeout_at(deadline, poll) => {
                            if let Ok(result) = outcome {
                                return result;
                            }
                        }
                    }
                }
                Err(WorkerError::new(observed.map_or_else(
                    || NOT_READY.to_owned(),
                    |reason| format!("{NOT_READY}: {reason}"),
                )))
            },
        )
        .await
    }

    /// Fails the wait only on a diagnosis no further polling can change.
    async fn poll_for_job_handle(
        &self,
        allocation: &Allocation,
        binding: &JobBinding<'_>,
        observed: &mut Option<&'static str>,
    ) -> Result<BoundJob, WorkerError> {
        loop {
            match self
                .forgejo_client()
                .poll_job(&allocation.request.repository, binding)
                .await
            {
                Ok(JobPoll::Bound(job)) => return Ok(job),
                Ok(JobPoll::Waiting(diagnosis)) => {
                    tracing::trace!(allocation_id = %allocation.id, run_id = allocation.request.run_id, run_attempt = allocation.request.run_attempt, "authorized Forgejo job is not waiting yet");
                    *observed = Some(diagnosis.reason());
                    match diagnosis {
                        JobDiagnosis::RunsOnMismatch(runs_on) => {
                            return Err(runs_on_mismatch(allocation, binding, &runs_on));
                        }
                        JobDiagnosis::Finished => {
                            tracing::info!(allocation_id = %allocation.id, job_name = binding.job_name, "the dependent Forgejo job ended before it was dispatched; releasing the allocation");
                            return Err(WorkerError::new(format!(
                                "dependent Forgejo job \"{}\" ended before it was dispatched to the allocation label",
                                binding.job_name
                            )));
                        }
                        JobDiagnosis::Pending
                        | JobDiagnosis::Unattributed
                        | JobDiagnosis::Ambiguous => {}
                    }
                }
                Err(error) if error.is_retryable() => {
                    tracing::debug!(allocation_id = %allocation.id, %error, "Forgejo unavailable while polling for job");
                }
                Err(error) => return Err(WorkerError::new(error.to_string())),
            }
            tokio::time::sleep(self.poll()).await;
        }
    }
}

fn runs_on_mismatch(
    allocation: &Allocation,
    binding: &JobBinding<'_>,
    runs_on: &[String],
) -> WorkerError {
    tracing::warn!(allocation_id = %allocation.id, reason = "runs_on", labels = runs_on.len(), "dependent Forgejo job can never match the allocation label");
    WorkerError::new(format!(
        "dependent Forgejo job \"{}\" is queued with runs-on [{}]; the allocation label must be its only entry (expected [\"{}\"])",
        binding.job_name,
        runs_on.join(", "),
        binding.label,
    ))
}

use flanforge_config_model::Profile;
use flanforge_core::Allocation;
use tokio_util::sync::CancellationToken;

use flanforge_forgejo::JobState;
use flanforge_manager::{AllocationReporter, WorkerError};

use super::SupervisionWindow;
use crate::{
    channel::{GuestExit, GuestProcess},
    guest::RunnerLog,
    job::{GuestJob, StartedRunner, job_binding, report_unused_runner},
};

impl GuestJob {
    /// # Errors
    /// Returns an error when the guest runner overruns a supervision deadline,
    /// exits without completing a job, or the supervision is cancelled.
    pub async fn supervise(
        &self,
        started: StartedRunner,
        allocation: &Allocation,
        profile: &Profile,
        reporter: &AllocationReporter,
        cancellation: &CancellationToken,
    ) -> Result<(), WorkerError> {
        flanforge_trace_context::operation_cancellable(flanforge_trace_context::Operation::JobRun, || cancellation.is_cancelled(), async {
        let StartedRunner {
            mut process,
            job,
            idle_deadline,
            log,
        } = started;
        let binding = job_binding(allocation, profile);
        let mut window = SupervisionWindow::new(profile, idle_deadline);
        // A runner that fails before its job was ever seen running never took it.
        let supervised: Result<(), WorkerError> = async {
            loop {
                if cancellation.is_cancelled() {
                    process.ensure_stopped().await;
                    tracing::warn!(allocation_id = %allocation.id, "guest runner cancelled");
                    return Err(WorkerError::new("allocation was cancelled"));
                }
                if let Some(exit) = process.try_exit().await? {
                    return exit_verdict(&window, exit, allocation, log.as_ref()).await;
                }
                // Shutdown charges cancellation latency to its grace, so neither
                // the Forgejo call nor the poll interval may outlive the token.
                let observed = tokio::select! {
                    () = cancellation.cancelled() => continue,
                    observed = self.forgejo_client().job_state(
                        &allocation.request.repository,
                        &binding,
                        &job,
                    ) => observed,
                };
                match observed {
                    Ok(job_state) => {
                        window.observed();
                        for state in window.advance(job_state) {
                            reporter
                                .transition(*state)
                                .await
                                .map_err(|error| WorkerError::new(error.to_string()))?;
                            tracing::info!(allocation_id = %allocation.id, ?job_state, ?state, "bound Forgejo job advanced the allocation");
                        }
                        // No later poll can say more about a finished job, so only
                        // the runner's own shutdown decides the allocation from here.
                        if matches!(job_state, JobState::Finished { .. }) {
                            tracing::info!(allocation_id = %allocation.id, observed_job = window.is_running(), "bound Forgejo job finished");
                            return self
                                .ensure_released_runner_exits(
                                    &mut process,
                                    &window,
                                    allocation,
                                    cancellation,
                                    log.as_ref(),
                                )
                                .await;
                        }
                    }
                    // A listing that cannot be read, a vanished run included, is
                    // never evidence that the job finished.
                    Err(error) => {
                        let observation_failures = window.unobserved(error);
                        tracing::warn!(allocation_id = %allocation.id, %error, observation_failures, "cannot observe the bound Forgejo job");
                    }
                }
                if let Some(message) = window.overrun(tokio::time::Instant::now()) {
                    process.ensure_stopped().await;
                    tracing::warn!(allocation_id = %allocation.id, message, "guest runner supervision ended");
                    return Err(WorkerError::new(message));
                }
                tokio::select! {
                    () = cancellation.cancelled() => {}
                    () = tokio::time::sleep(self.poll()) => {}
                }
            }
        }
        .await;
        if supervised.is_err() && !window.is_running() {
            report_unused_runner(allocation);
        }
        supervised

        }).await
    }

    /// Waits out a runner whose job Forgejo reports finished. The job is over
    /// from Forgejo's side, so only the runner's shutdown is still owed time.
    async fn ensure_released_runner_exits(
        &self,
        process: &mut Box<dyn GuestProcess>,
        window: &SupervisionWindow,
        allocation: &Allocation,
        cancellation: &CancellationToken,
        log: Option<&RunnerLog>,
    ) -> Result<(), WorkerError> {
        let deadline = window.released_deadline(tokio::time::Instant::now());
        loop {
            // This window is short and every iteration decides whether the
            // allocation fails, so a rate-limited channel is asked to probe now
            // rather than on its own schedule.
            process.probe_now();
            if cancellation.is_cancelled() {
                process.ensure_stopped().await;
                tracing::warn!(allocation_id = %allocation.id, "guest runner cancelled");
                return Err(WorkerError::new("allocation was cancelled"));
            }
            if let Some(exit) = process.try_exit().await? {
                return exit_verdict(window, exit, allocation, log).await;
            }
            if tokio::time::Instant::now() >= deadline {
                process.ensure_stopped().await;
                tracing::warn!(allocation_id = %allocation.id, "guest runner did not shut down before its released-runner deadline");
                return Err(WorkerError::new(
                    "guest runner did not exit after its Forgejo job finished",
                ));
            }
            tokio::select! {
                () = cancellation.cancelled() => {}
                () = tokio::time::sleep(self.poll()) => {}
            }
        }
    }
}

/// Judges one exit. An unsuccessful runner leaves its output behind, so it is
/// read and removed either way, but only a runner that never reached a job has
/// it named in the error: after that, what it wrote belongs to the job.
async fn exit_verdict(
    window: &SupervisionWindow,
    exit: GuestExit,
    allocation: &Allocation,
    log: Option<&RunnerLog>,
) -> Result<(), WorkerError> {
    let verdict = window.ensure_exit_is_a_verdict(exit, allocation);
    let Some(log) = log.filter(|_| exit.is_verdict() && !exit.is_success()) else {
        return verdict;
    };
    match (verdict, log.take_tail().await) {
        (Err(error), Some(tail)) => Err(WorkerError::new(format!("{error}: {tail}"))),
        (verdict, _) => verdict,
    }
}

use std::time::Duration;

use flanforge_config_model::Profile;
use flanforge_core::{Allocation, AllocationState};
use flanforge_forgejo::RunnerCredentials;
use flanforge_manager::{AllocationReporter, WorkerError};
use tokio_util::sync::CancellationToken;

use super::{
    GuestJob, RunnerDelivery, StartedRunner, registration::runner_name, report_unused_runner,
};
use crate::{
    guest::{GuestSession, RunnerSpawn},
    supervisor::RELEASED_RUNNER_GRACE,
};

impl GuestJob {
    /// Registers, prepares, and starts the one-job runner in a ready guest.
    ///
    /// # Errors
    ///
    /// Returns an error when registration, delivery, authorization, or startup fails.
    pub async fn start_runner(
        &self,
        allocation: &mut Allocation,
        profile: &Profile,
        reporter: &AllocationReporter,
        cancellation: &CancellationToken,
        session: &GuestSession,
    ) -> Result<StartedRunner, WorkerError> {
        self.ensure_session(session)?;
        let deadline =
            tokio::time::Instant::now() + Duration::from_secs(profile.boot_timeout_seconds);
        if profile.nested_virtualization {
            Self::phase(
                cancellation,
                deadline,
                "nested CPU verification exceeded its timeout",
                self.guest().run_session_script(
                    session,
                    "grep -Eq '(^|[[:space:]])(vmx|svm)([[:space:]]|$)' /proc/cpuinfo",
                ),
            )
            .await
            .map_err(|error| {
                WorkerError::new(format!(
                    "nested virtualization is unavailable in the guest: {error}"
                ))
            })?;
        }
        // Checked before a runner exists, so a guest without a route to Forgejo
        // fails while the allocation is still registering and leaves none behind.
        let server_url = self.forgejo_client().server_url();
        Self::phase(
            cancellation,
            deadline,
            "guest Forgejo reachability check exceeded its timeout",
            self.guest().ensure_forgejo_reachable(session, &server_url),
        )
        .await?;
        let credentials = self
            .register(allocation, reporter, cancellation, deadline)
            .await?;
        let allocation = &*allocation;
        // From here the runner is registered, so any failure leaves it unused.
        let started: Result<StartedRunner, WorkerError> = async {
            Self::phase(
                cancellation,
                deadline,
                "guest runner preparation exceeded its timeout",
                async {
                    match self.delivery() {
                        RunnerDelivery::HostCopy(source) => {
                            self.guest().stage_runner(session, source).await
                        }
                        RunnerDelivery::Image => {
                            self.guest().ensure_runner_available(session).await
                        }
                    }
                },
            )
            .await?;
            reporter
                .transition(AllocationState::WaitingForJob)
                .await
                .map_err(|error| WorkerError::new(error.to_string()))?;
            // One idle budget covers waiting for the job and waiting for the runner
            // to take it, so a never-worked allocation costs one idle TTL, not two.
            let idle_deadline =
                tokio::time::Instant::now() + Duration::from_secs(profile.idle_timeout_seconds);
            let job = self
                .wait_for_job_handle(allocation, profile, cancellation, idle_deadline)
                .await?;
            tracing::info!(allocation_id = %allocation.id, "authorized Forgejo job is ready");
            let spawn_deadline =
                tokio::time::Instant::now() + Duration::from_secs(profile.cleanup_timeout_seconds);
            let request = RunnerSpawn {
                server_url: server_url.as_str(),
                credentials: &credentials,
                label: allocation.runner_label.as_str(),
                handle: &job.handle,
                allocation_id: allocation.id.into_uuid(),
                lifetime: guest_lifetime(profile),
            };
            let process = Self::phase(
                cancellation,
                spawn_deadline,
                "guest runner start exceeded its timeout",
                self.guest().spawn_session_runner(session, &request),
            )
            .await?;
            let log = Some(self.guest().runner_log(session, &request));
            Ok(StartedRunner {
                process,
                job,
                idle_deadline,
                log,
            })
        }
        .await;
        started.inspect_err(|_| report_unused_runner(allocation))
    }

    /// Registers one ephemeral runner and records it on the allocation before
    /// anything in the guest can depend on it.
    async fn register(
        &self,
        allocation: &mut Allocation,
        reporter: &AllocationReporter,
        cancellation: &CancellationToken,
        deadline: tokio::time::Instant,
    ) -> Result<RunnerCredentials, WorkerError> {
        tracing::info!(allocation_id = %allocation.id, "registering ephemeral Forgejo runner");
        let credentials = Self::phase(
            cancellation,
            deadline,
            "runner registration exceeded its timeout",
            self.registration().register(allocation),
        )
        .await?;
        if let Err(error) = reporter.set_runner_id(credentials.id).await {
            // Its credentials never leave the daemon, so it stays offline until Forgejo removes it.
            tracing::warn!(allocation_id = %allocation.id, runner = %runner_name(allocation), %error, "cannot record the registered Forgejo runner; Forgejo's offline-runner cleanup removes it");
            return Err(WorkerError::new(error.to_string()));
        }
        allocation.set_runner_id(credentials.id);
        Ok(credentials)
    }
}

/// The guest-side backstop for a daemon that never comes back. It covers the
/// pickup wait, the job budget and a released runner's grace, so a guest never
/// ends a job the daemon is still legitimately supervising.
fn guest_lifetime(profile: &Profile) -> Duration {
    Duration::from_secs(profile.idle_timeout_seconds)
        .saturating_add(Duration::from_secs(profile.job_timeout_seconds))
        .saturating_add(RELEASED_RUNNER_GRACE)
}

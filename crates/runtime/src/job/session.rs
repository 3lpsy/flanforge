use std::{future::Future, time::Duration};

use flanforge_manager::WorkerError;
use tokio_util::sync::CancellationToken;

use super::GuestJob;
use crate::{channel::GuestChannel, guest::GuestSession};

impl GuestJob {
    /// Waits for the guest control channel using the backend's required trust.
    ///
    /// # Errors
    ///
    /// Returns an error for a mismatched trust strategy or an unavailable guest.
    pub async fn ensure_ready(
        &self,
        session: &GuestSession,
        timeout: Duration,
    ) -> Result<(), WorkerError> {
        self.ensure_channel_ready(session, timeout).await?;
        self.ensure_tailscale_ready(session).await
    }

    /// Waits until the channel can carry commands. Reachability only: whether
    /// first-boot provisioning finished is a property of the image, so its gate
    /// belongs to the backend that baked it.
    ///
    /// # Errors
    ///
    /// Returns an error for a mismatched trust strategy or an unavailable guest.
    pub async fn ensure_channel_ready(
        &self,
        session: &GuestSession,
        timeout: Duration,
    ) -> Result<(), WorkerError> {
        self.ensure_session(session)?;
        self.guest.wait_session_ready(session, timeout).await
    }

    /// Joins the tailnet, when the operator configured one.
    ///
    /// # Errors
    ///
    /// Returns an error for a mismatched trust strategy, or when the join fails.
    pub async fn ensure_tailscale_ready(&self, session: &GuestSession) -> Result<(), WorkerError> {
        self.ensure_session(session)?;
        self.guest
            .ensure_tailscale_connected(session)
            .await
            .map_err(|error| WorkerError::guest_bootstrap(error.to_string()))
    }

    /// The channel this job drives its guest over, for a backend step that has
    /// to run one command over whichever channel is bound.
    #[must_use]
    pub fn channel(&self) -> &dyn GuestChannel {
        self.guest.channel()
    }

    /// # Errors
    /// Returns an error when the phase is cancelled, or when it does not
    /// finish before the deadline.
    pub async fn phase<T, F>(
        cancellation: &CancellationToken,
        deadline: tokio::time::Instant,
        timeout_message: &'static str,
        future: F,
    ) -> Result<T, WorkerError>
    where
        F: Future<Output = Result<T, WorkerError>>,
    {
        tokio::select! {
            () = cancellation.cancelled() => Err(WorkerError::new("allocation was cancelled")),
            result = tokio::time::timeout_at(deadline, future) => {
                result.map_err(|_| WorkerError::new(timeout_message))?
            }
        }
    }

    /// Executes a fixed, backend-owned script over one pinned session, so an
    /// allocation-pinned guest keeps its host-key policy.
    ///
    /// # Errors
    ///
    /// Returns an error for a mismatched trust strategy, or when the script is
    /// invalid or does not complete.
    pub async fn run_session_script(
        &self,
        session: &GuestSession,
        script: &str,
    ) -> Result<(), WorkerError> {
        self.ensure_session(session)?;
        self.guest.run_session_script(session, script).await
    }

    /// Runs one daemon-owned script as the privileged automation account.
    ///
    /// # Errors
    ///
    /// Returns an error for a mismatched trust strategy, when the channel has
    /// no privileged path, or when the script does not complete.
    pub async fn run_privileged_session_script(
        &self,
        session: &GuestSession,
        script: &str,
    ) -> Result<(), WorkerError> {
        self.ensure_session(session)?;
        self.guest
            .run_privileged_session_script(session, script)
            .await
    }
}

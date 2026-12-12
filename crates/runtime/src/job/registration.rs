use flanforge_core::Allocation;
use flanforge_forgejo::{ForgejoClient, ForgejoError, RunnerCredentials};
use flanforge_manager::WorkerError;

/// The Forgejo half of one allocation's runner. It needs no guest channel, so a
/// worker can own it before any guest exists and keep using it through cleanup.
#[derive(Clone, Debug)]
pub struct RunnerRegistration {
    forgejo: ForgejoClient,
}

impl RunnerRegistration {
    #[must_use]
    pub const fn new(forgejo: ForgejoClient) -> Self {
        Self { forgejo }
    }

    /// Admits an allocation only when its repository has a registration token,
    /// so a missing one fails before any clone or boot.
    ///
    /// # Errors
    ///
    /// Returns an error when the tokens file is unreadable or has no entry for
    /// the allocation's repository.
    pub async fn ensure_repository_served(
        &self,
        allocation: &Allocation,
    ) -> Result<(), WorkerError> {
        match self
            .forgejo
            .is_repository_served(&allocation.request.repository)
            .await
        {
            Ok(true) => Ok(()),
            Ok(false) => Err(ForgejoError::MissingRegistrationToken),
            Err(error) => Err(error),
        }
        .map_err(|error| WorkerError::new(error.to_string()))
    }

    /// Registers the allocation's ephemeral runner under its bare label. Only
    /// the returned runner credentials ever reach the guest.
    ///
    /// # Errors
    ///
    /// Returns an error when Forgejo is unsupported, the repository has no
    /// registration token, or Forgejo refuses the registration.
    pub async fn register(
        &self,
        allocation: &Allocation,
    ) -> Result<RunnerCredentials, WorkerError> {
        flanforge_trace_context::operation_result(
            flanforge_trace_context::Operation::RunnerRegistration,
            async {
                self.forgejo
                    .register_ephemeral_runner(
                        &allocation.request.repository,
                        &runner_name(allocation),
                        allocation.runner_label.as_str(),
                    )
                    .await
                    .map_err(|error| WorkerError::new(error.to_string()))
            },
        )
        .await
    }

    pub(crate) const fn client(&self) -> &ForgejoClient {
        &self.forgejo
    }
}

/// The deterministic runner name Forgejo lists for one allocation.
pub(crate) fn runner_name(allocation: &Allocation) -> String {
    format!("flanforged-{}", allocation.id)
}

/// Names a registered runner that never took a job. The daemon deletes no
/// runner; Forgejo's offline-runner cleanup removes it.
pub(crate) fn report_unused_runner(allocation: &Allocation) {
    tracing::info!(allocation_id = %allocation.id, runner = %runner_name(allocation), "Forgejo runner never took a job; Forgejo's offline-runner cleanup removes it");
}

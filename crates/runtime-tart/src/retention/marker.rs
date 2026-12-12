use flanforge_manager::WorkerError;
use flanforge_runtime::{GuestSession, retention_marker_script};

use super::super::worker::FlanForgeWorker;

impl FlanForgeWorker {
    /// Over the job's own pinned session, so the marker is read from the guest
    /// that ran the job and no other.
    pub(crate) async fn ensure_retention_marker(
        &self,
        session: &GuestSession,
    ) -> Result<(), WorkerError> {
        let result = self
            .job
            .run_session_script(session, &retention_marker_script())
            .await;
        match result {
            Ok(()) => {
                tracing::info!("workflow completion marker verified");
                Ok(())
            }
            Err(error) => {
                tracing::warn!(%error, "workflow completion marker did not verify");
                Err(WorkerError::new(format!(
                    "workflow completion marker did not verify: {error}"
                )))
            }
        }
    }
}

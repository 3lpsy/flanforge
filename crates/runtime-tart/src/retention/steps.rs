use flanforge_core::{Allocation, WarmImageRecord, WarmImageState};
use flanforge_identifiers::VmName;
use tokio::process::Child;

use flanforge_manager::{AllocationReporter, WorkerError};

use super::{
    super::worker::FlanForgeWorker,
    request::{Names, RetentionRequest, unix_time},
};

impl FlanForgeWorker {
    /// Replaces the implicit kill-on-drop with an ordered stop, so the staged
    /// image is captured from a flushed disk.
    pub(super) async fn stop_guest(
        &self,
        allocation: &Allocation,
        vm: &mut Child,
        deadline: tokio::time::Instant,
    ) -> Result<(), WorkerError> {
        self.tart
            .ensure_stopped(allocation, deadline - tokio::time::Instant::now())
            .await?;
        let _ = tokio::time::timeout_at(deadline, vm.wait()).await;
        Ok(())
    }

    pub(super) async fn ensure_staged(&self, staging: &VmName) -> Result<(), WorkerError> {
        if self.tart.is_stopped_image(staging).await {
            Ok(())
        } else {
            Err(WorkerError::new(
                "staged warm image is missing or not stopped",
            ))
        }
    }

    /// Retires the live image before publishing, so a full disk fails while the
    /// current generation is still intact.
    pub(super) async fn retire(
        &self,
        request: &RetentionRequest<'_>,
        names: &Names,
    ) -> Result<(), WorkerError> {
        if !self
            .tart
            .retire_image(&names.previous, Some(request.profile), None)
            .await?
        {
            return Err(WorkerError::new("previous warm image is in use"));
        }
        if !self.tart.is_absent_image(&names.warm).await {
            self.tart
                .clone_image(&names.warm, &names.previous, request.profile, None)
                .await?;
            if !self
                .tart
                .retire_image(&names.warm, Some(request.profile), None)
                .await?
            {
                return Err(WorkerError::new("current warm image is in use"));
            }
        }
        Ok(())
    }

    pub(super) async fn publish(
        &self,
        request: &RetentionRequest<'_>,
        names: &Names,
    ) -> Result<(), WorkerError> {
        self.tart
            .clone_image(&names.staging, &names.warm, request.profile, None)
            .await?;
        self.tart
            .delete_image(&names.staging, Some(request.profile), None)
            .await
    }

    pub(super) async fn record(
        &self,
        request: &RetentionRequest<'_>,
        names: &Names,
        reporter: &AllocationReporter,
        state: WarmImageState,
    ) -> Result<(), WorkerError> {
        reporter
            .record_warm_image(WarmImageRecord {
                profile: request.allocation.request.profile.clone(),
                warm_template: names.warm.clone(),
                generation: request.generation,
                base_fingerprint: request.base_fingerprint.clone(),
                produced_by: request.allocation.id,
                produced_at_unix: unix_time(),
                state,
                previous: request.previous.clone(),
            })
            .await
            .map_err(|error| WorkerError::new(error.to_string()))
    }
}

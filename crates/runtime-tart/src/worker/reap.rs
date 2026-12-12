use flanforge_config_model::Profile;
use flanforge_core::WarmImageRecord;
use flanforge_manager::{
    ReapAuthorization, ReapRequest, RetiredImage, WarmImageReapOutcome, WorkerError,
};
use flanforge_wire::WarmImageReapMode;

use super::FlanForgeWorker;

impl FlanForgeWorker {
    /// Deletes a machine the reaper authorized, and a clone's host key with it.
    pub(super) async fn reap_vm(&self, request: ReapRequest<'_>) -> Result<(), WorkerError> {
        // A removed profile leaves the record as the only authority, so live
        // configuration is refused here rather than through it.
        if request.reserved.contains(request.name.as_str()) {
            return Err(WorkerError::new(
                "refusing to delete a name live configuration claims",
            ));
        }
        match request.authorization {
            // A record names the clone, and so does the configured prefix on
            // its own: `delete_owned` refuses anything outside that boundary.
            ReapAuthorization::Record(_) | ReapAuthorization::Prefix => {
                // A wedged `tart` child would otherwise stall the reaper for
                // good; the budget is the same clock every teardown reads.
                tokio::time::timeout(
                    request.budget.timeout(),
                    self.tart.delete_owned(request.name),
                )
                .await
                .map_err(|_| WorkerError::new("Tart reap deletion exceeded its budget"))??;
                self.forget_host_key(request.name).await;
                Ok(())
            }
            ReapAuthorization::Staging(_) | ReapAuthorization::Image(_) => {
                if request.profile.is_none() && request.record.is_none() {
                    return Err(WorkerError::new(
                        "image deletion needs a profile or a record that claims the name",
                    ));
                }
                tokio::time::timeout(
                    request.budget.timeout(),
                    self.tart
                        .delete_image(request.name, request.profile, request.record),
                )
                .await
                .map_err(|_| WorkerError::new("Tart image deletion exceeded its budget"))?
            }
        }
    }

    pub(super) async fn reap_warm_images(
        &self,
        record: &WarmImageRecord,
        profile: Option<&Profile>,
        mode: WarmImageReapMode,
    ) -> Result<WarmImageReapOutcome, WorkerError> {
        let _guard = self.lock_profile_image(&record.profile).await;
        let previous = record
            .previous_name()
            .map_err(|error| WorkerError::new(error.to_string()))?;
        let mut machines = self.tart.list().await?;
        let mut candidates = Vec::new();
        if machines
            .iter()
            .any(|machine| machine.name == previous.as_str())
        {
            let generation = record
                .previous
                .as_ref()
                .map_or(record.generation.saturating_sub(1), |previous| {
                    previous.generation
                });
            candidates.push((previous.clone(), generation));
        }
        if candidates.is_empty() || mode == WarmImageReapMode::All {
            candidates.push((record.warm_template.clone(), record.generation));
        }
        let mut retired = Vec::new();
        for (name, _) in &candidates {
            self.tart
                .ensure_image_writable(name, profile, Some(record))?;
        }
        for (name, generation) in candidates {
            let age_seconds = self
                .tart
                .machine_age_seconds(name.as_str())
                .await
                .unwrap_or(0);
            let (is_deleted, reason) =
                match self.tart.retire_image(&name, profile, Some(record)).await {
                    Ok(true) => (true, "unused warm image removed".into()),
                    Ok(false) => (false, "warm image is in use".into()),
                    Err(error) => (false, error.to_string()),
                };
            if is_deleted {
                machines.retain(|machine| machine.name != name.as_str());
            }
            retired.push(RetiredImage {
                profile: record.profile.clone(),
                generation,
                age_seconds,
                is_deleted,
                reason,
            });
        }
        let is_current_removed = !machines
            .iter()
            .any(|machine| machine.name == record.warm_template.as_str());
        let is_empty = is_current_removed
            && !machines
                .iter()
                .any(|machine| machine.name == previous.as_str());
        Ok(WarmImageReapOutcome {
            retired,
            is_current_removed,
            is_empty,
        })
    }
}

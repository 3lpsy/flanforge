use flanforge_config_model::Profile;
use flanforge_core::WarmImageRecord;
use flanforge_identifiers::VmName;
use flanforge_manager::WorkerError;

use super::TartClient;

impl TartClient {
    /// Checks retained names before promotion writes staging authority.
    pub(crate) async fn ensure_retention_idle(
        &self,
        warm: &VmName,
        previous: &VmName,
    ) -> Result<(), WorkerError> {
        if self.list().await?.iter().any(|machine| {
            (machine.name == warm.as_str() || machine.name == previous.as_str())
                && !machine.is_stopped()
        }) {
            return Err(WorkerError::new("retained warm image is in use"));
        }
        Ok(())
    }

    /// Requires the profile image guard; running images are never stopped for retirement.
    pub(crate) async fn retire_image(
        &self,
        name: &VmName,
        profile: Option<&Profile>,
        record: Option<&WarmImageRecord>,
    ) -> Result<bool, WorkerError> {
        self.ensure_image_writable(name, profile, record)?;
        let machines = self.list().await?;
        let Some(machine) = machines
            .iter()
            .find(|machine| machine.name == name.as_str())
        else {
            return Ok(true);
        };
        if !machine.is_stopped() {
            return Ok(false);
        }
        self.run_checked(&["delete", name.as_str()]).await?;
        Ok(true)
    }
}

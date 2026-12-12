use flanforge_identifiers::VmName;
use flanforge_manager::WorkerError;
use flanforge_runtime::GuestSession;

use super::FlanForgeWorker;

impl FlanForgeWorker {
    /// The `--dir` share for a machine about to boot, with its key freshly
    /// generated, or none when the operator turned verification off.
    pub(super) async fn host_key_share(
        &self,
        name: &VmName,
    ) -> Result<Option<String>, WorkerError> {
        if !self.is_host_key_verified {
            return Ok(None);
        }
        self.host_keys
            .ensure_created(name)
            .await?
            .dir_argument()
            .map(Some)
    }

    /// A session that accepts only the key this daemon generated for the
    /// machine. Without a pin it fails closed; the template's key never stands in.
    pub(crate) fn guest_session(
        &self,
        name: &VmName,
        address: &str,
    ) -> Result<GuestSession, WorkerError> {
        if !self.is_host_key_verified {
            return GuestSession::configured(address);
        }
        let key = self.host_keys.machine(name);
        if !key.is_pinned() {
            return Err(WorkerError::new(
                "the guest has no pinned host key, so it is not trusted",
            ));
        }
        key.session(address)
    }

    /// Drops a machine's key with the machine. A failure only leaves a stale
    /// directory, which startup clears, so it is logged rather than raised.
    pub(super) async fn forget_host_key(&self, name: &VmName) {
        if let Err(error) = self.host_keys.ensure_removed(name).await {
            tracing::warn!(vm_name = %name, %error, "a removed guest's host key was left behind");
        }
    }
}

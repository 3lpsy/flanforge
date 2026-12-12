use flanforge_config_model::RuntimeBackendKind;
use flanforge_wire::DaemonView;

use crate::WebuiServices;

/// The running version and backend.
#[must_use]
pub fn get(services: &WebuiServices) -> DaemonView {
    let backend = match services.config.current().runtime.backend_kind() {
        RuntimeBackendKind::Tart => "tart",
        RuntimeBackendKind::Libvirt => "libvirt",
    };
    DaemonView {
        version: services.version.clone(),
        backend: backend.to_owned(),
    }
}

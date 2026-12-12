use crate::{error::ConfigLoadError, overlay};

/// Rejects transient typed overrides before native service installation.
///
/// # Errors
/// Returns an error when any ambient `FLANFORGE__` override is present.
pub fn ensure_no_ambient_service_overrides() -> Result<(), ConfigLoadError> {
    let overrides = overlay::process_environment_overrides()?;
    ensure_service_overrides_are_durable(&overrides)
}

pub(crate) fn ensure_service_overrides_are_durable(
    overrides: &[(String, String)],
) -> Result<(), ConfigLoadError> {
    if overrides.is_empty() {
        Ok(())
    } else {
        Err(ConfigLoadError::AmbientServiceOverrides)
    }
}

use flanforge_config_model::{Config, Profile};
use flanforge_core::AllocationRequest;
use flanforge_identifiers::VmName;

use super::ManagerError;

/// Owned, because the configuration behind it can be replaced.
pub(crate) fn profile(
    config: &Config,
    request: &AllocationRequest,
) -> Result<Profile, ManagerError> {
    let profile = config
        .profiles
        .get(&request.profile)
        .cloned()
        .ok_or_else(|| ManagerError::UnknownProfile(request.profile.to_string()))?;
    profile
        .ensure_capabilities_allowed(config)
        .map_err(|reason| ManagerError::Worker(super::WorkerError::new(reason)))?;
    Ok(profile)
}

/// Multi-job profiles need distinct machines even within the same run attempt.
pub(crate) fn vm_name(
    config: &Config,
    request: &AllocationRequest,
    profile: &Profile,
) -> Result<VmName, ManagerError> {
    if !profile.allowed_job_names.is_empty() {
        return VmName::new(format!(
            "{}{}-{}",
            config.runtime.vm_prefix,
            request.profile,
            uuid::Uuid::new_v4().simple()
        ))
        .map_err(|error| ManagerError::InvalidVmName(error.to_string()));
    }
    VmName::new(format!(
        "{}{}-{}-{}",
        config.runtime.vm_prefix, request.profile, request.run_id, request.run_attempt
    ))
    .map_err(|error| ManagerError::InvalidVmName(error.to_string()))
}

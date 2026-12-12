use super::{Config, ConfigError, RuntimeBackendConfig, validate::ensure_range};

/// The budget is whole, bounded, and able to admit every profile.
pub(super) fn ensure_host_budget_valid(config: &Config) -> Result<(), ConfigError> {
    let runtime = &config.runtime;
    let is_libvirt = matches!(&runtime.backend, RuntimeBackendConfig::Libvirt(_));
    if runtime.host_cpu_count.is_none()
        && runtime.host_memory_mb.is_none()
        && runtime.host_storage_mb.is_none()
        && !is_libvirt
    {
        return Ok(());
    }
    if runtime.host_cpu_count.is_some() != runtime.host_memory_mb.is_some() {
        return Err(ConfigError::OutOfRange {
            field: if runtime.host_cpu_count.is_some() {
                "runtime.host_cpu_count"
            } else {
                "runtime.host_memory_mb"
            },
        });
    }
    let Some(cpu_count) = runtime.host_cpu_count else {
        return Err(ConfigError::OutOfRange {
            field: "runtime.host_cpu_count",
        });
    };
    let Some(memory_mb) = runtime.host_memory_mb else {
        return Err(ConfigError::OutOfRange {
            field: "runtime.host_memory_mb",
        });
    };
    if is_libvirt && runtime.host_storage_mb.is_none() {
        return Err(ConfigError::OutOfRange {
            field: "runtime.host_storage_mb",
        });
    }
    ensure_range("runtime.host_cpu_count", &cpu_count, 1, 255)?;
    ensure_range("runtime.host_memory_mb", &memory_mb, 2_048, 1_048_576)?;
    if let Some(storage_mb) = runtime.host_storage_mb {
        ensure_range("runtime.host_storage_mb", &storage_mb, 16_384, 16_777_216)?;
    }
    for (name, profile) in &config.profiles {
        let exceeds_reserved_storage = config.runtime.libvirt().is_some_and(|libvirt| {
            profile
                .storage_mb
                .checked_add(libvirt.min_storage_free_mb)
                .is_none_or(|required| {
                    runtime
                        .host_storage_mb
                        .is_none_or(|available| required > available)
                })
        });
        if profile.cpu_count > cpu_count
            || profile.memory_mb > memory_mb
            || runtime
                .host_storage_mb
                .is_some_and(|host| profile.storage_mb > host)
        {
            return Err(ConfigError::InvalidProfile {
                profile: name.to_string(),
                message: "profile is larger than the host budget and can never be admitted"
                    .to_owned(),
            });
        }
        if exceeds_reserved_storage {
            return Err(ConfigError::InvalidProfile {
                profile: name.to_string(),
                message: "profile plus the storage reserve is larger than the host budget and can never be admitted".to_owned(),
            });
        }
    }
    if let RuntimeBackendConfig::Libvirt(libvirt) = &runtime.backend {
        let host_storage_mb = runtime.host_storage_mb.unwrap_or_default();
        if libvirt.min_storage_free_mb >= host_storage_mb {
            return Err(ConfigError::OutOfRange {
                field: "runtime.backend.min_storage_free_mb",
            });
        }
    }
    Ok(())
}

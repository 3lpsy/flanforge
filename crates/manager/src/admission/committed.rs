use flanforge_config_model::Config;
use flanforge_core::{Allocation, GuestSize};
use flanforge_identifiers::ProfileName;

/// What the live entries already commit, folded fresh on every admission so
/// there is no counter to leak and no explicit release.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct CommittedCapacity {
    pub(crate) active: usize,
    pub(crate) cpu_count: u32,
    pub(crate) memory_mb: u32,
    pub(crate) storage_mb: u64,
}

/// A record written before per-request sizing charges its profile's current
/// values, and one whose profile is also gone charges the largest profile
/// configured: a guest of unknown size is not a guest that costs nothing.
pub(crate) fn committed_capacity(active: &[&Allocation], config: &Config) -> CommittedCapacity {
    active
        .iter()
        .filter_map(|allocation| {
            allocation
                .size
                .or_else(|| profile_size(config, &allocation.request.profile))
                .or_else(|| largest_profile_size(config))
        })
        .fold(
            CommittedCapacity {
                active: active.len(),
                ..CommittedCapacity::default()
            },
            |total, size| CommittedCapacity {
                active: total.active,
                cpu_count: total.cpu_count + u32::from(size.cpu_count),
                memory_mb: total.memory_mb.saturating_add(size.memory_mb),
                storage_mb: total.storage_mb.saturating_add(size.storage_mb),
            },
        )
}

fn profile_size(config: &Config, name: &ProfileName) -> Option<GuestSize> {
    config.profiles.get(name).map(|profile| GuestSize {
        cpu_count: profile.cpu_count,
        memory_mb: profile.memory_mb,
        storage_mb: profile.storage_mb,
    })
}

/// The defensible floor for an unknown guest: the budget must already cover it.
fn largest_profile_size(config: &Config) -> Option<GuestSize> {
    let mut profiles = config.profiles.values();
    let first = profiles.next()?;
    Some(profiles.fold(
        GuestSize {
            cpu_count: first.cpu_count,
            memory_mb: first.memory_mb,
            storage_mb: first.storage_mb,
        },
        |largest, profile| GuestSize {
            cpu_count: largest.cpu_count.max(profile.cpu_count),
            memory_mb: largest.memory_mb.max(profile.memory_mb),
            storage_mb: largest.storage_mb.max(profile.storage_mb),
        },
    ))
}

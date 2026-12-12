//! What the managed config owns, as the config pages show it: a badge, and
//! no edit or delete controls.

use flanforge_wire::ConfigView;

pub const MANAGED_NOTE: &str = "Managed by config: change it in the managed config file, not here.";

pub fn is_profile_managed(config: &ConfigView, name: &str) -> bool {
    config
        .managed_profiles
        .iter()
        .chain(&config.retiring_profiles)
        .any(|managed| managed == name)
}

/// The badge a profile card carries, if any.
pub fn profile_badge(config: &ConfigView, name: &str) -> Option<&'static str> {
    if config
        .retiring_profiles
        .iter()
        .any(|retiring| retiring == name)
    {
        Some("managed by config, removal pending")
    } else if is_profile_managed(config, name) {
        Some("managed by config")
    } else {
        None
    }
}

/// Edit and delete controls show only for a profile the web UI owns.
pub fn is_profile_editable(config: &ConfigView, name: &str) -> bool {
    config.writable && !is_profile_managed(config, name)
}

#[cfg(test)]
mod tests;

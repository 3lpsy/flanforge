use flanforge_wire::{ConfigUpdateResult, SettingsUpdate};

use super::ACTOR;
use crate::{WebuiFault, WebuiServices, config};

/// Applies allowlisted keys against the version the locked file holds, so a
/// write that lands first is built on rather than refused.
///
/// # Errors
///
/// Returns what the web UI's edit returns for the same keys.
pub async fn update(
    services: &WebuiServices,
    request: &SettingsUpdate,
) -> Result<ConfigUpdateResult, WebuiFault> {
    config::update_current(services, ACTOR, None, &request.changes).await
}

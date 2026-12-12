use flanforge_config::EditableDocument;
use flanforge_config_model::Profile;
use flanforge_identifiers::ProfileName;
use flanforge_wire::{ProfilePut, ProfileView};

use super::ACTOR;
use crate::{WebuiFault, WebuiServices, config};

fn profile_name(name: &str) -> Result<ProfileName, WebuiFault> {
    ProfileName::new(name)
        .map_err(|error| WebuiFault::Rejected(format!("invalid profile name: {error}")))
}

/// The profile as the file holds it, resolved through its type so every
/// default is filled and two reads of one table compare equal.
///
/// # Errors
///
/// Returns `NotFound` when the file declares no such profile, `Rejected` for
/// a bad name or a table that does not resolve, or `Internal`.
pub async fn get(services: &WebuiServices, name: &str) -> Result<ProfileView, WebuiFault> {
    let name = profile_name(name)?;
    let document = EditableDocument::open_read_only(&services.config_path)
        .await
        .map_err(|error| {
            tracing::error!(%error, "cannot open the configuration for provisioning");
            WebuiFault::Internal
        })?;
    let table = document
        .full_view()
        .get("profiles")
        .and_then(|profiles| profiles.get(name.as_str()))
        .cloned()
        .ok_or(WebuiFault::NotFound)?;
    let profile: Profile = table
        .try_into()
        .map_err(|error| WebuiFault::Rejected(format!("profile does not resolve: {error}")))?;
    Ok(ProfileView {
        name: name.to_string(),
        profile: serde_json::to_value(&profile).map_err(|_| WebuiFault::Internal)?,
        managed: document.config_owned().profiles.contains(&name),
    })
}

/// Writes the whole profile, creating or replacing it, and answers with what
/// the file now holds.
///
/// # Errors
///
/// Returns `Rejected` for a bad name, a profile the schema refuses, a managed
/// profile or a read-only file, or `Internal`.
pub async fn put(
    services: &WebuiServices,
    name: &str,
    request: &ProfilePut,
) -> Result<(ProfileView, bool), WebuiFault> {
    let parsed = profile_name(name)?;
    let profile: Profile = serde_json::from_value(request.profile.clone())
        .map_err(|error| WebuiFault::Rejected(format!("invalid profile: {error}")))?;
    let document = config::open_document(services).await?;
    let version = document.version();
    let mut reloads = services.config.subscribe();
    reloads.mark_unchanged();
    let is_new = document
        .upsert_profile(&version, parsed.as_str(), &profile)
        .await
        .map_err(|error| config::fault_from_edit(error, ACTOR))?;
    tracing::info!(profile = %parsed, is_new, "profile written through provisioning");
    config::finish_edit(
        services,
        ACTOR,
        &[format!("profiles.{parsed}")],
        &mut reloads,
    )
    .await?;
    Ok((get(services, name).await?, is_new))
}

/// Removes the profile; the reload drains hot machines it still holds.
///
/// # Errors
///
/// Returns `NotFound` when it is already gone, otherwise what the web UI's
/// removal returns.
pub async fn delete(services: &WebuiServices, name: &str) -> Result<(), WebuiFault> {
    get(services, name).await?;
    config::profile_remove_current(services, ACTOR, name, None)
        .await
        .map(|_| ())
}

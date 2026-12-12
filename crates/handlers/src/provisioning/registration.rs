use flanforge_forgejo::RegistrationTokens;
use flanforge_identifiers::RepositoryName;
use flanforge_wire::{RegistrationTokenPut, RegistrationTokensView};

use crate::{WebuiFault, WebuiServices};

fn repository(owner: &str, name: &str) -> Result<RepositoryName, WebuiFault> {
    RepositoryName::new(format!("{owner}/{name}").as_str())
        .map_err(|_| WebuiFault::Invalid("invalid repository"))
}

fn credential_fault(_: flanforge_forgejo::ForgejoError) -> WebuiFault {
    WebuiFault::Rejected("the registration tokens file cannot be read or written safely".to_owned())
}

/// The served repositories, never a token.
///
/// # Errors
///
/// Returns `Rejected` when the tokens file is unsafe or invalid.
pub async fn list(services: &WebuiServices) -> Result<RegistrationTokensView, WebuiFault> {
    let path = services.config.current().forgejo.registration_tokens_path();
    let tokens = RegistrationTokens::load_or_empty(&path)
        .await
        .map_err(credential_fault)?;
    Ok(RegistrationTokensView {
        repositories: tokens.repositories(),
    })
}

/// Stores one repository's token; the next registration reads it. True when
/// the repository was not served before.
///
/// # Errors
///
/// Returns `Invalid` for a bad repository, `Rejected` when the file cannot be
/// written safely.
pub async fn put(
    services: &WebuiServices,
    owner: &str,
    name: &str,
    request: &RegistrationTokenPut,
) -> Result<bool, WebuiFault> {
    let repository = repository(owner, name)?;
    let path = services.config.current().forgejo.registration_tokens_path();
    let is_new = RegistrationTokens::store(&path, &repository, &request.token)
        .await
        .map_err(credential_fault)?;
    tracing::info!(%repository, is_new, "registration token stored through provisioning");
    Ok(is_new)
}

/// Stops serving one repository.
///
/// # Errors
///
/// Returns `NotFound` when it is not served, `Invalid` for a bad repository,
/// `Rejected` when the file cannot be written safely.
pub async fn delete(services: &WebuiServices, owner: &str, name: &str) -> Result<(), WebuiFault> {
    let repository = repository(owner, name)?;
    let path = services.config.current().forgejo.registration_tokens_path();
    if !RegistrationTokens::forget(&path, &repository)
        .await
        .map_err(credential_fault)?
    {
        return Err(WebuiFault::NotFound);
    }
    tracing::info!(%repository, "registration token removed through provisioning");
    Ok(())
}

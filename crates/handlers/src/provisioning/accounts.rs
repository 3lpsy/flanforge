use flanforge_orm::{AuthSource, UserRecord};
use flanforge_wire::{AccountPut, WebuiUserInfo};

use crate::{WebuiFault, WebuiServices, users};

async fn find(services: &WebuiServices, username: &str) -> Result<Option<UserRecord>, WebuiFault> {
    Ok(services
        .users
        .list()
        .await?
        .into_iter()
        .find(|user| user.username == username))
}

fn ensure_username(username: &str) -> Result<(), WebuiFault> {
    flanforge_wire::validate_username(username).map_err(|_| WebuiFault::Invalid("invalid username"))
}

/// Every account, never a credential.
///
/// # Errors
///
/// Returns `Internal` on a store failure.
pub async fn list(services: &WebuiServices) -> Result<Vec<WebuiUserInfo>, WebuiFault> {
    users::list(services).await
}

/// Creates the password account, or replaces its password and signs its
/// sessions out. True when the account was new.
///
/// # Errors
///
/// Returns `Conflict` for an identity-provider account or disabled password
/// accounts, `Invalid` for a bad name, or `Internal`.
pub async fn put(
    services: &WebuiServices,
    username: &str,
    request: &AccountPut,
) -> Result<(WebuiUserInfo, bool), WebuiFault> {
    ensure_username(username)?;
    let Some(existing) = find(services, username).await? else {
        let created = users::create(
            services,
            &flanforge_wire::CreateUserRequest {
                username: username.to_owned(),
                password: request.password.clone(),
            },
        )
        .await?;
        return Ok((created, true));
    };
    if existing.auth_source == AuthSource::Oidc {
        return Err(WebuiFault::Conflict(
            "account is managed by the identity provider",
        ));
    }
    let hash = flanforge_webui_auth::hash_password_bounded(request.password.clone())
        .await
        .map_err(|_| WebuiFault::Internal)?;
    services.users.set_password_hash(existing.id, &hash).await?;
    services.sessions.delete_for_user(existing.id, None).await?;
    tracing::info!(
        username,
        "webui password replaced through provisioning; sessions signed out"
    );
    Ok((users::info(&existing), false))
}

/// Deletes the account; its sessions cascade.
///
/// # Errors
///
/// Returns `NotFound` when it is already gone, `Invalid` for a bad name, or
/// `Internal`.
pub async fn delete(services: &WebuiServices, username: &str) -> Result<(), WebuiFault> {
    ensure_username(username)?;
    let existing = find(services, username)
        .await?
        .ok_or(WebuiFault::NotFound)?;
    services.users.delete(existing.id).await?;
    tracing::info!(username, "webui user deleted through provisioning");
    Ok(())
}

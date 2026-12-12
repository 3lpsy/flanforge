use flanforge_config_model::WebuiOidcConfig;
use flanforge_webui_auth::oidc::{AuthorizeRedirect, VerifiedIdentity};

use super::login::issue_for_user;
use crate::{WebuiFault, WebuiServices, session::IssuedSession};

/// Starts the provider flow; 404 when OIDC is not configured.
///
/// # Errors
///
/// Returns `NotFound` when disabled or `Conflict` when the provider is down.
pub async fn begin(services: &WebuiServices) -> Result<AuthorizeRedirect, WebuiFault> {
    let relying_party = services.oidc.as_ref().ok_or(WebuiFault::NotFound)?;
    relying_party.begin_login().await.map_err(|error| {
        tracing::warn!(%error, "OIDC login could not start");
        WebuiFault::Conflict("identity provider unavailable")
    })
}

/// Finishes the provider flow: verifies the callback, admits only identities
/// the live access lists name, provisions the account on first sight, and
/// mints an ordinary session.
///
/// # Errors
///
/// Returns `Unauthenticated` for any broken leg or an identity not admitted;
/// the specifics are logged.
pub async fn finish(
    services: &WebuiServices,
    code: &str,
    state: &str,
    state_cookie: &str,
) -> Result<IssuedSession, WebuiFault> {
    let relying_party = services.oidc.as_ref().ok_or(WebuiFault::NotFound)?;
    let identity = relying_party
        .finish_login(code, state, state_cookie)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "OIDC login rejected");
            WebuiFault::Unauthenticated
        })?;
    ensure_admitted(&services.config.current().webui.oidc, &identity)?;
    let user = services
        .users
        .provision_oidc_user(&identity.subject, &identity.preferred_username)
        .await?;
    issue_for_user(services, user).await
}

// Every user the issuer knows passes `finish_login`; only the configured lists
// turn that into a FlanForge account, and an empty list admits nobody.
pub(super) fn ensure_admitted(
    oidc: &WebuiOidcConfig,
    identity: &VerifiedIdentity,
) -> Result<(), WebuiFault> {
    if oidc.is_admitted(&identity.subject, &identity.groups) {
        return Ok(());
    }
    tracing::warn!(
        subject = %identity.subject,
        "OIDC login refused: the identity is in neither webui.oidc.allowed_subjects nor allowed_groups"
    );
    Err(WebuiFault::Unauthenticated)
}

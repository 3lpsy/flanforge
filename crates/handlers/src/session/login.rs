use flanforge_orm::UserRecord;
use flanforge_webui_auth::{SessionToken, mint_session_token, verify_password_or_dummy_bounded};
use flanforge_wire::LoginRequest;

use crate::{WebuiFault, WebuiServices};

/// A successful login: the raw token for the cookie and who signed in. The
/// transport builds the `Set-Cookie`; the token never touches the database.
#[derive(Debug)]
pub struct IssuedSession {
    pub token: SessionToken,
    pub user: UserRecord,
    pub ttl_seconds: u64,
}

/// Password login. Every failure is the same refusal, and an unknown name
/// costs a real verification, so probing learns nothing. Each name has a
/// budget of attempts per window; past it nothing is verified.
///
/// # Errors
///
/// Returns `Conflict` when password login is disabled, `Unauthenticated` for
/// bad credentials or a spent budget, or `Internal` on a store failure.
pub async fn handle(
    services: &WebuiServices,
    request: &LoginRequest,
) -> Result<IssuedSession, WebuiFault> {
    let webui = services.config.current().webui.clone();
    if !webui.authdb.enabled {
        return Err(WebuiFault::Conflict("password login is disabled"));
    }
    let username = request.username.trim();
    if services.login_throttle.ensure_attempt(username).is_err() {
        tracing::warn!(%username, "webui login refused: too many attempts for this account");
        return Err(WebuiFault::Unauthenticated);
    }
    let credentials = services.users.find_credentials(username).await?;
    let stored_hash = credentials.as_ref().and_then(|(_, hash)| hash.clone());
    let is_verified = verify_password_or_dummy_bounded(request.password.clone(), stored_hash).await;
    let Some((user, _)) = credentials else {
        return Err(WebuiFault::Unauthenticated);
    };
    if !is_verified {
        tracing::warn!(username = %user.username, "webui login rejected");
        return Err(WebuiFault::Unauthenticated);
    }
    services.login_throttle.clear(username);
    issue_for_user(services, user).await
}

/// Mints and persists a session for an already-authenticated account; the
/// password and OIDC paths converge here.
pub(crate) async fn issue_for_user(
    services: &WebuiServices,
    user: UserRecord,
) -> Result<IssuedSession, WebuiFault> {
    let ttl_seconds = services.config.current().webui.session_ttl_seconds;
    let token = mint_session_token().map_err(|_| WebuiFault::Internal)?;
    services
        .sessions
        .insert(
            &token.token_hash,
            user.id,
            user.auth_source.as_str(),
            ttl_seconds,
        )
        .await?;
    tracing::info!(username = %user.username, source = user.auth_source.as_str(), "webui login");
    Ok(IssuedSession {
        token,
        user,
        ttl_seconds,
    })
}

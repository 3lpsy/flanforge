use std::path::Path;

use anyhow::{Context, Result, anyhow, ensure};
use flanforge_orm::{AuthSource, UserError, UserService};

async fn has_local_admin(users: &UserService) -> Result<bool> {
    let Some((account, hash)) = users.find_credentials("admin").await? else {
        return Ok(false);
    };
    ensure!(
        account.auth_source == AuthSource::Authdb && hash.is_some(),
        "admin must be a password-backed account"
    );
    Ok(true)
}

pub(super) async fn ensure_initial_admin(users: &UserService, password_file: &Path) -> Result<()> {
    if has_local_admin(users).await? {
        return Ok(());
    }
    let limit = u64::try_from(flanforge_wire::WEBUI_MAX_PASSWORD_BYTES)? + 2;
    let raw = flanforge_auth::read_private_file(password_file, limit)
        .await
        .map_err(|reason| anyhow!("initial admin password file: {reason}"))?;
    let raw = std::str::from_utf8(&raw).context("initial admin password is not UTF-8")?;
    let password = raw
        .strip_suffix("\r\n")
        .or_else(|| raw.strip_suffix('\n'))
        .unwrap_or(raw);
    flanforge_wire::validate_password(password)
        .map_err(|_| anyhow!("invalid initial admin password length"))?;
    let hash = flanforge_webui_auth::hash_password_bounded(password.to_owned()).await?;
    match users.create_authdb_user("admin", &hash).await {
        Ok(_) => Ok(()),
        // Concurrent starts may create the same local account. Never replace its credential.
        Err(UserError::UsernameTaken) if has_local_admin(users).await? => Ok(()),
        Err(error) => Err(error.into()),
    }
}

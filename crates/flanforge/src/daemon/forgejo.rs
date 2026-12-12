use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use async_trait::async_trait;
use flanforge_config_model::Config;
use flanforge_forgejo::{
    ForgejoClient, ForgejoError, ForgejoReadiness, RegistrationTokens, read_secret_file,
};
use flanforge_identifiers::{ProfileName, RepositoryName};
use flanforge_manager::{BranchProtection, ConfigHandle};
use tokio::sync::watch;

/// Reads the API token and builds the client, then reports Forgejo readiness in
/// the background. Only an unreadable token or client refuses start.
pub(super) async fn open_forgejo(config: &Config, handle: &ConfigHandle) -> Result<ForgejoClient> {
    let token = read_secret_file(&config.forgejo.api_token_file)
        .await
        .context("cannot read Forgejo credential")?;
    tracing::debug!("Forgejo service credential loaded");
    let forgejo = ForgejoClient::new(Arc::new(config.forgejo.clone()), token)
        .context("cannot initialize Forgejo client")?;
    // The client keeps the startup path until a restart, so coverage reads that one.
    let tokens_path = config.forgejo.registration_tokens_path();
    spawn_readiness(forgejo.clone(), tokens_path, handle.subscribe());
    Ok(forgejo)
}

/// Logs the readiness report once, then names uncovered profiles at start and
/// after every applied reload.
fn spawn_readiness(
    forgejo: ForgejoClient,
    tokens_path: PathBuf,
    mut configs: watch::Receiver<Arc<Config>>,
) {
    tokio::spawn(async move {
        let config = Arc::clone(&configs.borrow_and_update());
        // Logged in full by `log_readiness`; the span only says whether Forgejo and the tokens answered.
        let _ = flanforge_trace_context::operation_result(
            flanforge_trace_context::Operation::WorkerForgejoReadiness,
            async {
                let readiness = forgejo.readiness(&served_repositories(&config)).await;
                log_readiness(&readiness);
                if readiness.registration_tokens.is_err() {
                    return Err("the registration tokens are unusable");
                }
                warn_uncovered_profiles(&tokens_path, &config).await;
                readiness
                    .server
                    .map(|_| ())
                    .map_err(|_| "Forgejo did not answer")
            },
        )
        .await;
        while configs.changed().await.is_ok() {
            let config = Arc::clone(&configs.borrow_and_update());
            warn_uncovered_profiles(&tokens_path, &config).await;
        }
    });
}

fn served_repositories(config: &Config) -> Vec<RepositoryName> {
    config
        .profiles
        .values()
        .map(|profile| profile.repository.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn log_readiness(readiness: &ForgejoReadiness) {
    match &readiness.server {
        Ok(server) => tracing::info!(
            version = server.version,
            job_api = ?server.job_api().ok(),
            registration_tokens = readiness.registration_tokens.as_ref().ok(),
            repositories = readiness.repositories.len(),
            "Forgejo readiness checked"
        ),
        Err(error) => tracing::warn!(
            %error,
            "cannot read the Forgejo version; allocations fail until it answers"
        ),
    }
    for finding in &readiness.repositories {
        let owner_search = finding.owner_search.unwrap_or(Ok(()));
        if let Err(error) = finding.readable.and(owner_search) {
            tracing::warn!(repository = %finding.repository, %error, "served repository is not ready for runners");
        }
    }
}

/// Warns once per profile whose repository has no registration token. An
/// unusable tokens file warns from its own load instead.
async fn warn_uncovered_profiles(tokens_path: &std::path::Path, config: &Config) {
    let Ok(tokens) = RegistrationTokens::load(tokens_path).await else {
        return;
    };
    for profile in uncovered_profiles(config, &tokens) {
        tracing::warn!(%profile, "{}; its allocations fail", ForgejoError::MissingRegistrationToken);
    }
}

/// The profiles whose repository the tokens file does not cover.
fn uncovered_profiles<'a>(config: &'a Config, tokens: &RegistrationTokens) -> Vec<&'a ProfileName> {
    config
        .profiles
        .iter()
        .filter(|(_, profile)| !tokens.is_served(&profile.repository))
        .map(|(name, _)| name)
        .collect()
}

/// The manager's branch protection, read from Forgejo's branch API with the daemon's token.
#[derive(Debug)]
pub(super) struct ForgejoBranches(pub(super) ForgejoClient);

#[async_trait]
impl BranchProtection for ForgejoBranches {
    async fn branch_protection(&self, repository: &RepositoryName, git_ref: &str) -> Option<bool> {
        self.0
            .is_branch_protected(repository, git_ref)
            .await
            .inspect_err(|error| {
                tracing::warn!(%repository, git_ref, %error, "cannot read branch protection; the run counts as unprotected and takes no hot machine");
            })
            .ok()
    }
}

#[cfg(test)]
mod tests;

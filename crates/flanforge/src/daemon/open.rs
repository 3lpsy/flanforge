use std::{path::Path, sync::Arc};

use anyhow::{Context, Result};
use flanforge_config_model::{Config, RuntimeBackendKind};
use flanforge_forgejo::{ForgejoClient, read_secret_file};
use flanforge_manager::{AllocationManager, AllocationWorker, ConfigHandle};
use flanforge_orm::{
    SqliteAllocationStore, SqliteEventSink, SqliteHotGuestStore, SqliteWarmImageStore,
};
#[cfg(target_os = "linux")]
use flanforge_runtime_libvirt::LibvirtWorker;
#[cfg(target_os = "macos")]
use flanforge_runtime_tart::FlanForgeWorker;
use flanforge_store::{BroadcastEventSink, EventSink, StateMutationLock, TeeEventSink};

use super::forgejo::{ForgejoBranches, open_forgejo};

/// Opens the credential, the database-backed stores, and the target-native
/// worker the manager runs on. Every failure here is a refusal to start.
/// `held` is the lock the managed startup already took, if it is this one.
pub(super) async fn open_manager(
    config: &Config,
    config_path: &Path,
    handle: Arc<ConfigHandle>,
    held: Option<StateMutationLock>,
) -> Result<(
    AllocationManager,
    Arc<dyn EventSink>,
    Arc<BroadcastEventSink>,
    sea_orm::DatabaseConnection,
    StateMutationLock,
)> {
    let forgejo = open_forgejo(config, &handle).await?;
    let lock = match held {
        Some(lock) if lock.is_for(&config.runtime.state_dir) => lock,
        _ => StateMutationLock::acquire(&config.runtime.state_dir)
            .await
            .context("cannot lock the state directory")?,
    };
    let db_path = config.db.resolved_db_path(config_path);
    let connection = flanforge_migrations::connect_and_migrate(&db_path)
        .await
        .context("cannot open the daemon database")?;
    flanforge_orm::ensure_state_dir_identity(&connection, &config.runtime.state_dir)
        .await
        .context("the database does not belong to this state directory")?;
    if let Some(report) = flanforge_orm::import_json_state(&connection, &config.runtime.state_dir)
        .await
        .context("cannot import the legacy JSON state")?
    {
        tracing::info!(?report, "legacy JSON state imported into the database");
    }
    match flanforge_orm::prune_history(&connection).await {
        Ok(outcome) => tracing::debug!(?outcome, "startup history retention pass"),
        Err(error) => tracing::warn!(%error, "startup history retention pass failed"),
    }
    tracing::info!(db = %db_path.display(), "daemon database opened");
    // Before the worker probes and long before the listener binds: dropped
    // image artifacts become published bases under the daemon's own lock.
    // A failed import was logged and is marked on the span; it never stops the daemon.
    #[cfg(target_os = "linux")]
    let _ = flanforge_trace_context::operation_result(
        flanforge_trace_context::Operation::ImageImport,
        flanforge_runtime_libvirt::auto_import_bases(config, &lock),
    )
    .await;
    let store = Arc::new(SqliteAllocationStore::new(connection.clone()));
    let images = Arc::new(SqliteWarmImageStore::new(connection.clone()));
    let hot = Arc::new(SqliteHotGuestStore::new(connection.clone()));
    // Every event lands durably and, in the same breath, on the live feed
    // the web UI streams from.
    let event_feed = Arc::new(BroadcastEventSink::default());
    let events: Arc<dyn EventSink> = Arc::new(TeeEventSink(vec![
        Arc::new(SqliteEventSink::new(connection.clone())),
        Arc::clone(&event_feed) as Arc<dyn EventSink>,
    ]));
    let branches = Arc::new(ForgejoBranches(forgejo.clone()));
    let worker = open_worker(config, handle.subscribe(), forgejo).await?;
    Ok((
        AllocationManager::new_with_events(
            handle,
            store,
            images,
            hot,
            Arc::clone(&events),
            branches,
            worker,
        ),
        events,
        event_feed,
        connection,
        lock,
    ))
}

pub(super) async fn open_worker(
    config: &Config,
    config_watch: tokio::sync::watch::Receiver<Arc<Config>>,
    forgejo: ForgejoClient,
) -> Result<Arc<dyn AllocationWorker>> {
    ensure_target_backend(config)?;
    #[cfg(target_os = "macos")]
    {
        let _ = config_watch;
        let worker =
            FlanForgeWorker::try_new(config, forgejo).context("cannot initialize Tart runtime")?;
        Ok(Arc::new(worker))
    }
    #[cfg(target_os = "linux")]
    {
        let worker = LibvirtWorker::open(config_watch, forgejo)
            .await
            .context("cannot initialize libvirt runtime")?;
        Ok(Arc::new(worker))
    }
}

/// Builds the OIDC relying party when `[webui.oidc]` is enabled. A missing
/// or unreadable secret is a refusal to start: the operator asked for SSO.
pub(super) async fn open_webui_oidc(
    config: &Config,
) -> Result<Option<Arc<flanforge_webui_auth::oidc::OidcRelyingParty>>> {
    let oidc = &config.webui.oidc;
    if !oidc.enabled {
        return Ok(None);
    }
    let (Some(issuer), Some(client_id), Some(secret_file), Some(redirect_url)) = (
        oidc.issuer.clone(),
        oidc.client_id.clone(),
        oidc.client_secret_file.as_deref(),
        oidc.redirect_url.clone(),
    ) else {
        anyhow::bail!("webui.oidc is enabled but incompletely configured");
    };
    let client_secret = read_secret_file(secret_file)
        .await
        .context("cannot read the webui OIDC client secret")?;
    let relying_party = flanforge_webui_auth::oidc::OidcRelyingParty::new(
        flanforge_webui_auth::oidc::OidcRpConfig {
            issuer,
            client_id,
            client_secret,
            redirect_url,
            scopes: oidc.scopes.clone(),
            groups_claim: oidc.groups_claim.clone(),
        },
    )
    .map_err(|error| anyhow::anyhow!(error.to_string()))
    .context("cannot initialize the webui OIDC relying party")?;
    tracing::info!("webui OIDC login enabled");
    Ok(Some(Arc::new(relying_party)))
}

pub(super) fn ensure_target_backend(config: &Config) -> Result<()> {
    let configured = config.runtime.backend_kind();
    let expected = RuntimeBackendKind::default();
    anyhow::ensure!(
        configured == expected,
        "runtime backend {configured} is unavailable on this target; expected {expected}"
    );
    Ok(())
}

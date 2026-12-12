use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use flanforge_config::{Change, ConfigOverrides, LiveFile, load_config_with_overrides};
use flanforge_identifiers::ProfileName;
use flanforge_manager::{AllocationManager, ConfigHandle};
use flanforge_store::{Event, EventKind, EventSink, StateMutationLock};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::reconciler::Reconciler;

/// Fixed like the live file's watch: a poll period is not policy.
pub(super) const MANAGED_POLL: Duration = Duration::from_secs(5);

/// A reload this soon after the loop's own write is that write coming back;
/// skipping it bounds any plan that fails to converge to one write a poll.
const OWN_WRITE_SETTLE: Duration = Duration::from_secs(2);

/// The managed config in use: `FLANFORGE_MANAGED_CONFIG`, else `managed.d`
/// beside the live file when that directory exists (checked at startup).
fn managed_path(config_path: &Path) -> Option<PathBuf> {
    let explicit = std::env::var_os(flanforge_paths::MANAGED_CONFIG_PATH_ENV).map(PathBuf::from);
    flanforge_config::managed_config_path(config_path, explicit)
}

/// The managed config the daemon started on, carried into its reconcile loop.
pub(super) struct ManagedStart {
    pub(super) path: PathBuf,
    pub(super) reconciler: Reconciler,
}

impl ManagedStart {
    /// Called once `[logging]` applies, which the startup pass runs before, so
    /// a configured log file also shows the plan or the apply.
    pub(super) fn log_again(&self) {
        tracing::info!(path = %self.path.display(), "managed config in use");
        self.reconciler.log_latest();
    }
}

/// Reconciles before the startup load, so the daemon starts on what the
/// managed config owns. The state lock is taken first, so a second daemon
/// pointed at this live file cannot rewrite it; the caller keeps the lock.
pub(super) async fn start_managed(
    config_path: &Path,
    overrides: &ConfigOverrides,
) -> Result<(Option<ManagedStart>, Option<StateMutationLock>)> {
    let Some(path) = managed_path(config_path) else {
        return Ok((None, None));
    };
    ensure_live_outside(config_path, &path).await?;
    let state_lock = match load_config_with_overrides(config_path, overrides).await {
        Ok(config) => Some(
            StateMutationLock::acquire(&config.runtime.state_dir)
                .await
                .context("cannot lock the state directory")?,
        ),
        // A fresh install has no state directory to protect yet.
        Err(_) => None,
    };
    let reconciler = reconcile_at_startup(config_path, &path).await?;
    Ok((Some(ManagedStart { path, reconciler }), state_lock))
}

/// The live file must not be one of the managed config's own fragments.
async fn ensure_live_outside(config_path: &Path, managed: &Path) -> Result<()> {
    let (Ok(live), Ok(root)) = (
        tokio::fs::canonicalize(config_path).await,
        tokio::fs::canonicalize(managed).await,
    ) else {
        return Ok(());
    };
    if live.starts_with(&root) {
        bail!(
            "the managed config {} contains the live configuration {}",
            managed.display(),
            config_path.display()
        );
    }
    Ok(())
}

/// An unusable managed config is logged and the live file starts as it
/// stands; only a missing live file stops the start. The returned reconciler
/// carries what was logged into the loop.
pub(super) async fn reconcile_at_startup(config_path: &Path, managed: &Path) -> Result<Reconciler> {
    tracing::info!(path = %managed.display(), "managed config in use");
    let mut reconciler = Reconciler::default();
    if let Err(error) = reconciler
        .pass(config_path, managed, &BTreeSet::new(), LiveFile::MayCreate)
        .await
        && tokio::fs::symlink_metadata(config_path).await.is_err()
    {
        bail!("no live configuration, and the managed config cannot create one: {error}");
    }
    Ok(reconciler)
}

/// What the reconcile loop needs from the daemon's wiring.
pub(super) struct ManagedLoop {
    pub(super) live: PathBuf,
    pub(super) managed: PathBuf,
    pub(super) reconciler: Reconciler,
    pub(super) manager: AllocationManager,
    pub(super) handle: Arc<ConfigHandle>,
    pub(super) events: Arc<dyn EventSink>,
    pub(super) reload_now: Arc<tokio::sync::Notify>,
    pub(super) poll: Duration,
}

/// Re-reads the managed config on every poll and every reload, so a changed
/// source, a hand edit of an owned item and a drained retiring profile are
/// all reconciled without a restart.
pub(super) fn spawn_managed_reconcile(state: ManagedLoop, shutdown: CancellationToken) {
    tokio::spawn(async move {
        let mut reconciler = state.reconciler;
        let mut reloads = state.handle.subscribe();
        let mut last_write: Option<Instant> = None;
        loop {
            let is_reload = tokio::select! {
                () = shutdown.cancelled() => return,
                () = tokio::time::sleep(state.poll) => false,
                changed = reloads.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    true
                }
            };
            if is_reload && last_write.is_some_and(|at| at.elapsed() < OWN_WRITE_SETTLE) {
                continue;
            }
            // A reload-triggered pass is a unit of work; the idle five-second poll is not, and
            // a change it writes shows as the live-config reload it triggers.
            let pass = async {
                let drained = drained(&state.manager, &state.handle).await;
                reconciler
                    .pass(&state.live, &state.managed, &drained, LiveFile::MustExist)
                    .await
            };
            let pass = if is_reload {
                flanforge_trace_context::operation_result(
                    flanforge_trace_context::Operation::WorkerManagedConfig,
                    pass,
                )
                .await
            } else {
                pass.await
            };
            if let Ok(Some(plan)) = pass {
                last_write = Some(Instant::now());
                // Keys only: events reach the read-only tier, and values stay in the log.
                let keys: BTreeSet<String> = plan.changes().iter().map(Change::subject).collect();
                state
                    .events
                    .record(
                        Event::new(EventKind::ConfigEdited)
                            .with_actor("managed-config")
                            .with_payload(&serde_json::json!({ "keys": keys })),
                    )
                    .await;
                state.reload_now.notify_one();
            }
        }
    });
}

/// Retiring profiles the manager confirms nothing is running on.
async fn drained(manager: &AllocationManager, handle: &ConfigHandle) -> BTreeSet<ProfileName> {
    let mut drained = BTreeSet::new();
    for profile in &handle.current().config_owned.retiring {
        if manager.is_profile_drained(profile).await {
            drained.insert(profile.clone());
        }
    }
    drained
}

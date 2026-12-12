use std::{net::SocketAddr, path::Path, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use flanforge_auth::OidcVerifier;
use flanforge_config::{ConfigOverrides, load_config_with_overrides};
use flanforge_config_model::Config;
use flanforge_manager::{ConfigHandle, ensure_operator_token};
use flanforge_router::{BoundedListener, with_peer_info};
use flanforge_routes::AppState;
use flanforge_updater::{PendingInstall, UpdateController};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use super::{
    managed::{ManagedStart, start_managed},
    open::{ensure_target_backend, open_manager},
    signals::{file_stamp, shutdown_signal},
    surfaces::{WebuiPlumbing, build_surfaces},
    tasks::{Background, spawn_background},
};

/// Ingress bounds: far above the one allocation the daemon serves, far below
/// the descriptor limit, and short enough that a stalled peer cannot linger.
pub(super) const MAX_CONNECTIONS: usize = 128;
pub(crate) const HEAD_TIMEOUT: Duration = Duration::from_secs(10);

/// A complete stop. Startup and runtime failures exit 1, and clap exits 2 for
/// a usage error, so neither collides with an abandoned teardown.
pub(crate) const EXIT_OK: u8 = 0;

/// Teardown was abandoned: a guest may still be live, and the log names each
/// one.
pub(crate) const EXIT_INCOMPLETE_SHUTDOWN: u8 = 3;

/// The status one stop hands the service supervisor. Only an abandoned
/// teardown is non-zero: an ordinary stop must not look failed.
pub(crate) const fn stop_exit_status(is_clean: bool) -> u8 {
    if is_clean {
        EXIT_OK
    } else {
        EXIT_INCOMPLETE_SHUTDOWN
    }
}

/// Names the channel every allocation will be driven over, and says plainly
/// what an SSH table means when it is not the channel in use.
fn report_guest_channel(config: &Config) {
    tracing::info!(channel = %config.guest.channel, "guest control channel");
    if config.guest.channel == flanforge_config_model::GuestChannelKind::Agent
        && config.guest.ssh.is_some()
    {
        tracing::warn!(
            "[guest.ssh] is configured while the agent channel is selected: the key is seeded for \
             break-glass access only and sshd is left enabled"
        );
    }
}

/// Risky-but-permitted configuration, logged at every load. The daemon adds no
/// context: `flanforge-core` returns advisories as data because it has no
/// `tracing` and must not gain one.
fn report_advisories(config: &Config) {
    for advisory in config.advisories() {
        tracing::warn!("{}", advisory.message());
    }
}

/// Loads, validates, and reports the startup configuration; returns the
/// pre-read stamp the reload watcher continues from.
async fn load_startup_config(
    config_path: &Path,
    overrides: &ConfigOverrides,
    managed: Option<&ManagedStart>,
) -> Result<(super::signals::FileStamp, Arc<Config>)> {
    tracing::debug!(config_path = %config_path.display(), "loading service configuration");
    // Stamped before the read: an edit written while recovery runs then differs
    // from it and reaches the watcher instead of being skipped as applied.
    let stamp = file_stamp(config_path).await;
    let config = Arc::new(load_config_with_overrides(config_path, overrides).await?);
    config
        .ensure_valid()
        .context("invalid service configuration")?;
    apply_logging(&config.logging)
        .map_err(anyhow::Error::msg)
        .context("cannot configure logging")?;
    if let Some(start) = managed {
        start.log_again();
    }
    tracing::info!(
        profiles = config.profiles.len(),
        listen = %config.server.listen,
        "service configuration loaded"
    );
    report_advisories(&config);
    ensure_target_backend(&config)?;
    report_guest_channel(&config);
    Ok((stamp, config))
}

/// Applies `[logging]`: format, level, file, and the slow-statement and slow-call thresholds.
pub(super) fn apply_logging(logging: &flanforge_config_model::LoggingConfig) -> Result<(), String> {
    flanforge_logging::set_json_format(logging.format == "json");
    flanforge_trace_context::set_slow_query_threshold(Duration::from_millis(logging.slow_query_ms));
    flanforge_trace_context::set_slow_outbound_threshold(Duration::from_millis(
        logging.slow_outbound_ms,
    ));
    flanforge_logging::configure(&logging.level, logging.path.as_deref())
}

/// How `daemon run` ended: a stop with its exit status, or an accepted update that
/// `main` execs once everything here has been dropped.
#[derive(Debug)]
pub(crate) enum DaemonExit {
    Stopped(u8),
    Restart(PendingInstall),
}

pub(crate) async fn run_daemon(
    config_path: &Path,
    overrides: &ConfigOverrides,
) -> Result<DaemonExit> {
    let (reconcile, held_lock) = start_managed(config_path, overrides).await?;
    let (stamp, config) = load_startup_config(config_path, overrides, reconcile.as_ref()).await?;
    let tracing_runtime = flanforge_telemetry::TracingRuntime::new(
        &config.telemetry.tracing,
        env!("CARGO_PKG_VERSION"),
        flanforge_telemetry::source_revision(option_env!("FLANFORGE_SOURCE_REVISION")),
    )
    .map_err(anyhow::Error::msg)?;
    tracing::info!(tracing = %config.telemetry.tracing.describe(), "trace export");
    let handle = ConfigHandle::new(Arc::clone(&config));
    // The lock is the daemon's exclusive VM-management authority; held here
    // for the process lifetime, released only when this function returns.
    let (manager, events, event_feed, connection, _state_lock) =
        open_manager(&config, config_path, Arc::clone(&handle), held_lock).await?;
    flanforge_trace_context::operation_result(
        flanforge_trace_context::Operation::Recovery,
        manager.recover(),
    )
    .await
    .context("cannot reconcile interrupted allocations")?;
    let updates = UpdateController::new(&config, env!("CARGO_PKG_VERSION"), manager.clone())
        .context("invalid [updater] configuration")?;

    let verifier = Arc::new(
        OidcVerifier::new(Arc::new(config.oidc.clone()))
            .context("cannot initialize OIDC verifier")?,
    );
    let state = AppState::new(
        manager.clone(),
        verifier,
        Duration::from_secs(config.server.allocation_wait_seconds),
    );
    // Host-only authority for the operator surface: a forwarder or a browser
    // reaches loopback, but neither can read a 0600 file in the state directory.
    let operator_token = ensure_operator_token(&config.runtime.state_dir)
        .await
        .context("cannot establish the host-only operator credential")?;
    let shutdown = CancellationToken::new();
    let reload_now = Arc::new(tokio::sync::Notify::new());
    let application = build_surfaces(
        &config,
        &handle,
        &manager,
        operator_token,
        &updates,
        state,
        &connection,
        event_feed,
        WebuiPlumbing {
            events: Arc::clone(&events),
            config_path: config_path.to_path_buf(),
            reload_now: Arc::clone(&reload_now),
            is_tracing: tracing_runtime.is_enabled(),
        },
        &shutdown,
    )
    .await?;
    let listener = TcpListener::bind(config.server.listen)
        .await
        .with_context(|| format!("cannot listen on {}", config.server.listen))?;
    let listener = BoundedListener::new(listener, MAX_CONNECTIONS, HEAD_TIMEOUT);
    // Listening is what ends an installed release's trial; only then is its install complete.
    flanforge_updater::confirm_trial(env!("CARGO_PKG_VERSION"));
    flanforge_updater::reconcile_at_start(&config.runtime.state_dir, env!("CARGO_PKG_VERSION"));
    tracing::info!(listen = %config.server.listen, version = env!("CARGO_PKG_VERSION"), "flanforged started");
    spawn_background(
        Background {
            config_path: config_path.to_path_buf(),
            stamp,
            overrides: overrides.clone(),
            handle,
            manager: manager.clone(),
            events,
            reload_now,
            managed: reconcile,
        },
        &shutdown,
    );
    let server_shutdown = shutdown.clone();
    let mut server = tokio::spawn(async move {
        axum::serve(
            with_peer_info(listener),
            application.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(server_shutdown.cancelled_owned())
        .await
    });
    let is_restart = tokio::select! {
        result = &mut server => return join_server(result).map(|()| DaemonExit::Stopped(EXIT_OK)),
        () = shutdown_signal() => false,
        () = updates.restart_requested() => true,
    };
    shutdown.cancel();
    let status = drain(&config, &manager, &mut server).await?;
    match updates.take_pending() {
        Some(pending) if is_restart => Ok(DaemonExit::Restart(pending)),
        _ => Ok(DaemonExit::Stopped(status)),
    }
}

/// Shuts the manager and the listener down within the grace and returns the stop status.
async fn drain(
    config: &Config,
    manager: &flanforge_manager::AllocationManager,
    server: &mut tokio::task::JoinHandle<Result<(), std::io::Error>>,
) -> Result<u8> {
    let grace = Duration::from_secs(config.server.shutdown_grace_seconds);
    // The manager logs one event per leaked allocation; the status only
    // has to tell the supervisor that something was left behind.
    let graceful = async {
        let (report, server_result) = tokio::join!(manager.shutdown(grace), &mut *server);
        (report.is_clean(), join_server(server_result))
    };
    let status = if let Ok((is_clean, result)) =
        tokio::time::timeout(grace + Duration::from_secs(1), graceful).await
    {
        result?;
        tracing::info!(is_clean, "flanforged shutdown complete");
        stop_exit_status(is_clean)
    } else {
        tracing::warn!("service shutdown exceeded its grace period; teardown was abandoned");
        server.abort();
        stop_exit_status(false)
    };
    Ok(status)
}

fn join_server(result: Result<Result<(), std::io::Error>, tokio::task::JoinError>) -> Result<()> {
    result
        .context("HTTP server task failed")?
        .context("HTTP server failed")
}

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use flanforge_config_model::Profile;
use flanforge_core::{Allocation, ForgejoClaims};
use flanforge_manager::{
    AllocationManager, AllocationReporter, AllocationWorker, CleanupBudget, ConfigHandle,
    WorkerError,
};
use flanforge_router::{build_operator_router, build_router};
use flanforge_routes::{AppState, OperatorState};
use flanforge_test_support as test_support;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

use flanforge_auth::{AuthError, TokenRejection, TokenVerifier};

use super::surfaces::bind_operator_listener;
use flanforge_orm::{SqliteAllocationStore, SqliteHotGuestStore, SqliteWarmImageStore};

#[derive(Debug)]
struct IdleWorker;

#[async_trait]
impl AllocationWorker for IdleWorker {
    async fn run(
        &self,
        _allocation: Allocation,
        _profile: Profile,
        _reporter: AllocationReporter,
        _cancellation: CancellationToken,
    ) -> Result<(), WorkerError> {
        Ok(())
    }

    async fn cleanup(
        &self,
        _allocation: Allocation,
        _budget: CleanupBudget,
    ) -> Result<(), WorkerError> {
        Ok(())
    }
}

#[derive(Debug)]
struct RejectingVerifier;

#[async_trait]
impl TokenVerifier for RejectingVerifier {
    async fn verify(&self, _token: &str) -> Result<ForgejoClaims, AuthError> {
        Err(AuthError::InvalidToken(TokenRejection::Signature))
    }
}

/// A worker whose teardown outlives any shutdown grace a test hands it, so a
/// stop has to abandon it.
#[derive(Debug)]
struct StuckWorker;

#[async_trait]
impl AllocationWorker for StuckWorker {
    async fn run(
        &self,
        _allocation: Allocation,
        _profile: Profile,
        _reporter: AllocationReporter,
        cancellation: CancellationToken,
    ) -> Result<(), WorkerError> {
        cancellation.cancelled().await;
        Err(WorkerError::new("cancelled"))
    }

    async fn cleanup(
        &self,
        _allocation: Allocation,
        _budget: CleanupBudget,
    ) -> Result<(), WorkerError> {
        tokio::time::sleep(Duration::from_mins(1)).await;
        Ok(())
    }
}

async fn manager_with(worker: Arc<dyn AllocationWorker>) -> (AllocationManager, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let config = test_support::config(directory.path().to_path_buf());
    let connection = flanforge_migrations::connect_and_migrate(&directory.path().join("state.db"))
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let store = Arc::new(SqliteAllocationStore::new(connection.clone()));
    let images = Arc::new(SqliteWarmImageStore::new(connection.clone()));
    let hot = Arc::new(SqliteHotGuestStore::new(connection));
    (
        AllocationManager::new(ConfigHandle::new(config), store, images, hot, worker),
        directory,
    )
}

/// RUN-202: an abandoned teardown is a failed unit; an ordinary stop is not.
#[tokio::test]
async fn an_abandoned_teardown_exits_non_zero_and_a_clean_stop_exits_zero() {
    // StuckWorker never finishes, so a short grace proves abandonment without
    // waiting. IdleWorker must finish *inside* its grace, so that one is
    // generous: a wall-clock second is missed on a loaded host and the test
    // would fail on machine speed rather than on behaviour.
    const ABANDONED_GRACE: Duration = Duration::from_secs(1);
    const CLEAN_GRACE: Duration = Duration::from_secs(30);
    let (stuck, _stuck_directory) = manager_with(Arc::new(StuckWorker)).await;
    stuck
        .create(
            test_support::request(),
            flanforge_core::RequestOptions::default(),
            &test_support::claims(),
        )
        .await
        .unwrap_or_else(|error| unreachable!("create: {error}"));

    let abandoned = stuck.shutdown(ABANDONED_GRACE).await;

    assert!(!abandoned.is_clean());
    assert_eq!(
        super::stop_exit_status(abandoned.is_clean()),
        super::EXIT_INCOMPLETE_SHUTDOWN
    );

    let (idle, _idle_directory) = manager_with(Arc::new(IdleWorker)).await;
    idle.create(
        test_support::request(),
        flanforge_core::RequestOptions::default(),
        &test_support::claims(),
    )
    .await
    .unwrap_or_else(|error| unreachable!("create: {error}"));

    let complete = idle.shutdown(CLEAN_GRACE).await;

    assert!(complete.is_clean(), "{:?}", complete.leaked());
    assert_eq!(super::stop_exit_status(complete.is_clean()), super::EXIT_OK);
}

/// The two routers exactly as `run_daemon` composes them for an off-loopback
/// listen address.
async fn split_listeners(listen: SocketAddr) -> (axum::Router, axum::Router, tempfile::TempDir) {
    let (manager, directory) = manager_with(Arc::new(IdleWorker)).await;
    let connection = flanforge_migrations::connect_and_migrate(&directory.path().join("state.db"))
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let state = AppState::new(
        manager.clone(),
        Arc::new(RejectingVerifier),
        Duration::from_secs(1),
    );
    (
        build_router(state, 4_096),
        build_operator_router(
            OperatorState::new(
                manager,
                listen,
                OPERATOR_TOKEN.to_owned(),
                flanforge_orm::UserService::new(connection.clone()),
                flanforge_orm::SessionService::new(connection),
            ),
            4_096,
        ),
        directory,
    )
}

/// The credential the daemon writes 0600 into its state directory.
const OPERATOR_TOKEN: &str = "5f2c0a0f5f2c0a0f5f2c0a0f5f2c0a0f";

fn from_loopback(request: Request<Body>) -> Request<Body> {
    let mut request = request;
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        51_000,
    )));
    request
}

/// A request shaped exactly as the operator CLI sends it.
fn as_operator(request: Request<Body>, listen: SocketAddr) -> Request<Body> {
    let mut request = from_loopback(request);
    let headers = request.headers_mut();
    headers.insert(
        axum::http::header::HOST,
        listen
            .to_string()
            .parse()
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    headers.insert(
        flanforge_manager::OPERATOR_TOKEN_HEADER,
        OPERATOR_TOKEN
            .parse()
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    request
}

#[tokio::test]
async fn a_loopback_listen_address_needs_no_second_listener() {
    let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9_843);
    assert!(
        bind_operator_listener(loopback)
            .await
            .unwrap_or_else(|error| unreachable!("bind: {error}"))
            .is_none()
    );
}

/// A wildcard bind covers loopback, so claiming `127.0.0.1:<port>` first would
/// make the public bind fail with EADDRINUSE and the daemon never start.
#[tokio::test]
async fn a_wildcard_listen_address_needs_no_second_listener() {
    for wildcard in [
        SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 9_843),
        SocketAddr::new(IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED), 9_843),
    ] {
        assert!(
            bind_operator_listener(wildcard)
                .await
                .unwrap_or_else(|error| unreachable!("bind: {error}"))
                .is_none(),
            "{wildcard} bound a second listener"
        );
    }
}

#[tokio::test]
async fn the_operator_router_is_absent_from_the_off_loopback_listener() {
    let listen = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)), 0);
    let bound = bind_operator_listener(listen)
        .await
        .unwrap_or_else(|error| unreachable!("bind: {error}"));
    let bound = bound.unwrap_or_else(|| unreachable!("an off-loopback listen address binds one"));
    assert!(
        bound
            .local_addr()
            .unwrap_or_else(|error| unreachable!("addr: {error}"))
            .ip()
            .is_loopback()
    );

    let (tailnet, operator, _directory) = split_listeners(listen).await;
    for path in [
        "/v1/operator/allocations",
        "/v1/operator/status",
        "/v1/operator/reap",
        "/v1/operator/hot",
    ] {
        let response = tailnet
            .clone()
            .oneshot(from_loopback(
                Request::get(path)
                    .body(Body::empty())
                    .unwrap_or_else(|error| unreachable!("request: {error}")),
            ))
            .await
            .unwrap_or_else(|error| unreachable!("response: {error}"));
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "{path} is reachable from the tailnet listener"
        );
    }

    // The tailnet listener still serves the public surface.
    let health = tailnet
        .oneshot(from_loopback(
            Request::get("/healthz")
                .body(Body::empty())
                .unwrap_or_else(|error| unreachable!("request: {error}")),
        ))
        .await
        .unwrap_or_else(|error| unreachable!("response: {error}"));
    assert_eq!(health.status(), StatusCode::OK);

    let operator_listing = operator
        .oneshot(as_operator(
            Request::get("/v1/operator/allocations")
                .body(Body::empty())
                .unwrap_or_else(|error| unreachable!("request: {error}")),
            listen,
        ))
        .await
        .unwrap_or_else(|error| unreachable!("response: {error}"));
    assert_eq!(operator_listing.status(), StatusCode::OK);
}

/// Counts host listings, so a pass the reaper should not have made is visible.
/// A deleting sweep with no candidates lists exactly once: the prune and the
/// retirement both reason over the listing that pass already read.
#[derive(Debug, Default)]
struct CountingWorker {
    listings: std::sync::atomic::AtomicUsize,
}

#[async_trait]
impl AllocationWorker for CountingWorker {
    async fn run(
        &self,
        _allocation: Allocation,
        _profile: Profile,
        _reporter: AllocationReporter,
        _cancellation: CancellationToken,
    ) -> Result<(), WorkerError> {
        Ok(())
    }

    async fn cleanup(
        &self,
        _allocation: Allocation,
        _budget: CleanupBudget,
    ) -> Result<(), WorkerError> {
        Ok(())
    }

    async fn machines(&self) -> Result<Vec<flanforge_manager::HostMachine>, WorkerError> {
        self.listings
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        Ok(Vec::new())
    }
}

const LISTINGS_PER_SWEEP: usize = 1;

async fn reaper_fixture(
    hours: u64,
) -> (
    AllocationManager,
    Arc<ConfigHandle>,
    Arc<CountingWorker>,
    Arc<flanforge_config_model::Config>,
    tempfile::TempDir,
) {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let mut config = (*test_support::config(directory.path().to_path_buf())).clone();
    config.runtime.reap_interval_hours = hours;
    let config = Arc::new(config);
    let connection = flanforge_migrations::connect_and_migrate(&directory.path().join("state.db"))
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let store = Arc::new(SqliteAllocationStore::new(connection.clone()));
    let images = Arc::new(SqliteWarmImageStore::new(connection.clone()));
    let hot = Arc::new(SqliteHotGuestStore::new(connection));
    let worker = Arc::new(CountingWorker::default());
    let handle = ConfigHandle::new(Arc::clone(&config));
    let manager = AllocationManager::new(Arc::clone(&handle), store, images, hot, worker.clone());
    (manager, handle, worker, config, directory)
}

/// Keeps the runtime busy so the paused clock never auto-advances past the
/// point a test is still setting up. The bound stands in for wall time, so it
/// has to survive a sweep whose blocking-pool work is scheduled slowly under a
/// fully parallel test run.
async fn until_sweeps(worker: &CountingWorker, sweeps: usize) {
    for spins in 0..2_000_000_u64 {
        if spins.is_multiple_of(10_000) {
            // Let the paused clock creep so sqlx-internal timers can fire
            // without auto-advance jumping whole sleeps at once.
            tokio::time::advance(std::time::Duration::from_millis(1)).await;
        }
        if worker.listings.load(std::sync::atomic::Ordering::Acquire) >= sweeps * LISTINGS_PER_SWEEP
        {
            return;
        }
        tokio::task::yield_now().await;
    }
    unreachable!("the reaper did not sweep");
}

/// RUN-501: a disable written during the sleep stops the sweep instead of
/// costing one more destructive pass.
#[tokio::test]
async fn disabling_the_sweep_prevents_the_next_pass() {
    // The database opens under real time: sqlx's acquire timeout races a
    // paused clock's auto-advance. Only the sweep schedule needs pausing.
    let (manager, handle, worker, config, _directory) = reaper_fixture(168).await;
    tokio::time::pause();
    super::tasks::spawn_reaper(manager, Arc::clone(&handle), CancellationToken::new());
    until_sweeps(&worker, 1).await;

    let mut disabled = (*config).clone();
    disabled.runtime.reap_interval_hours = 0;
    handle
        .apply(Arc::new(disabled))
        .unwrap_or_else(|error| unreachable!("apply: {error}"));
    tokio::time::advance(std::time::Duration::from_hours(200)).await;
    for _ in 0..1_000 {
        tokio::task::yield_now().await;
    }

    assert_eq!(
        worker.listings.load(std::sync::atomic::Ordering::Acquire),
        LISTINGS_PER_SWEEP
    );
}

/// RUN-501: a shortened interval takes effect without waiting out the old one.
#[tokio::test]
async fn shortening_the_interval_does_not_wait_out_the_old_sleep() {
    let (manager, handle, worker, config, _directory) = reaper_fixture(168).await;
    tokio::time::pause();
    super::tasks::spawn_reaper(manager, Arc::clone(&handle), CancellationToken::new());
    until_sweeps(&worker, 1).await;

    let mut shortened = (*config).clone();
    shortened.runtime.reap_interval_hours = 1;
    handle
        .apply(Arc::new(shortened))
        .unwrap_or_else(|error| unreachable!("apply: {error}"));
    tokio::time::advance(std::time::Duration::from_hours(1)).await;
    until_sweeps(&worker, 2).await;
}

/// CORE-503: the stamp describes what was decoded, so a write that lands during
/// the reload is seen on the next tick instead of being recorded as applied.
#[tokio::test]
async fn a_write_during_a_reload_is_not_stamped_as_applied() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let path = directory.path().join("config.toml");
    let one_profile = flanforge_config::STARTER_CONFIG;
    let two_profiles = format!("{one_profile}\n# an edit that lands during the reload\n");
    tokio::fs::write(&path, one_profile)
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    let (stamp, decoded) =
        super::signals::read_stamped(&path, &flanforge_config::ConfigOverrides::default()).await;
    assert!(decoded.is_ok(), "{decoded:?}");
    tokio::fs::write(&path, &two_profiles)
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    assert_ne!(
        stamp,
        super::signals::file_stamp(&path).await,
        "the next tick must still see a change"
    );
}

/// CORE-503: the startup stamp is taken before the startup load, so an edit
/// written while recovery runs is not skipped.
#[tokio::test]
async fn an_edit_written_during_startup_is_still_picked_up() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let path = directory.path().join("config.toml");
    tokio::fs::write(&path, flanforge_config::STARTER_CONFIG)
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    // Exactly the order `run_daemon` uses: stamp, then load, then recover.
    let stamp = super::signals::file_stamp(&path).await;
    let _config = flanforge_config::load_config(&path)
        .await
        .unwrap_or_else(|error| unreachable!("load: {error}"));
    tokio::fs::write(
        &path,
        format!(
            "{}\n# edited while recovery ran\n",
            flanforge_config::STARTER_CONFIG
        ),
    )
    .await
    .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    assert_ne!(stamp, super::signals::file_stamp(&path).await);
}

#[test]
fn daemon_accepts_only_the_target_native_backend() {
    #[cfg(target_os = "linux")]
    let (native, foreign) = (
        flanforge_config::LIBVIRT_STARTER_CONFIG,
        flanforge_config::STARTER_CONFIG,
    );
    #[cfg(target_os = "macos")]
    let (native, foreign) = (
        flanforge_config::STARTER_CONFIG,
        flanforge_config::LIBVIRT_STARTER_CONFIG,
    );
    let native =
        toml::from_str(native).unwrap_or_else(|error| unreachable!("native fixture: {error}"));
    let foreign =
        toml::from_str(foreign).unwrap_or_else(|error| unreachable!("foreign fixture: {error}"));
    assert!(super::open::ensure_target_backend(&native).is_ok());
    assert!(super::open::ensure_target_backend(&foreign).is_err());
}

#[tokio::test]
async fn stamped_reloads_reapply_the_startup_cli_layer() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let path = directory.path().join("config.toml");
    tokio::fs::write(&path, flanforge_config::STARTER_CONFIG)
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let overrides = flanforge_config::ConfigOverrides::new([("logging.level", "trace")]);
    let (_, config) = super::signals::read_stamped(&path, &overrides).await;
    assert_eq!(
        config
            .unwrap_or_else(|error| unreachable!("reload: {error}"))
            .logging
            .level,
        "trace"
    );
}

/// `BoundedListener` reaps any connection with a write gap past the head
/// deadline; every SSE stream must tick faster than that.
#[test]
fn sse_keep_alive_beats_the_listener_head_deadline() {
    assert!(flanforge_webui_routes::SSE_KEEP_ALIVE < super::run::HEAD_TIMEOUT);
}

fn managed_profile(mode: &str, cpu_count: u8) -> String {
    format!(
        "[managed]\nmode = \"{mode}\"\n[profiles.extra]\nrepository = \"owner/extra\"\n\
         template = \"flanforge-base\"\nrunner_label = \"extra\"\njob_name = \"build\"\n\
         allowed_workflows = [\"ci.yml\"]\nallowed_events = [\"push\"]\n\
         allowed_refs = [\"refs/heads/main\"]\ncpu_count = {cpu_count}\nmemory_mb = 8192\n\
         boot_timeout_seconds = 300\nidle_timeout_seconds = 600\njob_timeout_seconds = 3600\n\
         cleanup_timeout_seconds = 120\n"
    )
}

async fn extra_cpu_count(live: &std::path::Path) -> Option<u8> {
    let config = flanforge_config::load_config(live).await.ok()?;
    config
        .profiles
        .iter()
        .find(|(name, _)| name.as_str() == "extra")
        .map(|(_, profile)| profile.cpu_count)
}

async fn until_extra_cpu_count(live: &std::path::Path, wanted: u8) {
    for _ in 0..500 {
        if extra_cpu_count(live).await == Some(wanted) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    unreachable!("the managed config was not reconciled to cpu_count {wanted}");
}

/// A changed managed source applies without a restart; a broken one changes
/// nothing and the last good state stays.
#[tokio::test]
async fn the_managed_config_reloads_hot_and_a_broken_one_changes_nothing() {
    let (manager, directory) = manager_with(Arc::new(IdleWorker)).await;
    let live = directory.path().join("config.toml");
    tokio::fs::write(&live, flanforge_config::STARTER_CONFIG)
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let source_dir = directory.path().join("managed.d");
    std::fs::create_dir(&source_dir).unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let source = source_dir.join("profiles.toml");
    std::fs::write(&source, managed_profile("managed", 2))
        .unwrap_or_else(|error| unreachable!("{error}"));
    let shutdown = CancellationToken::new();
    super::managed::spawn_managed_reconcile(
        super::managed::ManagedLoop {
            live: live.clone(),
            managed: source_dir,
            reconciler: super::reconciler::Reconciler::default(),
            manager,
            handle: ConfigHandle::new(test_support::config(directory.path().to_path_buf())),
            events: Arc::new(flanforge_store::NullEventSink),
            reload_now: Arc::new(tokio::sync::Notify::new()),
            poll: Duration::from_millis(20),
        },
        shutdown.clone(),
    );

    until_extra_cpu_count(&live, 2).await;
    std::fs::write(&source, managed_profile("managed", 6))
        .unwrap_or_else(|error| unreachable!("{error}"));
    until_extra_cpu_count(&live, 6).await;
    std::fs::write(&source, "[managed]\nmode = ").unwrap_or_else(|error| unreachable!("{error}"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(extra_cpu_count(&live).await, Some(6));
    shutdown.cancel();
}

/// Plan mode never creates a live file; managed mode starts a fresh install.
#[tokio::test]
async fn startup_creates_a_missing_live_file_only_in_managed_mode() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let live = directory.path().join("config.toml");
    let source = directory.path().join("managed.toml");
    std::fs::write(
        &source,
        format!(
            "[managed]\nmode = \"plan\"\n{}",
            flanforge_config::STARTER_CONFIG
        ),
    )
    .unwrap_or_else(|error| unreachable!("{error}"));
    assert!(
        super::managed::reconcile_at_startup(&live, &source)
            .await
            .is_err()
    );

    std::fs::write(
        &source,
        format!(
            "[managed]\nmode = \"managed\"\n{}",
            flanforge_config::STARTER_CONFIG
        ),
    )
    .unwrap_or_else(|error| unreachable!("{error}"));
    super::managed::reconcile_at_startup(&live, &source)
        .await
        .unwrap_or_else(|error| unreachable!("startup: {error}"));
    assert!(flanforge_config::load_config(&live).await.is_ok());
}

/// The startup pass runs before `[logging]` applies, so its plan, its apply or
/// the managed config's standing is logged again once logging is configured.
#[tokio::test]
async fn the_startup_pass_is_logged_again_once_logging_applies() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let live = directory.path().join("config.toml");
    tokio::fs::write(&live, flanforge_config::STARTER_CONFIG)
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let source = directory.path().join("managed.toml");
    let starts: [(&str, &[&str]); 3] = [
        (
            "plan",
            &["managed config plan: would change", "nothing applied"],
        ),
        ("managed", &["managed config applied: ", "profiles=1"]),
        ("managed", &["managed config is in force", "profiles=1"]),
    ];
    for (mode, expected) in starts {
        std::fs::write(&source, managed_profile(mode, 2))
            .unwrap_or_else(|error| unreachable!("{error}"));
        let reconciler = super::managed::reconcile_at_startup(&live, &source)
            .await
            .unwrap_or_else(|error| unreachable!("startup: {error}"));
        let ((), logged) = test_support::capture_logs(|| reconciler.log_latest());
        for line in expected {
            assert!(
                logged.contains(line),
                "{mode} start: {line} missing from {logged}"
            );
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn startup_seeds_admin_once_and_rejects_an_oidc_collision() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    use super::bootstrap::ensure_initial_admin;
    use flanforge_orm::UserService;

    let directory = tempfile::tempdir()?;
    let database =
        flanforge_migrations::connect_and_migrate(&directory.path().join("users.db")).await?;
    let users = UserService::new(database);
    let password = directory.path().join("initial");
    std::fs::write(&password, "a test password\r\n")?;
    std::fs::set_permissions(&password, std::fs::Permissions::from_mode(0o600))?;
    let (first, second) = tokio::join!(
        ensure_initial_admin(&users, &password),
        ensure_initial_admin(&users, &password)
    );
    first?;
    second?;
    let (account, hash) = users
        .find_credentials("admin")
        .await?
        .ok_or_else(|| anyhow::anyhow!("account missing"))?;
    let hash = hash.ok_or_else(|| anyhow::anyhow!("credential missing"))?;
    assert!(flanforge_webui_auth::verify_password(
        "a test password",
        &hash
    ));

    std::fs::remove_file(&password)?;
    ensure_initial_admin(&users, &password).await?;
    assert_eq!(
        users.find_credentials("admin").await?,
        Some((account.clone(), Some(hash)))
    );
    users.delete(account.id).await?;
    users
        .provision_oidc_user("example-subject", "admin")
        .await?;
    let refused = ensure_initial_admin(&users, &password).await;
    assert!(refused.is_err_and(|e| e.to_string().contains("password-backed")));
    Ok(())
}

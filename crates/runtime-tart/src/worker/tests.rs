use std::{io::Write, os::unix::fs::OpenOptionsExt, path::Path, sync::Arc, time::Duration};

use flanforge_config_model::Profile;
use flanforge_core::{
    AllocationId, AllocationOrigin, AllocationState, BaseFingerprint, WarmImageRecord,
    WarmImageState,
};
use flanforge_forgejo::ForgejoClient;
use flanforge_identifiers::VmName;
use flanforge_manager::{AllocationWorker, CleanupBudget};
use flanforge_runtime::shell_quote;
use flanforge_test_support as support;
use flanforge_wire::WarmImageReapMode;
use tokio_util::sync::CancellationToken;

use super::FlanForgeWorker;

struct Fixture {
    worker: FlanForgeWorker,
    record: WarmImageRecord,
    profile: Profile,
    log: std::path::PathBuf,
    _directory: tempfile::TempDir,
}

impl Fixture {
    fn new(machines: &str) -> Self {
        let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
        let (script, log) = crate::tests::fake_tart(&directory, machines);
        let mut config = (*support::warm_config(directory.path().into())).clone();
        config
            .runtime
            .tart_mut()
            .unwrap_or_else(|| unreachable!())
            .path = script;
        let forgejo = ForgejoClient::new(Arc::new(config.forgejo.clone()), "token".into())
            .unwrap_or_else(|error| unreachable!("{error}"));
        Self {
            worker: FlanForgeWorker::new(&config, forgejo),
            record: WarmImageRecord {
                profile: support::profile_name(),
                warm_template: VmName::new("project-warm")
                    .unwrap_or_else(|error| unreachable!("{error}")),
                generation: 2,
                base_fingerprint: BaseFingerprint::new("aa01")
                    .unwrap_or_else(|error| unreachable!("{error}")),
                produced_by: AllocationId::new(),
                produced_at_unix: 1,
                state: WarmImageState::Promoted,
                previous: None,
            },
            profile: support::warm_profile(),
            log,
            _directory: directory,
        }
    }

    fn mutations(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
}

#[tokio::test]
async fn oldest_reaps_previous_and_preserves_current() {
    let fixture = Fixture::new(
        r#"[{"Name":"project-warm.previous","State":"stopped"},{"Name":"project-warm","State":"stopped"}]"#,
    );
    let result = fixture
        .worker
        .reap_warm(
            &fixture.record,
            Some(&fixture.profile),
            WarmImageReapMode::Oldest,
        )
        .await
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert!(!result.is_current_removed);
    assert!(!result.is_empty);
    assert_eq!(result.retired.len(), 1);
    assert_eq!(fixture.mutations(), "delete project-warm.previous\n");
}

#[tokio::test]
async fn all_preserves_running_previous_without_preserving_unused_current() {
    let fixture = Fixture::new(
        r#"[{"Name":"project-warm.previous","State":"running"},{"Name":"project-warm","State":"stopped"}]"#,
    );
    let result = fixture
        .worker
        .reap_warm(
            &fixture.record,
            Some(&fixture.profile),
            WarmImageReapMode::All,
        )
        .await
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert!(result.is_current_removed);
    assert!(!result.is_empty);
    assert_eq!(
        result.retired.iter().filter(|item| item.is_deleted).count(),
        1
    );
    assert_eq!(fixture.mutations(), "delete project-warm\n");
}

#[tokio::test]
async fn oldest_skips_running_oldest_without_deleting_a_newer_image() {
    let fixture = Fixture::new(
        r#"[{"Name":"project-warm.previous","State":"running"},{"Name":"project-warm","State":"stopped"}]"#,
    );
    let result = fixture
        .worker
        .reap_warm(&fixture.record, None, WarmImageReapMode::Oldest)
        .await
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert!(!result.is_current_removed);
    assert!(result.retired.iter().all(|item| !item.is_deleted));
    assert!(
        fixture.mutations().is_empty(),
        "not empty: {:?}",
        fixture.mutations()
    );
    assert!(
        fixture
            .worker
            .tart
            .ensure_retention_idle(
                &fixture.record.warm_template,
                &fixture
                    .record
                    .previous_name()
                    .unwrap_or_else(|error| unreachable!("{error}")),
            )
            .await
            .is_err(),
        "promotion must stop before staging authority while previous is running"
    );
}

#[tokio::test]
async fn oldest_reaps_current_when_it_is_the_only_image() {
    let fixture = Fixture::new(r#"[{"Name":"project-warm","State":"stopped"}]"#);
    let result = fixture
        .worker
        .reap_warm(&fixture.record, None, WarmImageReapMode::Oldest)
        .await
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert!(result.is_current_removed);
    assert!(result.is_empty);
    assert_eq!(fixture.mutations(), "delete project-warm\n");
}

#[tokio::test]
async fn configured_cold_template_is_never_reaped() {
    let mut fixture = Fixture::new(r#"[{"Name":"project-warm","State":"stopped"}]"#);
    fixture.profile.template = fixture.record.warm_template.clone();
    assert!(
        fixture
            .worker
            .reap_warm(
                &fixture.record,
                Some(&fixture.profile),
                WarmImageReapMode::All
            )
            .await
            .is_err()
    );
    assert!(
        fixture.mutations().is_empty(),
        "not empty: {:?}",
        fixture.mutations()
    );
}

/// A reused machine still joins the tailnet as a new node, through the
/// privileged account, before anything registers a runner on it.
#[tokio::test]
async fn a_hot_claim_joins_the_tailnet_before_it_registers() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let state = directory.path();
    let bin = fake_bin(state);
    let tart = support::executable(
        &bin,
        "tart",
        "if [ \"$1\" = ip ]; then printf '127.0.0.1\\n'; fi\n",
    );
    let ssh_log = state.join("ssh.log");
    let ssh = support::executable(
        &bin,
        "ssh",
        &format!(
            "printf '%s\\n' \"$*\" >> {}\n/bin/cat > /dev/null\ncase \"$*\" in *' prunner@'*) exit 1 ;; esac\n",
            shell_quote(&ssh_log.to_string_lossy())
        ),
    );
    let mut config = (*support::config(state.into())).clone();
    config
        .runtime
        .tart_mut()
        .unwrap_or_else(|| unreachable!())
        .path = tart;
    config.runtime.ssh_path = ssh;
    let key = state.join("tailscale-key");
    private_file(&key, "headscale-preauth-secret-value\n");
    config.tailscale.enabled = true;
    config.tailscale.preauth_key_file = Some(key);
    config.tailscale.login_server = "https://headscale.example".parse().ok();
    private_file(
        &config.forgejo.registration_tokens_path(),
        r#"{"owner/project": "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG"}"#,
    );
    let config = Arc::new(config);
    let forgejo = ForgejoClient::new(Arc::new(config.forgejo.clone()), "token".into())
        .unwrap_or_else(|error| unreachable!("{error}"));
    let (manager, mut allocation, reporter) =
        crate::tests::reporting_allocation(&config, &directory, &[]).await;
    // The manager moves every hot claim to `Preparing` before `run`.
    reporter
        .transition(AllocationState::Preparing)
        .await
        .unwrap_or_else(|error| unreachable!("preparing: {error}"));
    let pooled =
        VmName::new("ci-hot-project-0123456789ab").unwrap_or_else(|error| unreachable!("{error}"));
    allocation.origin = AllocationOrigin::HotReuse {
        vm_name: pooled.clone(),
        jobs_served: 1,
        booted_at_unix: 1_755_324_251,
    };
    let id = allocation.id;
    let worker = FlanForgeWorker::new(&config, forgejo);
    // The key the machine booted with outlives the job that booted it.
    worker
        .host_keys
        .ensure_created(&pooled)
        .await
        .unwrap_or_else(|error| unreachable!("pin: {error}"));

    let result = worker
        .run(
            allocation,
            support::profile(),
            reporter,
            CancellationToken::new(),
        )
        .await;

    assert_eq!(
        result.map_err(|error| error.to_string()),
        Err(
            "guest Tailscale bootstrap failed at guest command execution (exit Some(1))".to_owned()
        )
    );
    let logged = std::fs::read_to_string(&ssh_log).unwrap_or_default();
    assert!(logged.contains(" prunner@127.0.0.1 "), "{logged}");
    assert!(
        logged.contains("HostKeyAlias=flanforge-ci-hot-project-0123456789ab"),
        "{logged}"
    );
    let recorded = manager
        .get_authorized(id, &support::claims())
        .await
        .map_or_else(
            |error| unreachable!("fixture: {error}"),
            |allocation| allocation.state,
        );
    assert_eq!(recorded, AllocationState::Preparing);
}

/// A pool machine whose pin is gone is never reached with the template's key
/// or any other: the claim fails before a single connection.
#[tokio::test]
async fn a_hot_claim_without_its_pin_is_refused_before_any_connection() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let state = directory.path();
    let (config, _tart_log, ssh_log) = booting_config(state, true);
    let (_manager, mut allocation, reporter) =
        crate::tests::reporting_allocation(&config, &directory, &[AllocationState::Preparing])
            .await;
    allocation.origin = AllocationOrigin::HotReuse {
        vm_name: VmName::new("ci-hot-project-0123456789ab")
            .unwrap_or_else(|error| unreachable!("{error}")),
        jobs_served: 1,
        booted_at_unix: 1_755_324_251,
    };
    let result = worker_for(&config)
        .run(
            allocation,
            support::profile(),
            reporter,
            CancellationToken::new(),
        )
        .await;
    assert_eq!(
        result.map_err(|error| error.to_string()),
        Err("the guest has no pinned host key, so it is not trusted".to_owned())
    );
    assert!(!ssh_log.exists(), "a connection was attempted");
}

/// The boot hands the guest a key generated for this machine alone, over a
/// read-only share, and every connection accepts only that key's pin.
#[tokio::test]
async fn a_booted_machine_is_reached_only_through_the_key_generated_for_it() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let state = directory.path();
    let (config, tart_log, ssh_log) = booting_config(state, true);
    let (session, allocation, worker) = booted(&config, &directory).await;
    let key = state
        .join("tart/host-keys")
        .join(allocation.vm_name.as_str());
    assert!(session.is_allocation_pinned());
    let started = std::fs::read_to_string(&tart_log).unwrap_or_default();
    assert!(
        started.lines().any(|line| line
            == format!(
                "run {} --no-graphics --net-softnet --dir={}/share:ro,tag=flanforge-host-key",
                allocation.vm_name,
                key.display()
            )),
        "{started}"
    );
    let connected = std::fs::read_to_string(&ssh_log).unwrap_or_default();
    for option in [
        "StrictHostKeyChecking=yes".to_owned(),
        format!("UserKnownHostsFile=\"{}/known_hosts\"", key.display()),
        format!("HostKeyAlias=flanforge-{}", allocation.vm_name),
    ] {
        assert!(connected.contains(&option), "{option}: {connected}");
    }
    assert!(!connected.contains("/private/known_hosts"), "{connected}");

    // The key goes with the machine.
    worker
        .cleanup(allocation, CleanupBudget::allow(Duration::from_secs(10)))
        .await
        .unwrap_or_else(|error| unreachable!("cleanup: {error}"));
    assert!(!key.exists());
}

/// Verification off is the operator's choice: no key is made, nothing is
/// shared, and the session is the configured one.
#[tokio::test]
async fn with_verification_off_nothing_is_generated_or_shared() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let state = directory.path();
    let (config, tart_log, _ssh_log) = booting_config(state, false);
    let (session, allocation, _worker) = booted(&config, &directory).await;
    assert!(!session.is_allocation_pinned());
    let started = std::fs::read_to_string(&tart_log).unwrap_or_default();
    assert!(
        started
            .lines()
            .any(|line| line == format!("run {} --no-graphics --net-softnet", allocation.vm_name)),
        "{started}"
    );
    assert!(!state.join("tart/host-keys").exists());
}

/// No machine survives a restart into the next job, so startup drops every key.
#[tokio::test]
async fn startup_recovery_drops_every_host_key() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let (config, _, _) = booting_config(directory.path(), true);
    let worker = worker_for(&config);
    for name in ["ci-one", "ci-two"] {
        worker
            .host_keys
            .ensure_created(&VmName::new(name).unwrap_or_else(|error| unreachable!("{error}")))
            .await
            .unwrap_or_else(|error| unreachable!("pin: {error}"));
    }
    worker
        .ensure_recovered()
        .await
        .unwrap_or_else(|error| unreachable!("recover: {error}"));
    assert!(!directory.path().join("tart/host-keys").exists());
}

/// A Tart that clones, boots headless and reports an address, and an ssh that
/// logs its options and succeeds.
fn booting_config(
    state: &Path,
    is_verified: bool,
) -> (
    Arc<flanforge_config_model::Config>,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let tart_log = state.join("tart.log");
    let ssh_log = state.join("ssh.log");
    let log = shell_quote(&tart_log.to_string_lossy());
    let bin = fake_bin(state);
    let tart = support::executable(
        &bin,
        "tart",
        &format!(
            "case \"$1\" in\n  list) /usr/bin/printf '%s' '[{{\"Name\":\"flanforge-base\",\"State\":\"stopped\"}}]' ;;\n  ip) /usr/bin/printf '127.0.0.1\\n' ;;\n  run) /usr/bin/printf '%s\\n' \"$*\" >> {log}; exec sleep 30 ;;\n  *) /usr/bin/printf '%s\\n' \"$*\" >> {log} ;;\nesac\n"
        ),
    );
    let ssh = support::executable(
        &bin,
        "ssh",
        &format!(
            "printf '%s\\n' \"$*\" >> {}\n/bin/cat > /dev/null\n",
            shell_quote(&ssh_log.to_string_lossy())
        ),
    );
    let mut config = (*support::config(state.into())).clone();
    config
        .runtime
        .tart_mut()
        .unwrap_or_else(|| unreachable!())
        .path = tart;
    config.runtime.ssh_path = ssh;
    if let Some(ssh) = config.guest.ssh.as_mut() {
        ssh.verify_host_key = is_verified;
    }
    private_file(
        &config.forgejo.registration_tokens_path(),
        r#"{"owner/project": "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG"}"#,
    );
    (Arc::new(config), tart_log, ssh_log)
}

/// Fakes live apart from the state directory, whose `tart/` the daemon owns.
fn fake_bin(state: &Path) -> std::path::PathBuf {
    let bin = state.join("bin");
    std::fs::create_dir_all(&bin).unwrap_or_else(|error| unreachable!("{error}"));
    bin
}

fn worker_for(config: &flanforge_config_model::Config) -> FlanForgeWorker {
    let forgejo = ForgejoClient::new(Arc::new(config.forgejo.clone()), "token".into())
        .unwrap_or_else(|error| unreachable!("{error}"));
    FlanForgeWorker::new(config, forgejo)
}

/// Clones and boots one allocation, returning the session readiness passed on.
async fn booted(
    config: &Arc<flanforge_config_model::Config>,
    directory: &tempfile::TempDir,
) -> (
    flanforge_runtime::GuestSession,
    flanforge_core::Allocation,
    FlanForgeWorker,
) {
    let (_manager, mut allocation, reporter) =
        crate::tests::reporting_allocation(config, directory, &[AllocationState::Preparing]).await;
    let worker = worker_for(config);
    let (vm, session) = worker
        .prepare_vm(
            &mut allocation,
            &support::profile(),
            &reporter,
            &CancellationToken::new(),
            tokio::time::Instant::now() + Duration::from_secs(30),
            Duration::from_secs(10),
        )
        .await
        .unwrap_or_else(|error| unreachable!("boot: {error}"));
    drop(vm);
    (session, allocation, worker)
}

fn private_file(path: &Path, contents: &str) {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap_or_else(|error| unreachable!("{}: {error}", path.display()));
    file.write_all(contents.as_bytes())
        .unwrap_or_else(|error| unreachable!("{}: {error}", path.display()));
}

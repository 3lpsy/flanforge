use std::{
    fs::{DirBuilder, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use flanforge_config_model::{Config, LibvirtConfig, RuntimeBackendConfig};
use flanforge_core::{Allocation, AllocationMode, AllocationOrigin, AllocationState};
use flanforge_identifiers::{RunnerLabel, VmName};
use flanforge_libvirt_wire::{Artifact, BaseImageManifest, OwnershipManifest, PublishedBase};
use flanforge_manager::{AllocationWorker, CleanupBudget, ReapAuthorization, ReapRequest};
use flanforge_runtime::{GuestExit, GuestOutput, RunnerRegistration};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    image::publish,
    manifest::{ServiceInstance, allocation_dir, cleanup_path, path, save},
};

use super::{
    super::{LibvirtWorker, run::tests::requested_allocation},
    gate::ensure_clean,
};

const DOMAIN: &str = "ci-libvirt-hot-1";

/// Cleanup must leave a pool machine, and the durable authority a later
/// eviction reads, exactly where they are — whether the pool took this
/// allocation's guest or this allocation reused someone else's.
#[tokio::test]
async fn a_pooled_guest_and_its_ownership_authority_survive_cleanup() {
    let fixture = Fixture::new();
    let worker = fixture.worker();
    let vm_name = vm_name();
    let cloned = fixture.allocation(AllocationOrigin::Cloned);

    worker.hot.ensure_claimed(&vm_name).await;
    let _ = worker.cleanup(cloned.clone(), budget()).await;
    assert!(
        fixture.requests().is_empty(),
        "a guest the pool claimed was handed to the hypervisor for deletion"
    );
    fixture.assert_authority_intact();

    // A machine this allocation only borrowed is the pool's for the same
    // reason, and the claim set is not what proves it.
    worker.hot.release(&vm_name).await;
    let reused = fixture.allocation(AllocationOrigin::HotReuse {
        vm_name: vm_name.clone(),
        jobs_served: 3,
        booted_at_unix: 1_755_324_251,
    });
    let _ = worker.cleanup(reused, budget()).await;
    assert!(
        fixture.requests().is_empty(),
        "not empty: {:?}",
        fixture.requests()
    );
    fixture.assert_authority_intact();

    // The control: with no claim and no reuse, the guest is this allocation's
    // own and cleanup destroys it.
    let _ = worker.cleanup(cloned, budget()).await;
    assert!(
        fixture
            .requests()
            .iter()
            .any(|request| request.contains("\"operation\":\"cleanup\"")),
        "an unpooled guest was never handed to the hypervisor for deletion"
    );
}

/// Forgejo removes every ephemeral runner itself, so neither cleanup nor a
/// reap calls it, and an unreachable Forgejo can never stall a teardown.
#[tokio::test]
async fn cleanup_and_reaping_make_no_forgejo_request() {
    let fixture = Fixture::new();
    let (forgejo, connections) = counting_forgejo().await;
    let mut worker = fixture.worker();
    worker.registration = RunnerRegistration::new(forgejo);
    let mut cloned = fixture.allocation(AllocationOrigin::Cloned);
    cloned.set_runner_id(73);

    worker.hot.ensure_claimed(&vm_name()).await;
    worker
        .cleanup(cloned.clone(), budget())
        .await
        .unwrap_or_else(|error| unreachable!("pooled cleanup: {error}"));
    worker.hot.release(&vm_name()).await;
    worker
        .delete_vm(ReapRequest {
            name: &vm_name(),
            authorization: &ReapAuthorization::Record(cloned.id),
            profile: None,
            record: None,
            reserved: &std::collections::BTreeSet::new(),
            budget: budget(),
        })
        .await
        .unwrap_or_else(|error| unreachable!("reap: {error}"));
    // The reap left a tombstone, so this cleanup is the terminal-commit retry.
    worker
        .cleanup(cloned, budget())
        .await
        .unwrap_or_else(|error| unreachable!("cleanup retry: {error}"));

    assert!(
        fixture
            .requests()
            .iter()
            .any(|request| request.contains("\"operation\":\"cleanup\""))
    );
    assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// A Forgejo stand-in that counts every connection and answers none.
async fn counting_forgejo() -> (
    flanforge_forgejo::ForgejoClient,
    Arc<std::sync::atomic::AtomicUsize>,
) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap_or_else(|error| unreachable!("listener: {error}"));
    let address = listener
        .local_addr()
        .unwrap_or_else(|error| unreachable!("listener: {error}"));
    let connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&connections);
    tokio::spawn(async move {
        while listener.accept().await.is_ok() {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    });
    let mut config = flanforge_test_support::config(PathBuf::from("/unused"))
        .forgejo
        .clone();
    let pointed = config.api_url.set_scheme("http").is_ok()
        && config.api_url.set_host(Some("127.0.0.1")).is_ok()
        && config.api_url.set_port(Some(address.port())).is_ok();
    assert!(pointed, "the fixture URL cannot point at the listener");
    let client = flanforge_forgejo::ForgejoClient::new(Arc::new(config), "token".into())
        .unwrap_or_else(|error| unreachable!("client: {error}"));
    (client, connections)
}

/// The gate passes on one shape only. Everything else names where the reset
/// stopped, because the guest is the one thing a hot machine's previous job
/// could have influenced.
#[test]
fn the_recycle_gate_passes_only_on_a_zero_exit_and_a_clean_verdict() {
    let clean = ensure_clean(&GuestOutput::new(
        GuestExit::Code(0),
        report(true, "clean", "clean", ""),
        false,
    ));
    assert_eq!(clean.map(|verdict| verdict.free_mb()).ok(), Some(42_000));

    for (output, expected, reason) in [
        (
            GuestOutput::new(
                GuestExit::Code(1),
                report(true, "clean", "clean", ""),
                false,
            ),
            "the recycle gate failed at clean",
            "a non-zero exit outranks a clean claim",
        ),
        (
            GuestOutput::new(
                GuestExit::Code(0),
                report(false, "disk", "low", "3 MiB free"),
                false,
            ),
            "the recycle gate failed at disk (low): 3 MiB free",
            "an unclean verdict names its gate",
        ),
        (
            GuestOutput::new(
                GuestExit::Signal(9),
                report(true, "clean", "clean", ""),
                false,
            ),
            "terminated by a signal",
            "a killed gate reached no verdict",
        ),
        (
            GuestOutput::new(GuestExit::Code(0), report(true, "clean", "clean", ""), true),
            "oversized",
            "a truncated report is a prefix, not a verdict",
        ),
        (
            GuestOutput::new(GuestExit::Code(0), b"not json".to_vec(), false),
            "(gate exit 0)",
            "a malformed report carries the exit that produced it",
        ),
    ] {
        let Err(error) = ensure_clean(&output) else {
            unreachable!("the recycle gate passed: {reason}");
        };
        assert!(error.to_string().contains(expected), "{reason}");
    }
}

fn report(is_clean: bool, gate: &str, state: &str, detail: &str) -> Vec<u8> {
    format!(
        "{{\"schema\":1,\"contract\":1,\"clean\":{is_clean},\"gate\":\"{gate}\",\
         \"state\":\"{state}\",\"detail\":\"{detail}\",\"free_mb\":42000,\"skew_seconds\":0,\
         \"job_account\":{{\"name\":\"runner\",\"uid\":1000}}}}"
    )
    .into_bytes()
}

fn vm_name() -> VmName {
    VmName::new(DOMAIN).unwrap_or_else(|error| unreachable!("fixture: {error}"))
}

fn budget() -> CleanupBudget {
    CleanupBudget::allow(Duration::from_secs(30))
}

/// One allocation's durable ownership authority, and a helper process that
/// records every request rather than talking to a hypervisor.
struct Fixture {
    directory: tempfile::TempDir,
    helper: PathBuf,
    allocation: Allocation,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("state: {error}"));
        let log = directory.path().join("requests.log");
        let helper = flanforge_test_support::executable(
            directory.path(),
            "helper",
            &format!(
                "cat >> '{log}'\necho >> '{log}'\nprintf '{{\"result\":\"unit\"}}'\n",
                log = log.display()
            ),
        );
        let allocation = Allocation::new(
            flanforge_test_support::request(),
            vm_name(),
            RunnerLabel::new("flanforged-1")
                .unwrap_or_else(|error| unreachable!("fixture: {error}")),
            AllocationMode::Cold,
            flanforge_test_support::size(),
        );
        write_authority(directory.path(), allocation.id.into_uuid());
        Self {
            directory,
            helper,
            allocation,
        }
    }

    fn worker(&self) -> LibvirtWorker {
        LibvirtWorker::with_helper(self.directory.path(), self.helper.clone())
    }

    fn allocation(&self, origin: AllocationOrigin) -> Allocation {
        let mut allocation = self.allocation.clone();
        allocation.origin = origin;
        allocation.set_vm_created();
        allocation
    }

    /// Every request the helper was handed since the last call.
    fn requests(&self) -> Vec<String> {
        let log = self.directory.path().join("requests.log");
        let Ok(contents) = std::fs::read_to_string(&log) else {
            return Vec::new();
        };
        let _ = std::fs::remove_file(&log);
        contents
            .lines()
            .filter(|line| !line.is_empty())
            .map(ToOwned::to_owned)
            .collect()
    }

    fn assert_authority_intact(&self) {
        let state = self.directory.path();
        let allocation_id = self.allocation.id.into_uuid();
        assert!(path(state, allocation_id).is_file());
        assert!(
            allocation_dir(state, allocation_id)
                .join("known_hosts")
                .is_file()
        );
        assert!(!cleanup_path(state, allocation_id).exists());
    }
}

/// The ownership manifest and host-key anchor a hot guest's later claims and
/// its eviction both read.
fn write_authority(state_dir: &Path, allocation_id: Uuid) {
    let instance = ServiceInstance::load_or_create(state_dir)
        .unwrap_or_else(|error| unreachable!("instance: {error}"));
    let directory = allocation_dir(state_dir, allocation_id);
    let mut builder = DirBuilder::new();
    builder.mode(0o700).recursive(true);
    builder
        .create(&directory)
        .unwrap_or_else(|error| unreachable!("directory: {error}"));
    let artifact_id = Uuid::new_v4();
    let manifest = OwnershipManifest::new(
        allocation_id,
        instance.id(),
        DOMAIN.to_owned(),
        Uuid::new_v4(),
        "02:01:02:03:04:05".to_owned(),
        Artifact::new(format!("root-{artifact_id}.qcow2")),
        Artifact::new(format!("seed-{artifact_id}.img")),
        "flanforge".to_owned(),
        directory.join("known_hosts"),
        1,
    );
    save(&manifest, &path(state_dir, allocation_id))
        .unwrap_or_else(|error| unreachable!("manifest: {error}"));
    let mut known_hosts = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(directory.join("known_hosts"))
        .unwrap_or_else(|error| unreachable!("known hosts: {error}"));
    known_hosts
        .write_all(b"flanforge-guest ssh-ed25519 AAAA\n")
        .unwrap_or_else(|error| unreachable!("known hosts: {error}"));
    known_hosts
        .sync_all()
        .unwrap_or_else(|error| unreachable!("known hosts: {error}"));
}

/// RUN-746: the gate resolves profiles from the live reload feed, so a
/// profile added after `open` claims its pool machines instead of failing
/// them into eviction.
#[tokio::test]
async fn the_recycle_gate_sees_a_profile_added_by_a_reload() {
    let fixture = Fixture::new();
    let (worker, reloads) =
        LibvirtWorker::with_helper_watching(fixture.directory.path(), fixture.helper.clone());
    let added = flanforge_identifiers::ProfileName::new("added-later")
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    assert!(worker.hot_template(&added).is_err());

    let mut updated = flanforge_test_support::config(fixture.directory.path().to_path_buf())
        .as_ref()
        .clone();
    let mut profile = flanforge_test_support::profile();
    profile.template =
        VmName::new("ci-added-template").unwrap_or_else(|error| unreachable!("fixture: {error}"));
    updated.profiles.insert(added.clone(), profile);
    reloads.send_replace(std::sync::Arc::new(updated));

    let template = worker
        .hot_template(&added)
        .unwrap_or_else(|error| unreachable!("template: {error}"));
    assert_eq!(template.as_str(), "ci-added-template");
}

/// A reused machine still joins the tailnet as a new node, through the
/// privileged account, before anything registers a runner on it. The join uses
/// the settings the worker opened with: a reload of them waits for a restart.
#[tokio::test]
async fn a_hot_claim_joins_the_tailnet_before_it_registers() {
    let fixture = Fixture::new();
    let state = fixture.directory.path();
    let helper = flanforge_test_support::executable(
        state,
        "helper",
        "cat > /dev/null\nprintf '{\"result\":\"address\",\"value\":\"127.0.0.1\"}'\n",
    );
    publish_base(state);
    let ssh_log = state.join("ssh.log");
    let ssh = flanforge_test_support::executable(
        state,
        "ssh",
        &format!(
            "printf '%s\\n' \"$*\" >> '{}'\n/bin/cat > /dev/null\ncase \"$*\" in *' prunner@'*) exit 1 ;; esac\n",
            ssh_log.display()
        ),
    );
    let base = flanforge_test_support::config(state.to_path_buf());
    let opened = Arc::new(joining_config(&base, ssh, state));
    let (worker, reloads) = LibvirtWorker::with_helper_opened(state, helper, Arc::clone(&opened));
    let mut reloaded = opened.as_ref().clone();
    reloaded.tailscale.enabled = false;
    reloaded.runtime.ssh_path = state.join("reloaded-ssh");
    reloads.send_replace(Arc::new(reloaded));
    let (manager, mut allocation, reporter) = requested_allocation(&base, state).await;
    // The manager moves every hot claim to `Preparing` before `run`.
    reporter
        .transition(AllocationState::Preparing)
        .await
        .unwrap_or_else(|error| unreachable!("preparing: {error}"));
    allocation.origin = AllocationOrigin::HotReuse {
        vm_name: vm_name(),
        jobs_served: 1,
        booted_at_unix: 1_755_324_251,
    };
    let id = allocation.id;

    let result = worker
        .run(
            allocation,
            flanforge_test_support::profile(),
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
    let recorded = manager
        .get_authorized(id, &flanforge_test_support::claims())
        .await
        .map_or_else(
            |error| unreachable!("fixture: {error}"),
            |allocation| allocation.state,
        );
    assert_eq!(recorded, AllocationState::Preparing);
}

/// The fixture configuration on libvirt with `[tailscale]` on, a served
/// repository, and `ssh` pointed at a fake.
fn joining_config(base: &Config, ssh: PathBuf, state_dir: &Path) -> Config {
    let mut config = base.clone();
    config.runtime.backend = RuntimeBackendConfig::Libvirt(LibvirtConfig::default());
    config.runtime.ssh_path = ssh;
    let key = state_dir.join("tailscale-key");
    private_file(&key, "headscale-preauth-secret-value\n");
    config.tailscale.enabled = true;
    config.tailscale.preauth_key_file = Some(key);
    config.tailscale.login_server = "https://headscale.example".parse().ok();
    private_file(
        &config.forgejo.registration_tokens_path(),
        r#"{"owner/project": "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG"}"#,
    );
    config
}

fn private_file(path: &Path, contents: &str) {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap_or_else(|error| unreachable!("{}: {error}", path.display()));
    file.write_all(contents.as_bytes())
        .unwrap_or_else(|error| unreachable!("{}: {error}", path.display()));
}

/// The fixture profile's template, published from the template build's own
/// manifest fixture so the claim reads a real guest contract.
fn publish_base(state_dir: &Path) {
    let manifest = BaseImageManifest::parse(include_bytes!(
        "../../../../../templates/libvirt/tests/fixtures/image-manifest.json"
    ))
    .unwrap_or_else(|error| unreachable!("manifest: {error}"));
    let publication = PublishedBase::new(
        "flanforge-base".to_owned(),
        "flanforge".to_owned(),
        "flanforge-base-aabbcc.qcow2".to_owned(),
        "/pool/flanforge-base-aabbcc.qcow2".to_owned(),
        manifest,
    )
    .unwrap_or_else(|error| unreachable!("publication: {error}"));
    publish(&state_dir.join("images"), &publication)
        .unwrap_or_else(|error| unreachable!("publish: {error}"));
}

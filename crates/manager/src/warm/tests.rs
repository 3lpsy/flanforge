use std::sync::Arc;

use async_trait::async_trait;
use flanforge_config_model::{Config, Profile};
use flanforge_core::{
    Allocation, AllocationMode, AllocationState, BaseFingerprint, CloneKind, CloneSource,
    FallbackReason, RequestOptions, WarmGeneration, WarmImageRecord, WarmImageState,
};
use flanforge_identifiers::{RepositoryName, RunnerLabel, VmName};
use tokio_util::sync::CancellationToken;

use flanforge_store::{AllocationStore, HotGuestStore, NullEventSink, WarmImageStore};
use flanforge_test_support as test_support;

use super::{
    super::{
        AllocationManager, AllocationReporter, AllocationWorker, BranchProtection, CleanupBudget,
        ConfigHandle, HostMachine, MachineOwnership, MachineState, ManagerError,
        NoBranchProtection, WorkerError,
    },
    retention_plan,
};

use crate::tests::{UnavailableWarmImageStore, await_terminal};
use flanforge_orm::{SqliteAllocationStore, SqliteHotGuestStore, SqliteWarmImageStore};

/// A worker that answers the host questions selection asks, and nothing else.
/// It counts its listings, so a redundant one is visible.
#[derive(Debug, Default)]
struct HostWorker {
    machines: Vec<HostMachine>,
    fingerprint: Option<BaseFingerprint>,
    listings: Arc<std::sync::atomic::AtomicUsize>,
    reap_outcome: Option<crate::WarmImageReapOutcome>,
    failure: Option<WorkerError>,
    /// Holds the failure until the allocation is cancelled, as a boot does.
    is_failing_on_cancel: bool,
}

impl HostWorker {
    fn new(machines: Vec<HostMachine>, fingerprint: Option<BaseFingerprint>) -> Self {
        Self {
            machines,
            fingerprint,
            listings: Arc::default(),
            reap_outcome: None,
            failure: None,
            is_failing_on_cancel: false,
        }
    }
}

#[async_trait]
impl AllocationWorker for HostWorker {
    async fn run(
        &self,
        _allocation: Allocation,
        _profile: Profile,
        reporter: AllocationReporter,
        cancellation: CancellationToken,
    ) -> Result<(), WorkerError> {
        if let Some(error) = &self.failure {
            reporter
                .transition(AllocationState::Preparing)
                .await
                .unwrap_or_else(|error| unreachable!("fixture: {error}"));
            reporter
                .transition(AllocationState::Booting)
                .await
                .unwrap_or_else(|error| unreachable!("fixture: {error}"));
            if self.is_failing_on_cancel {
                cancellation.cancelled().await;
            }
            return Err(error.clone());
        }
        Ok(())
    }

    async fn cleanup(
        &self,
        _allocation: Allocation,
        _budget: CleanupBudget,
    ) -> Result<(), WorkerError> {
        Ok(())
    }

    async fn machines(&self) -> Result<Vec<HostMachine>, WorkerError> {
        self.listings
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        Ok(self.machines.clone())
    }

    async fn reap_warm(
        &self,
        _record: &WarmImageRecord,
        _profile: Option<&Profile>,
        _mode: flanforge_wire::WarmImageReapMode,
    ) -> Result<crate::WarmImageReapOutcome, WorkerError> {
        self.reap_outcome
            .clone()
            .ok_or_else(|| WorkerError::new("reference proof unavailable"))
    }

    async fn base_fingerprint(&self, _template: &VmName) -> Option<BaseFingerprint> {
        self.fingerprint.clone()
    }
}

#[derive(Debug)]
struct UnavailableHostWorker;

#[async_trait]
impl AllocationWorker for UnavailableHostWorker {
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

    async fn machines(&self) -> Result<Vec<HostMachine>, WorkerError> {
        Err(WorkerError::new("host inventory unavailable"))
    }
}

fn fingerprint(value: &str) -> BaseFingerprint {
    BaseFingerprint::new(value).unwrap_or_else(|error| unreachable!("fixture: {error}"))
}

fn stopped(name: &str) -> HostMachine {
    HostMachine {
        state: MachineState::Stopped,
        ..running(name)
    }
}

fn running(name: &str) -> HostMachine {
    HostMachine {
        name: name.to_owned(),
        state: MachineState::Running,
        age_seconds: Some(10),
        size: None,
        ownership: MachineOwnership::Unknown,
    }
}

fn record(warm_template: &str, base: &str, generation: u64) -> WarmImageRecord {
    WarmImageRecord {
        profile: test_support::profile_name(),
        warm_template: VmName::new(warm_template)
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
        generation,
        base_fingerprint: fingerprint(base),
        produced_by: flanforge_core::AllocationId::new(),
        produced_at_unix: 1_755_324_251,
        state: WarmImageState::Promoted,
        previous: None,
    }
}

/// The half-written promotion: the record names the new generation and the new
/// base before the image under the name is either.
fn staging(record: WarmImageRecord) -> WarmImageRecord {
    WarmImageRecord {
        state: WarmImageState::Staging,
        ..record
    }
}

struct Fixture {
    manager: AllocationManager,
    images: Arc<dyn WarmImageStore>,
    _directory: tempfile::TempDir,
}

async fn fixture(config: Arc<Config>, worker: impl AllocationWorker + 'static) -> Fixture {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let store: Arc<dyn AllocationStore> = Arc::new(
        SqliteAllocationStore::open(&directory.path().join("state.db"))
            .await
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    let images: Arc<dyn WarmImageStore> = Arc::new(
        SqliteWarmImageStore::open(&directory.path().join("state.db"))
            .await
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    let hot: Arc<dyn HotGuestStore> = Arc::new(
        SqliteHotGuestStore::open(&directory.path().join("state.db"))
            .await
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    Fixture {
        manager: AllocationManager::new(
            ConfigHandle::new(config),
            store,
            images.clone(),
            hot,
            Arc::new(worker),
        ),
        images,
        _directory: directory,
    }
}

async fn fixture_with_image_store(
    config: Arc<Config>,
    worker: impl AllocationWorker + 'static,
    images: Arc<dyn WarmImageStore>,
) -> Fixture {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let store: Arc<dyn AllocationStore> = Arc::new(
        SqliteAllocationStore::open(&directory.path().join("state.db"))
            .await
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    let hot: Arc<dyn HotGuestStore> = Arc::new(
        SqliteHotGuestStore::open(&directory.path().join("state.db"))
            .await
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    Fixture {
        manager: AllocationManager::new(
            ConfigHandle::new(config),
            store,
            Arc::clone(&images),
            hot,
            Arc::new(worker),
        ),
        images,
        _directory: directory,
    }
}

fn warm_profile(config: &Config) -> Profile {
    config
        .profiles
        .values()
        .next()
        .cloned()
        .unwrap_or_else(|| unreachable!("fixture: profile"))
}

async fn selection(
    worker: impl AllocationWorker + 'static,
    stored: Option<WarmImageRecord>,
) -> super::source::SourceSelection {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(Arc::clone(&config), worker).await;
    if let Some(record) = stored {
        fixture
            .images
            .save(&record)
            .await
            .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    }
    fixture
        .manager
        .resolve_source(
            &test_support::profile_name(),
            &warm_profile(&config),
            AllocationMode::Warm,
        )
        .await
}

#[tokio::test]
async fn source_selection_falls_back_for_every_enumerated_reason() {
    let cold = test_support::config("/tmp/flanforge-warm".into());
    let undeclared = fixture(Arc::clone(&cold), HostWorker::default()).await;
    assert_eq!(
        undeclared
            .manager
            .resolve_source(
                &test_support::profile_name(),
                &warm_profile(&cold),
                AllocationMode::Warm,
            )
            .await
            .fallback_reason,
        Some(FallbackReason::NotDeclared)
    );

    let warm = HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("aa01")));
    for (worker, stored, expected) in [
        (
            HostWorker::new(Vec::new(), Some(fingerprint("aa01"))),
            None,
            FallbackReason::NoRecord,
        ),
        (
            HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("aa01"))),
            None,
            FallbackReason::Unclaimed,
        ),
        (
            HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("aa01"))),
            Some(record("project-elsewhere", "aa01", 1)),
            FallbackReason::Repointed,
        ),
        (
            HostWorker::new(Vec::new(), Some(fingerprint("aa01"))),
            Some(record("project-warm", "aa01", 1)),
            FallbackReason::Absent,
        ),
        (
            HostWorker::new(vec![running("project-warm")], Some(fingerprint("aa01"))),
            Some(record("project-warm", "aa01", 1)),
            FallbackReason::NotStopped,
        ),
        (
            HostWorker::new(vec![stopped("project-warm")], None),
            Some(record("project-warm", "aa01", 1)),
            FallbackReason::FingerprintUnavailable,
        ),
        (
            HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("bb02"))),
            Some(record("project-warm", "aa01", 1)),
            FallbackReason::StaleBase,
        ),
        (
            HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("aa01"))),
            Some(staging(record("project-warm", "aa01", 2))),
            FallbackReason::NotPromoted,
        ),
    ] {
        let source = selection(worker, stored).await;
        assert_eq!(source.fallback_reason, Some(expected));
        assert_eq!(source.kind, CloneKind::Template);
    }

    let promoted = selection(warm, Some(record("project-warm", "aa01", 1))).await;
    assert_eq!(promoted.kind, CloneKind::Warm);
    assert_eq!(promoted.fallback_reason, None);
    assert_eq!(promoted.warm_generation, Some(1));
}

#[tokio::test]
async fn source_selection_falls_back_when_image_authority_is_unavailable() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture_with_image_store(
        Arc::clone(&config),
        HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("aa01"))),
        Arc::new(UnavailableWarmImageStore),
    )
    .await;

    let source = fixture
        .manager
        .resolve_source(
            &test_support::profile_name(),
            &warm_profile(&config),
            AllocationMode::Warm,
        )
        .await;
    assert_eq!(source.kind, CloneKind::Template);
    assert_eq!(source.fallback_reason, Some(FallbackReason::Unclaimed));
}

#[tokio::test]
async fn source_selection_falls_back_when_host_inventory_is_unavailable() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(Arc::clone(&config), UnavailableHostWorker).await;
    fixture
        .images
        .save(&record("project-warm", "aa01", 1))
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    let source = fixture
        .manager
        .resolve_source(
            &test_support::profile_name(),
            &warm_profile(&config),
            AllocationMode::Warm,
        )
        .await;
    assert_eq!(source.kind, CloneKind::Template);
    assert_eq!(source.fallback_reason, Some(FallbackReason::Absent));
}

#[tokio::test]
async fn a_warm_boot_failure_quarantines_the_image_and_the_next_allocation_is_cold() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(
        Arc::clone(&config),
        HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("aa01"))),
    )
    .await;
    fixture
        .images
        .save(&record("project-warm", "aa01", 1))
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    fixture
        .manager
        .quarantine_warm(&test_support::profile_name(), "boot failed")
        .await;

    assert!(
        fixture
            .manager
            .is_warm_quarantined(&test_support::profile_name())
            .await
    );
    assert_eq!(
        fixture
            .manager
            .resolve_source(
                &test_support::profile_name(),
                &warm_profile(&config),
                AllocationMode::Warm,
            )
            .await
            .fallback_reason,
        Some(FallbackReason::Quarantined)
    );
}

#[tokio::test]
async fn regeneration_ignores_a_warm_request() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(
        Arc::clone(&config),
        HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("aa01"))),
    )
    .await;
    fixture
        .images
        .save(&record("project-warm", "aa01", 1))
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    let profile = warm_profile(&config);
    let source = fixture
        .manager
        .resolve_source(
            &test_support::profile_name(),
            &profile,
            AllocationMode::Regenerate,
        )
        .await;
    assert_eq!(source.name, profile.template);
    assert_eq!(source.kind, CloneKind::Template);
}

/// Forgejo's answer for every branch, recording which refs were asked about.
#[derive(Debug)]
struct FixedBranches {
    is_protected: bool,
    asked: std::sync::Mutex<Vec<String>>,
}

#[async_trait]
impl BranchProtection for FixedBranches {
    async fn branch_protection(&self, repository: &RepositoryName, git_ref: &str) -> Option<bool> {
        self.asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(format!("{repository} {git_ref}"));
        Some(self.is_protected)
    }
}

/// A manager on a fresh database whose profile declares a regeneration workflow.
async fn regeneration_manager(
    directory: &std::path::Path,
    branches: Arc<dyn BranchProtection>,
) -> AllocationManager {
    let mut config = (*test_support::warm_config(directory.to_path_buf())).clone();
    config.runtime.state_dir = directory.to_path_buf();
    // Off, so an unprotected branch boots a regeneration cold instead of being refused.
    for profile in config.profiles.values_mut() {
        profile.require_protected_ref = false;
    }
    let database = directory.join("state.db");
    let store: Arc<dyn AllocationStore> = Arc::new(
        SqliteAllocationStore::open(&database)
            .await
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    let images: Arc<dyn WarmImageStore> = Arc::new(
        SqliteWarmImageStore::open(&database)
            .await
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    let hot: Arc<dyn HotGuestStore> = Arc::new(
        SqliteHotGuestStore::open(&database)
            .await
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    AllocationManager::new_with_events(
        ConfigHandle::new(Arc::new(config)),
        store,
        images,
        hot,
        Arc::new(NullEventSink),
        branches,
        Arc::new(HostWorker::default()),
    )
}

/// The verified workflow claim decides the mode, never the request body.
#[tokio::test]
async fn a_regeneration_workflow_produces_a_regenerate_allocation_that_asked_for_warm() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let manager = regeneration_manager(directory.path(), Arc::new(NoBranchProtection)).await;

    let created = manager
        .create(
            test_support::request(),
            RequestOptions {
                warm: true,
                hot: flanforge_core::HotRequest::Untouched,
                ..RequestOptions::default()
            },
            &test_support::claims(),
        )
        .await
        .unwrap_or_else(|error| unreachable!("create: {error}"));
    assert_eq!(created.allocation.mode, AllocationMode::Regenerate);
    assert_eq!(
        created.allocation.source.map(|source| source.name),
        Some(test_support::profile().template)
    );
}

/// Forgejo signs `ref_protected` false even on a protected branch, so the
/// branch API's answer alone decides whether the run may produce the image.
#[tokio::test]
async fn a_regeneration_regenerates_only_on_a_branch_forgejo_protects() {
    let mut claims = test_support::claims();
    claims.ref_protected = "false".to_owned();
    for (is_protected, mode) in [
        (true, AllocationMode::Regenerate),
        (false, AllocationMode::Cold),
    ] {
        let directory =
            tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
        let branches = Arc::new(FixedBranches {
            is_protected,
            asked: std::sync::Mutex::default(),
        });
        let manager = regeneration_manager(directory.path(), branches.clone()).await;

        let created = manager
            .create(test_support::request(), RequestOptions::default(), &claims)
            .await
            .unwrap_or_else(|error| unreachable!("create: {error}"));
        assert_eq!(created.allocation.mode, mode, "protected: {is_protected}");
        assert_eq!(
            *branches
                .asked
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            ["owner/project refs/heads/main"]
        );
    }
}

fn regeneration(config: &Config) -> Allocation {
    let mut allocation = Allocation::new(
        test_support::request(),
        VmName::new("ci-project-42-1").unwrap_or_else(|error| unreachable!("fixture: {error}")),
        RunnerLabel::new("macos-tart-project-retain")
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
        AllocationMode::Regenerate,
        test_support::size(),
    );
    allocation.state = AllocationState::Completed;
    allocation.set_vm_created();
    allocation.set_source(CloneSource {
        name: warm_profile(config).template,
        kind: CloneKind::Template,
        base_fingerprint: Some(fingerprint("aa01")),
        fallback_reason: None,
    });
    allocation
}

#[tokio::test]
async fn retention_is_refused_unless_the_profile_still_declares_production() {
    let declared = test_support::warm_config("/tmp/flanforge-warm".into());
    let declaring = fixture(Arc::clone(&declared), HostWorker::default()).await;
    let allocation = regeneration(&declared);
    let plan = retention_plan(&declaring.manager, &allocation).await;
    let plan = plan.unwrap_or_else(|error| unreachable!("plan: {error}"));
    assert_eq!(
        plan.map(|plan| (plan.warm_template.to_string(), plan.generation)),
        Some(("project-warm".to_owned(), 1))
    );

    // The same allocation against a profile that never declared production.
    let bare = fixture(
        test_support::config("/tmp/flanforge-warm".into()),
        HostWorker::default(),
    )
    .await;
    assert_eq!(
        retention_plan(&bare.manager, &allocation)
            .await
            .unwrap_or_else(|error| unreachable!("plan: {error}")),
        None
    );
}

#[tokio::test]
async fn retention_propagates_an_unavailable_image_store() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture_with_image_store(
        Arc::clone(&config),
        HostWorker::default(),
        Arc::new(UnavailableWarmImageStore),
    )
    .await;

    assert!(matches!(
        retention_plan(&fixture.manager, &regeneration(&config)).await,
        Err(ManagerError::Store(_))
    ));
}

#[tokio::test]
async fn retention_propagates_an_unavailable_host_inventory() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(Arc::clone(&config), UnavailableHostWorker).await;

    assert!(matches!(
        retention_plan(&fixture.manager, &regeneration(&config)).await,
        Err(ManagerError::Worker(_))
    ));
}

#[tokio::test]
async fn retention_re_reads_the_profile_so_a_withdrawn_declaration_stops_it() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(Arc::clone(&config), HostWorker::default()).await;
    let allocation = regeneration(&config);
    assert!(
        retention_plan(&fixture.manager, &allocation)
            .await
            .unwrap_or_else(|error| unreachable!("plan: {error}"))
            .is_some()
    );

    let mut withdrawn = (*config).clone();
    for profile in withdrawn.profiles.values_mut() {
        profile.warm_template = None;
        profile.regeneration_workflow = None;
    }
    fixture
        .manager
        .config_handle()
        .apply(Arc::new(withdrawn))
        .unwrap_or_else(|error| unreachable!("reload: {error}"));

    assert_eq!(
        retention_plan(&fixture.manager, &allocation)
            .await
            .unwrap_or_else(|error| unreachable!("plan: {error}")),
        None
    );
}

#[tokio::test]
async fn an_unclaimed_image_is_neither_used_nor_overwritten() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(
        Arc::clone(&config),
        HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("aa01"))),
    )
    .await;

    assert_eq!(
        fixture
            .manager
            .resolve_source(
                &test_support::profile_name(),
                &warm_profile(&config),
                AllocationMode::Warm,
            )
            .await
            .fallback_reason,
        Some(FallbackReason::Unclaimed)
    );
    assert_eq!(
        retention_plan(&fixture.manager, &regeneration(&config))
            .await
            .unwrap_or_else(|error| unreachable!("plan: {error}")),
        None
    );
}

#[tokio::test]
async fn a_regeneration_from_a_warm_source_is_refused_so_lineage_stays_one_deep() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(Arc::clone(&config), HostWorker::default()).await;
    let mut allocation = regeneration(&config);
    allocation.set_source(CloneSource {
        name: VmName::new("project-warm").unwrap_or_else(|error| unreachable!("fixture: {error}")),
        kind: CloneKind::Warm,
        base_fingerprint: Some(fingerprint("aa01")),
        fallback_reason: None,
    });

    assert_eq!(
        retention_plan(&fixture.manager, &allocation)
            .await
            .unwrap_or_else(|error| unreachable!("plan: {error}")),
        None
    );
}

#[tokio::test]
async fn exactly_one_previous_generation_survives_a_promotion() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(Arc::clone(&config), HostWorker::default()).await;
    let mut stored = record("project-warm", "aa01", 7);
    stored.previous = Some(WarmGeneration {
        generation: 6,
        base_fingerprint: fingerprint("9900"),
        produced_by: flanforge_core::AllocationId::new(),
        produced_at_unix: 1,
    });
    fixture
        .images
        .save(&stored)
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    let plan = retention_plan(&fixture.manager, &regeneration(&config))
        .await
        .unwrap_or_else(|error| unreachable!("plan: {error}"))
        .unwrap_or_else(|| unreachable!("plan"));
    assert_eq!(plan.generation, 8);
    // The plan carries generation 7 alone: generation 6 is dropped, so exactly
    // one rollback generation survives.
    assert_eq!(
        plan.previous.map(|previous| previous.generation),
        Some(stored.generation)
    );
}

/// The shared backend contract. A name-addressed backend answers selection
/// from its VM listing and a pointer-addressed one from its own durable
/// document; both must reach the same arm for the same situation, or the
/// manager's warm/cold decision means something different per backend.
#[derive(Clone, Copy, Debug)]
enum Availability {
    Ready,
    Busy,
    Absent,
}

/// The pointer-addressed backend: no image is name-addressed, so nothing can
/// be `Unclaimed`.
#[derive(Debug)]
struct PointerWorker {
    availability: Availability,
    fingerprint: Option<BaseFingerprint>,
    capabilities: flanforge_wire::RuntimeCapabilities,
}

impl PointerWorker {
    fn new(availability: Availability, fingerprint: Option<BaseFingerprint>) -> Self {
        Self {
            availability,
            fingerprint,
            capabilities: flanforge_wire::RuntimeCapabilities::libvirt(),
        }
    }

    /// The historical libvirt set, as an older backend build still declares
    /// it. Decoded rather than constructed, because a capability set is only
    /// ever canonical.
    fn without_warm_images() -> Self {
        let document = r#"{"backend":"libvirt","capabilities":["image_runner","resource_inventory"],"health":"healthy","message":null}"#;
        let status = serde_json::from_str::<flanforge_wire::RuntimeStatus>(document)
            .unwrap_or_else(|error| unreachable!("fixture: {error}"));
        Self {
            availability: Availability::Ready,
            fingerprint: Some(fingerprint("aa01")),
            capabilities: status.capabilities().clone(),
        }
    }
}

#[async_trait]
impl AllocationWorker for PointerWorker {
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

    fn capabilities(&self) -> flanforge_wire::RuntimeCapabilities {
        self.capabilities.clone()
    }

    async fn base_fingerprint(&self, _template: &VmName) -> Option<BaseFingerprint> {
        self.fingerprint.clone()
    }

    async fn is_unclaimed_image(
        &self,
        _name: &VmName,
        _listing: &[HostMachine],
    ) -> Result<bool, WorkerError> {
        Ok(false)
    }

    async fn warm_availability(
        &self,
        _profile: &Profile,
        record: &WarmImageRecord,
        _listing: &[HostMachine],
    ) -> Result<crate::WarmAvailability, WorkerError> {
        if record.warm_template.as_str() != "project-warm" {
            return Ok(crate::WarmAvailability::Absent);
        }
        Ok(match self.availability {
            Availability::Ready => crate::WarmAvailability::Ready,
            Availability::Busy => crate::WarmAvailability::Busy,
            Availability::Absent => crate::WarmAvailability::Absent,
        })
    }
}

fn host_worker(availability: Availability, fingerprint: Option<BaseFingerprint>) -> HostWorker {
    let machines = match availability {
        Availability::Ready => vec![stopped("project-warm")],
        Availability::Busy => vec![running("project-warm")],
        Availability::Absent => Vec::new(),
    };
    HostWorker::new(machines, fingerprint)
}

/// One availability, one arm — whichever backend answers it. The two fakes
/// stand in for a name-addressed and a pointer-addressed backend, so this
/// pins the manager's half of the contract; the libvirt half is asserted
/// against its real implementation in that crate's `warm` tests.
#[tokio::test]
async fn one_availability_reaches_one_arm_whichever_backend_answers_it() {
    let known = || Some(fingerprint("aa01"));
    let table = [
        (
            Availability::Ready,
            known(),
            Some(record("project-elsewhere", "aa01", 1)),
            Some(FallbackReason::Repointed),
        ),
        (
            Availability::Ready,
            known(),
            Some(staging(record("project-warm", "aa01", 2))),
            Some(FallbackReason::NotPromoted),
        ),
        (
            Availability::Absent,
            known(),
            Some(record("project-warm", "aa01", 1)),
            Some(FallbackReason::Absent),
        ),
        (
            Availability::Busy,
            known(),
            Some(record("project-warm", "aa01", 1)),
            Some(FallbackReason::NotStopped),
        ),
        (
            Availability::Ready,
            None,
            Some(record("project-warm", "aa01", 1)),
            Some(FallbackReason::FingerprintUnavailable),
        ),
        (
            Availability::Ready,
            Some(fingerprint("bb02")),
            Some(record("project-warm", "aa01", 1)),
            Some(FallbackReason::StaleBase),
        ),
        (
            Availability::Ready,
            known(),
            Some(record("project-warm", "aa01", 1)),
            None,
        ),
    ];
    for (availability, print, stored, expected) in table {
        let named = selection(host_worker(availability, print.clone()), stored.clone()).await;
        let pointed = selection(PointerWorker::new(availability, print), stored).await;
        assert_eq!(named.fallback_reason, expected, "{availability:?}");
        assert_eq!(
            pointed.fallback_reason, expected,
            "backends disagree on {availability:?}"
        );
        assert_eq!(named.kind, pointed.kind);
    }
}

/// `Unclaimed` means an image sits under the declared name that the daemon
/// never recorded. Only a backend answering `is_unclaimed_image` with true can
/// produce it; one that answers false reports `NoRecord` for the same
/// situation, which is what libvirt's override does.
#[tokio::test]
async fn only_a_backend_that_claims_an_image_exists_reports_it_unclaimed() {
    let named = selection(
        host_worker(Availability::Ready, Some(fingerprint("aa01"))),
        None,
    )
    .await;
    assert_eq!(named.fallback_reason, Some(FallbackReason::Unclaimed));

    let pointed = selection(
        PointerWorker::new(Availability::Ready, Some(fingerprint("aa01"))),
        None,
    )
    .await;
    assert_eq!(pointed.fallback_reason, Some(FallbackReason::NoRecord));
}

/// Lifting the configuration refusal must not leave warm production ungated:
/// the capability set is the runtime gate, and this is its only call site.
#[tokio::test]
async fn a_backend_without_the_warm_capability_never_boots_warm() {
    let source = selection(
        PointerWorker::without_warm_images(),
        Some(record("project-warm", "aa01", 1)),
    )
    .await;
    assert_eq!(source.kind, CloneKind::Template);
    assert_eq!(source.fallback_reason, Some(FallbackReason::Unsupported));
}

/// A promotion that stops after the staging record is written must leave the
/// record describing the generation that actually survives: left in `Staging`
/// it costs every later allocation a cold boot, and only a restart repairs it.
#[tokio::test]
async fn an_abandoned_promotion_reverts_the_record_to_the_surviving_generation() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(Arc::clone(&config), HostWorker::default()).await;
    let warm = VmName::new("project-warm").unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let previous = WarmGeneration {
        generation: 7,
        base_fingerprint: fingerprint("9900"),
        produced_by: flanforge_core::AllocationId::new(),
        produced_at_unix: 1_755_000_000,
    };
    let mut staged = staging(record("project-warm", "aa01", 8));
    staged.previous = Some(previous.clone());
    fixture
        .images
        .save(&staged)
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    fixture
        .manager
        .ensure_warm_reverted(&test_support::profile_name(), &warm, Some(&previous))
        .await
        .unwrap_or_else(|error| unreachable!("revert: {error}"));
    let reverted = fixture
        .images
        .load(&test_support::profile_name())
        .await
        .unwrap_or_else(|error| unreachable!("load: {error}"))
        .unwrap_or_else(|| unreachable!("record"));
    assert_eq!(reverted.generation, 7);
    assert_eq!(reverted.state, WarmImageState::Promoted);
    assert_eq!(reverted.base_fingerprint, fingerprint("9900"));
    assert_eq!(
        reverted.previous, None,
        "exactly one rollback generation survives"
    );

    // A first generation has nothing to fall back to, so the record goes.
    fixture
        .manager
        .ensure_warm_reverted(&test_support::profile_name(), &warm, None)
        .await
        .unwrap_or_else(|error| unreachable!("revert: {error}"));
    assert_eq!(
        fixture
            .images
            .load(&test_support::profile_name())
            .await
            .unwrap_or_else(|error| unreachable!("load: {error}")),
        None
    );
}

/// Selection answers from the listing admission already cached rather than
/// listing the host itself: on a name-addressed backend that listing is a
/// subprocess, and one per create turns a job matrix into a listing storm.
#[tokio::test]
async fn a_warm_selection_reuses_the_cached_host_listing() {
    let mut config = (*test_support::warm_config("/tmp/flanforge-warm".into())).clone();
    // Long enough that the assertion is about reuse rather than about timing.
    config.runtime.poll_seconds = 600;
    let config = Arc::new(config);
    let listings = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fixture = fixture(
        Arc::clone(&config),
        HostWorker {
            machines: vec![stopped("project-warm")],
            fingerprint: Some(fingerprint("aa01")),
            listings: Arc::clone(&listings),
            reap_outcome: None,
            failure: None,
            is_failing_on_cancel: false,
        },
    )
    .await;
    fixture
        .images
        .save(&record("project-warm", "aa01", 1))
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    for _ in 0..3 {
        let source = fixture
            .manager
            .resolve_source(
                &test_support::profile_name(),
                &warm_profile(&config),
                AllocationMode::Warm,
            )
            .await;
        assert_eq!(source.kind, CloneKind::Warm);
    }
    assert_eq!(
        listings.load(std::sync::atomic::Ordering::Acquire),
        1,
        "one listing answered every selection"
    );
}

#[tokio::test]
async fn warm_reap_keeps_pinned_history_and_clears_empty_inventory() {
    for (removed, empty) in [(false, false), (true, false), (true, true)] {
        let fixture = fixture(
            test_support::warm_config("/tmp/flanforge-warm".into()),
            HostWorker {
                reap_outcome: Some(crate::WarmImageReapOutcome {
                    retired: vec![],
                    is_current_removed: removed,
                    is_empty: empty,
                }),
                ..HostWorker::default()
            },
        )
        .await;
        let stored = record("project-warm", "aa01", 7);
        fixture
            .images
            .save(&stored)
            .await
            .unwrap_or_else(|error| unreachable!("save: {error}"));
        fixture
            .manager
            .reap_warm(&stored.profile, flanforge_wire::WarmImageReapMode::All)
            .await
            .unwrap_or_else(|error| unreachable!("reap: {error}"));
        let after = fixture
            .images
            .load(&stored.profile)
            .await
            .unwrap_or_else(|error| unreachable!("load: {error}"));
        assert_eq!(after.is_none(), empty);
        if let Some(after) = after {
            assert_eq!(after.generation, 7);
            assert_eq!(
                after.state,
                if removed {
                    WarmImageState::Retired
                } else {
                    WarmImageState::Promoted
                }
            );
        }
    }
}

#[tokio::test]
async fn interrupted_reap_leaves_cold_intent_and_does_not_restore_previous() {
    let fixture = fixture(
        test_support::warm_config("/tmp/flanforge-warm".into()),
        HostWorker::default(),
    )
    .await;
    let stored = record("project-warm", "aa01", 7);
    fixture
        .images
        .save(&stored)
        .await
        .unwrap_or_else(|error| unreachable!("save: {error}"));
    assert!(
        fixture
            .manager
            .reap_warm(&stored.profile, flanforge_wire::WarmImageReapMode::All)
            .await
            .is_err()
    );
    let after = fixture
        .images
        .load(&stored.profile)
        .await
        .unwrap_or_else(|error| unreachable!("load: {error}"))
        .unwrap_or_else(|| unreachable!("intent"));
    assert_eq!(after.state, WarmImageState::Retired);
    fixture
        .manager
        .recover()
        .await
        .unwrap_or_else(|error| unreachable!("recover: {error}"));
    assert_eq!(
        fixture
            .images
            .load(&stored.profile)
            .await
            .unwrap_or_else(|error| unreachable!("load: {error}")),
        Some(after)
    );
}

#[tokio::test]
async fn warm_reap_refuses_an_orphan_image_reassigned_as_another_profiles_cold_base() {
    let stored = record("project-warm", "aa01", 7);
    let mut config = (*test_support::warm_config("/tmp/flanforge-warm".into())).clone();
    let mut replacement = warm_profile(&config);
    config.profiles.clear();
    replacement.template = stored.warm_template.clone();
    replacement.warm_template = None;
    replacement.regeneration_workflow = None;
    config.profiles.insert(
        flanforge_identifiers::ProfileName::new("other")
            .unwrap_or_else(|error| unreachable!("name: {error}")),
        replacement,
    );
    let fixture = fixture(Arc::new(config), HostWorker::default()).await;
    fixture
        .images
        .save(&stored)
        .await
        .unwrap_or_else(|error| unreachable!("save: {error}"));
    assert!(matches!(
        fixture
            .manager
            .reap_warm(&stored.profile, flanforge_wire::WarmImageReapMode::All)
            .await,
        Err(ManagerError::WarmImageReapProtected)
    ));
    assert_eq!(
        fixture
            .images
            .load(&stored.profile)
            .await
            .unwrap_or_else(|error| unreachable!("load: {error}")),
        Some(stored)
    );
}

#[tokio::test]
async fn warm_reap_refuses_a_consumer_before_its_overlay_exists() {
    let config = test_support::warm_config("/tmp/flanforge-warm".into());
    let fixture = fixture(Arc::clone(&config), HostWorker::default()).await;
    let stored = record("project-warm", "aa01", 7);
    fixture
        .images
        .save(&stored)
        .await
        .unwrap_or_else(|error| unreachable!("save: {error}"));
    let mut allocation = regeneration(&config);
    allocation.mode = AllocationMode::Warm;
    allocation.state = AllocationState::Preparing;
    let (sender, _) = tokio::sync::watch::channel(allocation.clone());
    fixture.manager.inner.entries.lock().await.insert(
        allocation.id,
        crate::service::Entry {
            allocation,
            sender,
            cancellation: CancellationToken::new(),
            is_supervised: true,
            is_terminalizing: false,
        },
    );
    assert!(matches!(
        fixture
            .manager
            .reap_warm(&stored.profile, flanforge_wire::WarmImageReapMode::All)
            .await,
        Err(ManagerError::WarmImageReapBusy)
    ));
    assert_eq!(
        fixture
            .images
            .load(&stored.profile)
            .await
            .unwrap_or_else(|error| unreachable!("load: {error}")),
        Some(stored)
    );
}

#[tokio::test]
async fn retired_previous_cleanup_cannot_rewrite_a_newer_promotion() {
    let fixture = fixture(
        test_support::warm_config("/tmp/flanforge-warm".into()),
        HostWorker::default(),
    )
    .await;
    let mut stored = record("project-warm", "aa01", 7);
    stored.previous = Some(WarmGeneration {
        generation: 6,
        base_fingerprint: fingerprint("9900"),
        produced_by: flanforge_core::AllocationId::new(),
        produced_at_unix: 1,
    });
    fixture
        .images
        .save(&stored)
        .await
        .unwrap_or_else(|error| unreachable!("save: {error}"));
    fixture
        .manager
        .forget_warm_previous(&stored.profile, 6)
        .await
        .unwrap_or_else(|error| unreachable!("clear: {error}"));
    assert_eq!(
        fixture
            .images
            .load(&stored.profile)
            .await
            .unwrap_or_else(|error| unreachable!("load: {error}")),
        Some(stored.clone())
    );
    fixture
        .manager
        .forget_warm_previous(&stored.profile, 7)
        .await
        .unwrap_or_else(|error| unreachable!("clear: {error}"));
    stored.previous = None;
    assert_eq!(
        fixture
            .images
            .load(&stored.profile)
            .await
            .unwrap_or_else(|error| unreachable!("load: {error}")),
        Some(stored)
    );
}

/// A cancel during boot says nothing about the image, so the profile stays warm.
#[tokio::test]
async fn a_warm_boot_cancelled_by_its_caller_keeps_the_image() {
    let mut worker = HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("aa01")));
    worker.failure = Some(WorkerError::new("allocation was cancelled"));
    worker.is_failing_on_cancel = true;
    let mut config = (*test_support::warm_config("/tmp/flanforge-warm".into())).clone();
    for profile in config.profiles.values_mut() {
        profile.regeneration_workflow = Some("regenerate.yml".into());
        profile.allowed_workflows.insert("regenerate.yml".into());
    }
    let fixture = fixture(Arc::new(config), worker).await;
    fixture
        .images
        .save(&record("project-warm", "aa01", 1))
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let created = fixture
        .manager
        .create(
            test_support::request(),
            RequestOptions {
                warm: true,
                ..RequestOptions::default()
            },
            &test_support::claims(),
        )
        .await
        .unwrap_or_else(|error| unreachable!("create: {error}"));
    assert_eq!(created.allocation.mode, AllocationMode::Warm);
    fixture
        .manager
        .cancel_by_id(created.allocation.id)
        .await
        .unwrap_or_else(|error| unreachable!("cancel: {error}"));
    await_terminal(&fixture.manager, created.allocation.id).await;

    assert!(
        !fixture
            .manager
            .is_warm_quarantined(&test_support::profile_name())
            .await,
        "a cancelled boot quarantined a healthy warm image"
    );
}

#[tokio::test]
async fn bootstrap_failure_keeps_warm_image_but_boot_failure_quarantines_it() {
    for (error, quarantined) in [
        (WorkerError::guest_bootstrap("tailnet join failed"), false),
        (WorkerError::new("guest channel never became ready"), true),
    ] {
        let mut config = (*test_support::warm_config("/tmp/flanforge-warm".into())).clone();
        for profile in config.profiles.values_mut() {
            profile.regeneration_workflow = Some("regenerate.yml".into());
            profile.allowed_workflows.insert("regenerate.yml".into());
        }
        let config = Arc::new(config);
        let mut worker = HostWorker::new(vec![stopped("project-warm")], Some(fingerprint("aa01")));
        worker.failure = Some(error);
        let fixture = fixture(config, worker).await;
        fixture
            .images
            .save(&record("project-warm", "aa01", 1))
            .await
            .unwrap_or_else(|error| unreachable!("fixture: {error}"));
        let created = fixture
            .manager
            .create(
                test_support::request(),
                RequestOptions {
                    warm: true,
                    ..RequestOptions::default()
                },
                &test_support::claims(),
            )
            .await
            .unwrap_or_else(|error| unreachable!("create: {error}"));
        assert_eq!(created.allocation.mode, AllocationMode::Warm);
        await_terminal(&fixture.manager, created.allocation.id).await;
        assert_eq!(
            fixture
                .manager
                .is_warm_quarantined(&test_support::profile_name())
                .await,
            quarantined
        );
    }
}

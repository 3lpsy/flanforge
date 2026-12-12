use std::{os::unix::fs::PermissionsExt, sync::Arc};

use flanforge_config_model::Profile;
use flanforge_core::{Allocation, AllocationState, RequestOptions};
use flanforge_manager::{
    AllocationManager, AllocationReporter, AllocationWorker, CleanupBudget, ConfigHandle,
    WorkerError,
};
use flanforge_orm::{SqliteAllocationStore, SqliteHotGuestStore, SqliteWarmImageStore};
use flanforge_store::{AllocationStore, WarmImageStore};
use tokio_util::sync::CancellationToken;

use super::LibvirtWorker;

/// A repository without a registration token fails its allocation before any
/// clone, so a missing token never costs a boot.
#[tokio::test]
async fn a_repository_without_a_registration_token_fails_before_preparing() {
    let state = tempfile::tempdir().unwrap_or_else(|error| unreachable!("state: {error}"));
    let log = state.path().join("requests.log");
    let helper = flanforge_test_support::executable(
        state.path(),
        "helper",
        &format!(
            "cat >> '{log}'\nprintf '{{\"result\":\"unit\"}}'\n",
            log = log.display()
        ),
    );
    let worker = LibvirtWorker::with_helper(state.path(), helper);
    let config = worker.current_config();
    let tokens = config.forgejo.registration_tokens_path();
    std::fs::write(
        &tokens,
        r#"{"owner/other": "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG"}"#,
    )
    .unwrap_or_else(|error| unreachable!("tokens: {error}"));
    std::fs::set_permissions(&tokens, std::fs::Permissions::from_mode(0o600))
        .unwrap_or_else(|error| unreachable!("tokens: {error}"));
    let profile = config
        .profiles
        .values()
        .next()
        .cloned()
        .unwrap_or_else(|| unreachable!("fixture profile"));
    let (manager, allocation, reporter) = requested_allocation(&config, state.path()).await;
    let id = allocation.id;

    let result = worker
        .run(allocation, profile, reporter, CancellationToken::new())
        .await;

    assert_eq!(
        result.map_err(|error| error.to_string()),
        Err("no runner registration token is configured for this repository".to_owned())
    );
    let recorded = manager
        .get_authorized(id, &flanforge_test_support::claims())
        .await
        .map_or_else(
            |error| unreachable!("fixture: {error}"),
            |allocation| allocation.state,
        );
    assert_eq!(recorded, AllocationState::Requested);
    assert!(!log.exists(), "a refused allocation reached the helper");
}

/// A managed allocation that has reported nothing yet, with its reporter.
pub(in crate::worker) async fn requested_allocation(
    config: &Arc<flanforge_config_model::Config>,
    state_dir: &std::path::Path,
) -> (AllocationManager, Allocation, AllocationReporter) {
    let database = state_dir.join("state.db");
    let store: Arc<dyn AllocationStore> = Arc::new(
        SqliteAllocationStore::open(&database)
            .await
            .unwrap_or_else(|error| unreachable!("store: {error}")),
    );
    let images: Arc<dyn WarmImageStore> = Arc::new(
        SqliteWarmImageStore::open(&database)
            .await
            .unwrap_or_else(|error| unreachable!("store: {error}")),
    );
    let hot = Arc::new(
        SqliteHotGuestStore::open(&database)
            .await
            .unwrap_or_else(|error| unreachable!("store: {error}")),
    );
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let manager = AllocationManager::new(
        ConfigHandle::new(Arc::clone(config)),
        store,
        images,
        hot,
        Arc::new(HandingWorker(sender)),
    );
    let allocation = manager
        .create(
            flanforge_test_support::request(),
            RequestOptions::default(),
            &flanforge_test_support::claims(),
        )
        .await
        .unwrap_or_else(|error| unreachable!("create: {error}"))
        .allocation;
    let reporter = receiver
        .recv()
        .await
        .unwrap_or_else(|| unreachable!("the worker handed back no reporter"));
    (manager, allocation, reporter)
}

/// Hands the manager's reporter to the test without reporting anything.
#[derive(Debug)]
struct HandingWorker(tokio::sync::mpsc::UnboundedSender<AllocationReporter>);

#[async_trait::async_trait]
impl AllocationWorker for HandingWorker {
    async fn run(
        &self,
        _allocation: Allocation,
        _profile: Profile,
        reporter: AllocationReporter,
        cancellation: CancellationToken,
    ) -> Result<(), WorkerError> {
        let _ = self.0.send(reporter);
        cancellation.cancelled().await;
        Err(WorkerError::new("cancelled"))
    }

    async fn cleanup(
        &self,
        _allocation: Allocation,
        _budget: CleanupBudget,
    ) -> Result<(), WorkerError> {
        Ok(())
    }
}

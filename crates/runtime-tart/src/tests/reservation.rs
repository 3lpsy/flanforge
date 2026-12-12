use super::*;
use flanforge_core::AllocationId;
use std::{collections::HashSet, time::Duration};
use tokio::sync::Mutex;

/// Only the host VM is simulated. The daemon owns the actual job deadline, allocation and cleanup.
#[derive(Debug)]
struct ReservationWorker {
    runtime: FlanForgeWorker,
    machines: Arc<Mutex<HashSet<AllocationId>>>,
}

#[async_trait::async_trait]
impl AllocationWorker for ReservationWorker {
    async fn run(
        &self,
        allocation: Allocation,
        profile: Profile,
        reporter: AllocationReporter,
        cancel: CancellationToken,
    ) -> Result<(), WorkerError> {
        self.machines.lock().await.insert(allocation.id);
        for state in [
            AllocationState::Preparing,
            AllocationState::Booting,
            AllocationState::Registering,
            AllocationState::WaitingForJob,
        ] {
            reporter
                .transition(state)
                .await
                .map_err(|err| WorkerError::new(err.to_string()))?;
        }
        let deadline =
            tokio::time::Instant::now() + Duration::from_secs(profile.idle_timeout_seconds);
        self.runtime
            .wait_for_job_handle(&allocation, &profile, &cancel, deadline)
            .await
            .map(|_| ())
    }
    async fn cleanup(&self, allocation: Allocation, _: CleanupBudget) -> Result<(), WorkerError> {
        assert!(self.machines.lock().await.remove(&allocation.id));
        Ok(())
    }
}

#[tokio::test]
async fn no_consumer_or_cleanup_job_releases_the_guest_and_preserves_the_replacement() {
    let app = axum::Router::new().route(
        "/api/v1/repos/owner/project/actions/runners/jobs",
        axum::routing::get(|| async { axum::Json(serde_json::Value::Null) }),
    );
    let (runtime, _, _, directory) = job_wait_fixture(app).await;
    let mut config = (*test_support::config(directory.path().into())).clone();
    config.runtime.max_running_vms = 1;
    for profile in config.profiles.values_mut() {
        profile.idle_timeout_seconds = 2;
    }
    let machines = Arc::new(Mutex::new(HashSet::new()));
    let worker = ReservationWorker {
        runtime,
        machines: machines.clone(),
    };
    let manager = test_manager(&Arc::new(config), &directory, Arc::new(worker)).await;
    let claims = test_support::claims();
    let create = || manager.create(test_support::request(), RequestOptions::default(), &claims);
    let lost = create()
        .await
        .unwrap_or_else(|e| unreachable!("create: {e}"));
    let id = lost.allocation.id;
    drop(lost);
    let retry = create()
        .await
        .unwrap_or_else(|e| unreachable!("retry: {e}"));
    assert!(!retry.is_new);
    assert_eq!(retry.allocation.id, id);
    let mut states = retry.receiver;
    let failed = tokio::time::timeout(
        Duration::from_secs(15),
        states.wait_for(|a| a.state.is_terminal()),
    )
    .await
    .unwrap_or_else(|_| unreachable!("owner did not expire admission"))
    .unwrap_or_else(|e| unreachable!("watch: {e}"))
    .clone();
    assert_eq!(failed.state, AllocationState::Failed);
    assert!(machines.lock().await.is_empty());
    let mut fresh = create()
        .await
        .unwrap_or_else(|e| unreachable!("reclaimed capacity: {e}"));
    assert!(fresh.is_new);
    assert_ne!(fresh.allocation.id, id);
    fresh
        .receiver
        .wait_for(|a| a.state == AllocationState::WaitingForJob)
        .await
        .unwrap_or_else(|e| unreachable!("watch: {e}"));
    let late = manager
        .cancel_authorized(id, &claims)
        .await
        .unwrap_or_else(|e| unreachable!("old cancel: {e}"));
    assert_eq!(late.state, AllocationState::Failed);
    assert_eq!(*machines.lock().await, HashSet::from([fresh.allocation.id]));
    manager
        .cancel_authorized(fresh.allocation.id, &claims)
        .await
        .unwrap_or_else(|e| unreachable!("cancel own fixture: {e}"));
}

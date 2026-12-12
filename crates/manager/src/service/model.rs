use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, OnceLock, atomic::AtomicBool},
};

use flanforge_core::{Allocation, AllocationId};
use flanforge_identifiers::ProfileName;
use tokio::sync::{Mutex, RwLock, watch};
use tokio_util::sync::CancellationToken;

use flanforge_store::{
    AllocationStore, Event, EventSink, HotGuestStore, NullEventSink, WarmImageStore,
};

use super::super::{
    AllocationLeak, AllocationWorker, BranchProtection, ConfigHandle, NoBranchProtection,
    SweepReport, admission::MachineProbe, tuning::ManagerTuning,
};

#[derive(Clone)]
pub struct AllocationManager {
    pub(crate) inner: Arc<Inner>,
}

pub(crate) struct Inner {
    pub(crate) config: Arc<ConfigHandle>,
    pub(crate) store: Arc<dyn AllocationStore>,
    pub(crate) images: Arc<dyn WarmImageStore>,
    /// Not optional: a manager that cannot read hot records still runs, and a
    /// reaper that cannot read them deletes hot machines.
    pub(crate) hot: Arc<dyn HotGuestStore>,
    /// Where durable "this happened" facts go; appends never fail the caller.
    pub(crate) events: Arc<dyn EventSink>,
    pub(crate) worker: Arc<dyn AllocationWorker>,
    /// Whether a regeneration's branch is protected, which no signed claim says.
    pub(crate) branches: Arc<dyn BranchProtection>,
    pub(crate) entries: Mutex<HashMap<AllocationId, Entry>>,
    pub(crate) image_operations: RwLock<()>,
    /// Warm images proven unusable this run; deliberately not durable.
    pub(crate) quarantined: Mutex<BTreeSet<ProfileName>>,
    pub(crate) last_sweep: Mutex<Option<SweepReport>>,
    pub(crate) probe: Mutex<MachineProbe>,
    pub(crate) is_closing: AtomicBool,
    /// The knobs a test may move; production always leaves them at their
    /// defaults.
    pub(crate) tuning: ManagerTuning,
    /// Set once when a shutdown starts. Every teardown path reads it, so a
    /// teardown spawned from the worker guard's `Drop` is bounded by the same
    /// grace as one the worker awaited.
    pub(crate) teardown_deadline: OnceLock<tokio::time::Instant>,
    /// Allocations a shutdown could not finish tearing down.
    pub(crate) leaked: Mutex<Vec<AllocationLeak>>,
}

pub(crate) struct Entry {
    pub(crate) allocation: Allocation,
    pub(crate) sender: watch::Sender<Allocation>,
    pub(crate) cancellation: CancellationToken,
    /// False for a recovered entry, and cleared when the worker task exits, so
    /// it answers "is a task listening?" rather than "who created this?".
    pub(crate) is_supervised: bool,
    /// Set while one caller is driving this entry to a terminal state, so a
    /// second cancel awaits it instead of running cleanup a second time.
    pub(crate) is_terminalizing: bool,
}

impl std::fmt::Debug for AllocationManager {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AllocationManager")
            .field("profiles", &self.inner.config.current().profiles.len())
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct CreateAllocation {
    pub allocation: Allocation,
    pub receiver: watch::Receiver<Allocation>,
    pub is_new: bool,
}

impl AllocationManager {
    /// A manager that records no events; tests and tools.
    #[must_use]
    pub fn new(
        config: Arc<ConfigHandle>,
        store: Arc<dyn AllocationStore>,
        images: Arc<dyn WarmImageStore>,
        hot: Arc<dyn HotGuestStore>,
        worker: Arc<dyn AllocationWorker>,
    ) -> Self {
        Self::build(
            config,
            store,
            images,
            hot,
            Arc::new(NullEventSink),
            Arc::new(NoBranchProtection),
            worker,
            ManagerTuning::default(),
        )
    }

    /// The daemon's constructor: state transitions, hot pool movements,
    /// sweeps, and leaks land in the given sink, and `branches` answers from Forgejo.
    #[must_use]
    pub fn new_with_events(
        config: Arc<ConfigHandle>,
        store: Arc<dyn AllocationStore>,
        images: Arc<dyn WarmImageStore>,
        hot: Arc<dyn HotGuestStore>,
        events: Arc<dyn EventSink>,
        branches: Arc<dyn BranchProtection>,
        worker: Arc<dyn AllocationWorker>,
    ) -> Self {
        Self::build(
            config,
            store,
            images,
            hot,
            events,
            branches,
            worker,
            ManagerTuning::default(),
        )
    }

    #[cfg(test)]
    pub(crate) fn with_tuning(
        config: Arc<ConfigHandle>,
        store: Arc<dyn AllocationStore>,
        images: Arc<dyn WarmImageStore>,
        hot: Arc<dyn HotGuestStore>,
        worker: Arc<dyn AllocationWorker>,
        tuning: ManagerTuning,
    ) -> Self {
        Self::build(
            config,
            store,
            images,
            hot,
            Arc::new(NullEventSink),
            Arc::new(NoBranchProtection),
            worker,
            tuning,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        config: Arc<ConfigHandle>,
        store: Arc<dyn AllocationStore>,
        images: Arc<dyn WarmImageStore>,
        hot: Arc<dyn HotGuestStore>,
        events: Arc<dyn EventSink>,
        branches: Arc<dyn BranchProtection>,
        worker: Arc<dyn AllocationWorker>,
        tuning: ManagerTuning,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                config,
                store,
                images,
                hot,
                events,
                branches,
                worker,
                entries: Mutex::new(HashMap::new()),
                image_operations: RwLock::new(()),
                quarantined: Mutex::new(BTreeSet::new()),
                last_sweep: Mutex::new(None),
                probe: Mutex::new(MachineProbe::default()),
                is_closing: AtomicBool::new(false),
                tuning,
                teardown_deadline: OnceLock::new(),
                leaked: Mutex::new(Vec::new()),
            }),
        }
    }

    #[cfg(test)]
    pub(crate) fn config_handle(&self) -> &Arc<ConfigHandle> {
        &self.inner.config
    }

    /// Records one durable event; implementations never fail the caller.
    pub(crate) async fn emit(&self, event: Event) {
        self.inner.events.record(event).await;
    }

    /// A live view of one resident allocation, or `None` once it left the
    /// window; the substrate the web UI's per-allocation stream rides on.
    pub async fn watch_allocation(&self, id: AllocationId) -> Option<watch::Receiver<Allocation>> {
        self.inner
            .entries
            .lock()
            .await
            .get(&id)
            .map(|entry| entry.sender.subscribe())
    }
}

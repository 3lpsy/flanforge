use std::net::SocketAddr;

use axum::extract::FromRef;
use flanforge_manager::AllocationManager;
use flanforge_orm::{SessionService, UserService};
use flanforge_updater::UpdateController;

/// The host-only surface. It carries no OIDC verifier, because a workflow
/// identity means nothing here; what it does carry is the credential only a
/// process that can read the state directory can present.
#[derive(Clone)]
pub struct OperatorState {
    pub(super) manager: AllocationManager,
    pub(super) listen: SocketAddr,
    pub(super) token: String,
    pub(super) users: UserService,
    pub(super) sessions: SessionService,
    updates: Option<UpdateController>,
}

impl std::fmt::Debug for OperatorState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OperatorState")
            .field("listen", &self.listen)
            .finish_non_exhaustive()
    }
}

impl OperatorState {
    #[must_use]
    pub fn new(
        manager: AllocationManager,
        listen: SocketAddr,
        token: String,
        users: UserService,
        sessions: SessionService,
    ) -> Self {
        Self {
            manager,
            listen,
            token,
            users,
            sessions,
            updates: None,
        }
    }

    /// Serves `/v1/operator/updates/*` for the host CLI.
    #[must_use]
    pub fn with_updates(mut self, updates: UpdateController) -> Self {
        self.updates = Some(updates);
        self
    }
}

impl FromRef<OperatorState> for Option<UpdateController> {
    fn from_ref(state: &OperatorState) -> Self {
        state.updates.clone()
    }
}

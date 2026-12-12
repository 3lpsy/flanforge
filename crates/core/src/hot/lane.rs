use flanforge_config_model::HotLanePolicy;
use serde::{Deserialize, Serialize};

/// The trust lane a hot machine is pinned to: protected for a run on a protected
/// ref, unprotected otherwise. Two machines in different lanes never meet.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HotLane {
    Protected,
    Unprotected,
}

impl HotLane {
    #[must_use]
    pub const fn from_protected(is_protected: bool) -> Self {
        if is_protected {
            Self::Protected
        } else {
            Self::Unprotected
        }
    }

    /// Whether a profile's `hot.lanes` policy admits hot reuse in this lane.
    #[must_use]
    pub const fn is_admitted_by(self, policy: HotLanePolicy) -> bool {
        match policy {
            HotLanePolicy::None => false,
            HotLanePolicy::Protected => matches!(self, Self::Protected),
            HotLanePolicy::Any => true,
        }
    }
}

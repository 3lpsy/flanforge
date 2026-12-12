use flanforge_config_model::Profile;
use flanforge_core::{
    Allocation, AllocationMode, AllocationOrigin, HotLane, HotRefusal, RequestOptions,
};

use super::super::hot::{HotClaim, HotContext};

/// What admission decided about one `hot` request, in the shape the record
/// takes it. Kept together so a lane without an outcome and an outcome without
/// a lane are both unspellable.
pub(super) struct HotDecision<'a> {
    pub(super) claim: Option<&'a HotClaim>,
    pub(super) context: Option<&'a HotContext>,
    pub(super) lane: Option<HotLane>,
    pub(super) age_seconds: Option<u64>,
    pub(super) mode: AllocationMode,
    pub(super) max_hot_vms: u8,
}

impl HotDecision<'_> {
    /// A refused preference never fails the request: it is recorded and the
    /// allocation runs as an ordinary one, exactly as a warm request that
    /// finds no usable image boots cold.
    pub(super) fn apply(
        &self,
        allocation: &mut Allocation,
        options: RequestOptions,
        profile: &Profile,
    ) {
        match self.claim {
            Some(HotClaim::Reused { origin, source, .. }) => allocation.set_hot(
                self.lane,
                origin.clone(),
                Some(source.clone()),
                self.age_seconds,
            ),
            Some(HotClaim::Retain) => {
                allocation.set_hot(self.lane, AllocationOrigin::Cloned, None, self.age_seconds);
            }
            // A context that exists but yielded no claim means the pool had
            // no room; no context at all means the profile or the backend
            // refused, and only then is there a reason to derive.
            None if options.hot.is_retaining() => {
                let refusal = match self.context {
                    Some(_) => HotRefusal::PoolFull,
                    None => refusal(self.mode, profile, self.lane, self.max_hot_vms),
                };
                allocation.set_hot_refused(refusal);
            }
            None => {}
        }
    }
}

/// Why a `hot` request produced no pool machine, when the profile or the
/// backend is what refused rather than the pool being full.
fn refusal(
    mode: AllocationMode,
    profile: &Profile,
    lane: Option<HotLane>,
    max_hot_vms: u8,
) -> HotRefusal {
    if mode == AllocationMode::Regenerate {
        return HotRefusal::Regeneration;
    }
    match profile.hot.filter(|hot| hot.enabled) {
        None => HotRefusal::NotEnabled,
        Some(hot) if !lane.is_some_and(|lane| lane.is_admitted_by(hot.lanes)) => {
            HotRefusal::LaneNotAdmitted
        }
        // The global cap leaves the pool no room, which is this refusal's own
        // case. Only a backend that declares nothing is `Unsupported`.
        Some(_) if max_hot_vms == 0 => HotRefusal::PoolFull,
        Some(_) => HotRefusal::Unsupported,
    }
}

use flanforge_core::RetentionPhase;

/// Only retirement and publication can change which generation owns the live
/// name. Publication still needs a host-state check: its candidate may be live.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FailedAuthority {
    Unchanged,
    PreviousLive,
    CandidateLive,
    LiveAbsent,
}

pub(super) const fn failed_authority(phase: RetentionPhase, is_live: bool) -> FailedAuthority {
    match (phase, is_live) {
        (RetentionPhase::Promote, true) => FailedAuthority::CandidateLive,
        (RetentionPhase::Retire, true) => FailedAuthority::PreviousLive,
        (RetentionPhase::Retire | RetentionPhase::Promote, false) => FailedAuthority::LiveAbsent,
        _ => FailedAuthority::Unchanged,
    }
}

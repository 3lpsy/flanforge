use flanforge_wire::{HotGuestView, WarmImageReapResult, WarmImageRetiredView, WarmImageView};

use super::common::{CLOCK_EPOCH_SECS_U64, SAMPLE_ALLOCATION_ID};

pub fn warm_images() -> Vec<WarmImageView> {
    vec![
        WarmImageView {
            profile: "linux-ci".to_owned(),
            warm_template: "fedora-ci-base-v4".to_owned(),
            generation: 14,
            state: "promoted".to_owned(),
            produced_at_unix: CLOCK_EPOCH_SECS_U64 - 3_600,
            is_referenced: true,
            is_quarantined: false,
            retained_generations: Some(2),
        },
        WarmImageView {
            profile: "linux-heavy".to_owned(),
            warm_template: "fedora-heavy-base-v2".to_owned(),
            generation: 12,
            state: "ready".to_owned(),
            produced_at_unix: CLOCK_EPOCH_SECS_U64 - 10_800,
            is_referenced: false,
            is_quarantined: false,
            retained_generations: Some(1),
        },
    ]
}

pub fn degraded_warm_images() -> Vec<WarmImageView> {
    let mut rows = warm_images();
    if let Some(second) = rows.get_mut(1) {
        second.is_quarantined = true;
    }
    rows
}

/// Mixed reap outcome (deleted + kept) rendering a warning status banner.
pub fn reap_warm_result() -> WarmImageReapResult {
    WarmImageReapResult {
        images: warm_images(),
        retired: vec![
            WarmImageRetiredView {
                profile: "linux-ci".to_owned(),
                generation: 13,
                age_seconds: 18_400,
                is_deleted: true,
                reason: "unreferenced".to_owned(),
            },
            WarmImageRetiredView {
                profile: "linux-ci".to_owned(),
                generation: 14,
                age_seconds: 3_600,
                is_deleted: false,
                reason: "in use by hot pool".to_owned(),
            },
        ],
    }
}

/// Fully deleted reap outcome rendering an ok status banner.
pub fn reap_warm_ok_result() -> WarmImageReapResult {
    WarmImageReapResult {
        images: warm_images(),
        retired: vec![
            WarmImageRetiredView {
                profile: "linux-ci".to_owned(),
                generation: 12,
                age_seconds: 28_800,
                is_deleted: true,
                reason: "unreferenced".to_owned(),
            },
            WarmImageRetiredView {
                profile: "linux-ci".to_owned(),
                generation: 13,
                age_seconds: 18_400,
                is_deleted: true,
                reason: "unreferenced".to_owned(),
            },
        ],
    }
}

/// Empty reap outcome when no generations could be retired.
pub fn reap_warm_none_result() -> WarmImageReapResult {
    WarmImageReapResult {
        images: warm_images(),
        retired: Vec::new(),
    }
}

pub fn hot_guests() -> Vec<HotGuestView> {
    vec![
        HotGuestView {
            vm_name: "flan-hot-01".to_owned(),
            profile: "linux-ci".to_owned(),
            lane: "protected".to_owned(),
            state: "running".to_owned(),
            age_seconds: 1_840,
            idle_seconds: 0,
            jobs_served: 5,
            claimed_by: Some(SAMPLE_ALLOCATION_ID.to_owned()),
            drain_reason: None,
            is_machine_present: true,
        },
        HotGuestView {
            vm_name: "flan-hot-02".to_owned(),
            profile: "linux-ci".to_owned(),
            lane: "protected".to_owned(),
            state: "idle".to_owned(),
            age_seconds: 2_410,
            idle_seconds: 310,
            jobs_served: 7,
            claimed_by: None,
            drain_reason: None,
            is_machine_present: true,
        },
        HotGuestView {
            vm_name: "flan-hot-03".to_owned(),
            profile: "linux-heavy".to_owned(),
            lane: "unprotected".to_owned(),
            state: "evicted".to_owned(),
            age_seconds: 5_120,
            idle_seconds: 940,
            jobs_served: 3,
            claimed_by: None,
            drain_reason: Some("missing_domain".to_owned()),
            is_machine_present: false,
        },
    ]
}

/// Hot pool list after draining `flan-hot-02`.
pub fn drained_hot_guests() -> Vec<HotGuestView> {
    let mut rows = hot_guests();
    if let Some(guest) = rows.iter_mut().find(|row| row.vm_name == "flan-hot-02") {
        "draining".clone_into(&mut guest.state);
        guest.drain_reason = Some("operator_drain".to_owned());
    }
    rows
}

/// Hot pool list after evicting `flan-hot-02`.
pub fn evicted_hot_guests() -> Vec<HotGuestView> {
    let mut rows = hot_guests();
    if let Some(guest) = rows.iter_mut().find(|row| row.vm_name == "flan-hot-02") {
        "evicted".clone_into(&mut guest.state);
        guest.drain_reason = Some("operator_evict".to_owned());
        guest.is_machine_present = false;
    }
    rows
}

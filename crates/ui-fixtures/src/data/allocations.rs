use flanforge_wire::{
    AllocationDetail, AllocationPage, AllocationRecordView, AllocationView, EventView,
};

use super::common::{
    CLOCK_EPOCH_SECS, COMPLETED_ALLOCATION_ID, FAILED_ALLOCATION_ID, SAMPLE_ALLOCATION_ID,
    SECONDARY_ALLOCATION_ID,
};

pub fn allocations() -> Vec<AllocationView> {
    vec![
        AllocationView {
            id: SAMPLE_ALLOCATION_ID.to_owned(),
            profile: "linux-ci".to_owned(),
            repository: "acme/app".to_owned(),
            run_id: 4_812,
            run_attempt: 1,
            state: "running".to_owned(),
            mode: "hot".to_owned(),
            vm_name: "flan-hot-01".to_owned(),
            age_seconds: 145,
            cpu_count: Some(4),
            memory_mb: Some(8_192),
            storage_mb: Some(40_960),
            source: Some("fedora-ci-base-v4@14".to_owned()),
        },
        AllocationView {
            id: SECONDARY_ALLOCATION_ID.to_owned(),
            profile: "linux-heavy".to_owned(),
            repository: "acme/sdk".to_owned(),
            run_id: 904,
            run_attempt: 2,
            state: "starting".to_owned(),
            mode: "warm".to_owned(),
            vm_name: "flan-alloc-0904".to_owned(),
            age_seconds: 18,
            cpu_count: Some(8),
            memory_mb: Some(16_384),
            storage_mb: Some(81_920),
            source: Some("fedora-heavy-base-v2@12".to_owned()),
        },
    ]
}

pub fn allocation_history() -> AllocationPage {
    AllocationPage {
        items: vec![
            sample_allocation_record(),
            completed_allocation_record(),
            failed_allocation_record(),
        ],
        next_cursor: Some(FAILED_ALLOCATION_ID.to_owned()),
    }
}

pub fn allocation_detail() -> AllocationDetail {
    AllocationDetail {
        record: sample_allocation_record(),
        live: allocations().into_iter().next(),
        events: vec![
            EventView {
                id: 504,
                occurred_at_unix: CLOCK_EPOCH_SECS - 120,
                kind: "allocation_state_changed".to_owned(),
                allocation_id: Some(SAMPLE_ALLOCATION_ID.to_owned()),
                vm_name: Some("flan-hot-01".to_owned()),
                profile: Some("linux-ci".to_owned()),
                actor: Some("manager".to_owned()),
                payload: Some(r#"{"from":"starting","to":"running"}"#.to_owned()),
            },
            EventView {
                id: 503,
                occurred_at_unix: CLOCK_EPOCH_SECS - 140,
                kind: "hot_claimed".to_owned(),
                allocation_id: Some(SAMPLE_ALLOCATION_ID.to_owned()),
                vm_name: Some("flan-hot-01".to_owned()),
                profile: Some("linux-ci".to_owned()),
                actor: Some("manager".to_owned()),
                payload: Some(r#"{"lane":"protected"}"#.to_owned()),
            },
            EventView {
                id: 502,
                occurred_at_unix: CLOCK_EPOCH_SECS - 145,
                kind: "allocation_state_changed".to_owned(),
                allocation_id: Some(SAMPLE_ALLOCATION_ID.to_owned()),
                vm_name: Some("flan-hot-01".to_owned()),
                profile: Some("linux-ci".to_owned()),
                actor: Some("api".to_owned()),
                payload: Some(r#"{"to":"starting"}"#.to_owned()),
            },
        ],
    }
}

pub fn completed_allocation_detail() -> AllocationDetail {
    AllocationDetail {
        record: completed_allocation_record(),
        live: None,
        events: vec![
            EventView {
                id: 500,
                occurred_at_unix: CLOCK_EPOCH_SECS - 880,
                kind: "allocation_state_changed".to_owned(),
                allocation_id: Some(COMPLETED_ALLOCATION_ID.to_owned()),
                vm_name: Some("flan-hot-02".to_owned()),
                profile: Some("linux-ci".to_owned()),
                actor: Some("manager".to_owned()),
                payload: Some(r#"{"from":"running","to":"completed"}"#.to_owned()),
            },
            EventView {
                id: 499,
                occurred_at_unix: CLOCK_EPOCH_SECS - 1_200,
                kind: "hot_claimed".to_owned(),
                allocation_id: Some(COMPLETED_ALLOCATION_ID.to_owned()),
                vm_name: Some("flan-hot-02".to_owned()),
                profile: Some("linux-ci".to_owned()),
                actor: Some("manager".to_owned()),
                payload: Some(r#"{"lane":"protected"}"#.to_owned()),
            },
        ],
    }
}

pub fn failed_allocation_detail() -> AllocationDetail {
    AllocationDetail {
        record: failed_allocation_record(),
        live: None,
        events: vec![
            EventView {
                id: 492,
                occurred_at_unix: CLOCK_EPOCH_SECS - 2_800,
                kind: "allocation_error".to_owned(),
                allocation_id: Some(FAILED_ALLOCATION_ID.to_owned()),
                vm_name: Some("flan-alloc-0903".to_owned()),
                profile: Some("linux-heavy".to_owned()),
                actor: Some("manager".to_owned()),
                payload: Some(r#"{"reason":"runner_timeout"}"#.to_owned()),
            },
            EventView {
                id: 491,
                occurred_at_unix: CLOCK_EPOCH_SECS - 3_100,
                kind: "allocation_state_changed".to_owned(),
                allocation_id: Some(FAILED_ALLOCATION_ID.to_owned()),
                vm_name: Some("flan-alloc-0903".to_owned()),
                profile: Some("linux-heavy".to_owned()),
                actor: Some("api".to_owned()),
                payload: Some(r#"{"to":"starting"}"#.to_owned()),
            },
        ],
    }
}

fn sample_allocation_record() -> AllocationRecordView {
    AllocationRecordView {
        id: SAMPLE_ALLOCATION_ID.to_owned(),
        profile: "linux-ci".to_owned(),
        repository: "acme/app".to_owned(),
        run_id: 4_812,
        run_attempt: 1,
        state: "running".to_owned(),
        mode: "hot".to_owned(),
        vm_name: "flan-hot-01".to_owned(),
        created_at_unix: CLOCK_EPOCH_SECS - 145,
        updated_at_unix: CLOCK_EPOCH_SECS - 12,
        error: None,
        terminal_reason: None,
        warm_generation: Some(14),
    }
}

fn completed_allocation_record() -> AllocationRecordView {
    AllocationRecordView {
        id: COMPLETED_ALLOCATION_ID.to_owned(),
        profile: "linux-ci".to_owned(),
        repository: "acme/app".to_owned(),
        run_id: 4_811,
        run_attempt: 1,
        state: "completed".to_owned(),
        mode: "hot".to_owned(),
        vm_name: "flan-hot-02".to_owned(),
        created_at_unix: CLOCK_EPOCH_SECS - 1_200,
        updated_at_unix: CLOCK_EPOCH_SECS - 880,
        error: None,
        terminal_reason: Some("job_finished".to_owned()),
        warm_generation: Some(14),
    }
}

fn failed_allocation_record() -> AllocationRecordView {
    AllocationRecordView {
        id: FAILED_ALLOCATION_ID.to_owned(),
        profile: "linux-heavy".to_owned(),
        repository: "acme/sdk".to_owned(),
        run_id: 903,
        run_attempt: 1,
        state: "failed".to_owned(),
        mode: "warm".to_owned(),
        vm_name: "flan-alloc-0903".to_owned(),
        created_at_unix: CLOCK_EPOCH_SECS - 3_100,
        updated_at_unix: CLOCK_EPOCH_SECS - 2_800,
        error: Some("runner exited before job claim".to_owned()),
        terminal_reason: Some("runner_timeout".to_owned()),
        warm_generation: Some(12),
    }
}

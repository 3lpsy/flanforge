use flanforge_wire::{
    CapacityStatus, EventPage, EventView, RuntimeHealth, RuntimeStatus, StatusView, SweepView,
};

use super::common::{CLOCK_EPOCH_SECS, CLOCK_EPOCH_SECS_U64, SAMPLE_ALLOCATION_ID};
use super::pools::{degraded_warm_images, warm_images};

pub fn status() -> StatusView {
    StatusView {
        runtime: RuntimeStatus::libvirt(RuntimeHealth::Healthy, None),
        capacity: CapacityStatus {
            active_allocations: 2,
            foreign_running: 1,
            hot_running: 2,
            max_hot_vms: 4,
            max_running_vms: 8,
            committed_cpu_count: 12,
            committed_memory_mb: 24_576,
            committed_storage_mb: 163_840,
            host_cpu_count: Some(32),
            host_memory_mb: Some(65_536),
            host_storage_mb: Some(1_048_576),
            is_host_visible: true,
        },
        config_generation: 3,
        restart_pending: Vec::new(),
        advisories: Vec::new(),
        warm_images: warm_images(),
        is_warm_image_store_visible: true,
        last_sweep: Some(last_sweep()),
    }
}

pub fn degraded_status() -> StatusView {
    let mut base = status();
    base.runtime = RuntimeStatus::libvirt(
        RuntimeHealth::Degraded,
        Some("storage pool free space is below 15%"),
    );
    base.restart_pending = vec!["server.listen".to_owned(), "runtime.backend".to_owned()];
    base.advisories = vec![
        "webui.public_read_only is enabled without reverse-proxy authentication".to_owned(),
        "profile linux-ci allows privileged guest execution".to_owned(),
    ];
    base.warm_images = degraded_warm_images();
    base
}

/// Unavailable runtime where host inventory and warm store are not visible.
pub fn unavailable_status() -> StatusView {
    StatusView {
        runtime: RuntimeStatus::libvirt(
            RuntimeHealth::Unavailable,
            Some("libvirtd socket unreachable"),
        ),
        capacity: CapacityStatus {
            active_allocations: 0,
            foreign_running: 0,
            hot_running: 0,
            max_hot_vms: 4,
            max_running_vms: 8,
            committed_cpu_count: 0,
            committed_memory_mb: 0,
            committed_storage_mb: 0,
            host_cpu_count: None,
            host_memory_mb: None,
            host_storage_mb: None,
            is_host_visible: false,
        },
        config_generation: 3,
        restart_pending: Vec::new(),
        advisories: Vec::new(),
        warm_images: Vec::new(),
        is_warm_image_store_visible: false,
        last_sweep: None,
    }
}

pub fn empty_status() -> StatusView {
    StatusView {
        runtime: RuntimeStatus::libvirt(RuntimeHealth::Healthy, None),
        capacity: CapacityStatus {
            active_allocations: 0,
            foreign_running: 0,
            hot_running: 0,
            max_hot_vms: 4,
            max_running_vms: 8,
            committed_cpu_count: 0,
            committed_memory_mb: 0,
            committed_storage_mb: 0,
            host_cpu_count: Some(32),
            host_memory_mb: Some(65_536),
            host_storage_mb: Some(1_048_576),
            is_host_visible: true,
        },
        config_generation: 1,
        restart_pending: Vec::new(),
        advisories: Vec::new(),
        warm_images: Vec::new(),
        is_warm_image_store_visible: true,
        last_sweep: None,
    }
}

pub fn last_sweep() -> SweepView {
    SweepView {
        planned: 1,
        deleted: vec!["flan-stale-4799".to_owned()],
        skipped: Vec::new(),
        unaged: Vec::new(),
        pruned_records: Vec::new(),
        retired_images: 1,
        inert_reason: None,
        finished_at_unix: CLOCK_EPOCH_SECS_U64 - 600,
    }
}

pub fn events() -> EventPage {
    EventPage {
        items: vec![
            EventView {
                id: 505,
                occurred_at_unix: CLOCK_EPOCH_SECS - 110,
                kind: "allocation_state_changed".to_owned(),
                allocation_id: Some(SAMPLE_ALLOCATION_ID.to_owned()),
                vm_name: Some("flan-hot-01".to_owned()),
                profile: Some("linux-ci".to_owned()),
                actor: Some("manager".to_owned()),
                payload: Some(r#"{"to":"running"}"#.to_owned()),
            },
            EventView {
                id: 504,
                occurred_at_unix: CLOCK_EPOCH_SECS - 140,
                kind: "hot_claimed".to_owned(),
                allocation_id: Some(SAMPLE_ALLOCATION_ID.to_owned()),
                vm_name: Some("flan-hot-01".to_owned()),
                profile: Some("linux-ci".to_owned()),
                actor: Some("manager".to_owned()),
                payload: Some(r#"{"lane":"protected"}"#.to_owned()),
            },
            EventView {
                id: 503,
                occurred_at_unix: CLOCK_EPOCH_SECS - 600,
                kind: "reaper_sweep".to_owned(),
                allocation_id: None,
                vm_name: None,
                profile: None,
                actor: Some("reaper".to_owned()),
                payload: Some(r#"{"deleted":1,"retired_images":1}"#.to_owned()),
            },
            EventView {
                id: 502,
                occurred_at_unix: CLOCK_EPOCH_SECS - 1_800,
                kind: "config_reloaded".to_owned(),
                allocation_id: None,
                vm_name: None,
                profile: None,
                actor: Some("operator".to_owned()),
                payload: Some(r#"{"generation":3}"#.to_owned()),
            },
        ],
        next_cursor: Some(502),
    }
}

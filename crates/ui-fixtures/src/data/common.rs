use flanforge_wire::{EventView, LogLineView, WebuiMeta, WebuiSessionUser, WebuiUserInfo};

use crate::schema::{SseEvent, SseRoute};

/// Deterministic fixture wall clock (2025-10-09T08:53:20Z).
pub const CLOCK_EPOCH_MS: i64 = 1_760_000_000_000;
pub const CLOCK_EPOCH_SECS: i64 = 1_760_000_000;
pub const CLOCK_EPOCH_SECS_U64: u64 = 1_760_000_000;

/// Primary live sample allocation ID referenced across list, detail, history, and SSE routes.
pub const SAMPLE_ALLOCATION_ID: &str = "alloc-01j9k2m3n4p5q6r7";

/// Secondary live sample allocation ID used for bulk cancel partial-failure coverage.
pub const SECONDARY_ALLOCATION_ID: &str = "alloc-01j9k2m3n4p5q6r8";

/// Terminal completed sample allocation ID referenced across history and detail routes.
pub const COMPLETED_ALLOCATION_ID: &str = "alloc-01j9k2m3n4p5q6r0";

/// Terminal failed sample allocation ID referenced across history and detail routes.
pub const FAILED_ALLOCATION_ID: &str = "alloc-01j9k2m3n4p5q6q9";

pub fn meta(signed_in: bool) -> WebuiMeta {
    if signed_in {
        WebuiMeta {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            backend: "libvirt".to_owned(),
            authdb_enabled: true,
            oidc_enabled: true,
            public_read_only: false,
            needs_bootstrap: false,
            user: Some(WebuiSessionUser {
                id: 1,
                username: "operator".to_owned(),
                auth_source: "authdb".to_owned(),
            }),
            rum: None,
        }
    } else {
        WebuiMeta {
            version: String::new(),
            backend: String::new(),
            authdb_enabled: true,
            oidc_enabled: true,
            public_read_only: false,
            needs_bootstrap: false,
            user: None,
            rum: None,
        }
    }
}

pub fn public_readonly_meta() -> WebuiMeta {
    WebuiMeta {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        backend: "libvirt".to_owned(),
        authdb_enabled: true,
        oidc_enabled: true,
        public_read_only: true,
        needs_bootstrap: false,
        user: None,
        rum: None,
    }
}

pub fn bootstrap_meta() -> WebuiMeta {
    WebuiMeta {
        version: String::new(),
        backend: String::new(),
        authdb_enabled: true,
        oidc_enabled: false,
        public_read_only: false,
        needs_bootstrap: true,
        user: None,
        rum: None,
    }
}

pub fn no_auth_meta() -> WebuiMeta {
    WebuiMeta {
        version: String::new(),
        backend: String::new(),
        authdb_enabled: false,
        oidc_enabled: false,
        public_read_only: false,
        needs_bootstrap: false,
        user: None,
        rum: None,
    }
}

pub fn oidc_only_meta() -> WebuiMeta {
    WebuiMeta {
        version: String::new(),
        backend: String::new(),
        authdb_enabled: false,
        oidc_enabled: true,
        public_read_only: false,
        needs_bootstrap: false,
        user: None,
        rum: None,
    }
}

pub fn users(populated: bool) -> Vec<WebuiUserInfo> {
    let mut rows = vec![WebuiUserInfo {
        id: 1,
        username: "operator".to_owned(),
        auth_source: "authdb".to_owned(),
        created_at_unix: CLOCK_EPOCH_SECS - 86_400 * 30,
    }];
    if populated {
        rows.push(WebuiUserInfo {
            id: 2,
            username: "builder-bot".to_owned(),
            auth_source: "authdb".to_owned(),
            created_at_unix: CLOCK_EPOCH_SECS - 86_400 * 14,
        });
        rows.push(WebuiUserInfo {
            id: 3,
            username: "sso-admin".to_owned(),
            auth_source: "oidc".to_owned(),
            created_at_unix: CLOCK_EPOCH_SECS - 86_400 * 7,
        });
    }
    rows
}

pub fn sse_events() -> Result<Vec<SseRoute>, serde_json::Error> {
    let base_ms: u64 = 1_760_000_000_000;
    let logs = [
        (
            101_u64,
            "INFO",
            "flanforge_manager::allocation",
            "claimed hot guest flan-hot-01 for acme/app run 4812.1",
        ),
        (
            102_u64,
            "INFO",
            "flanforge_runtime_libvirt::domain",
            "domain flan-alloc-0904 reached running state in 1.8s",
        ),
        (
            103_u64,
            "WARN",
            "flanforge_manager::warm",
            "warm image linux-heavy generation 11 marked unreferenced after promotion",
        ),
        (
            104_u64,
            "ERROR",
            "flanforge_manager::hot",
            "hot guest flan-hot-03 disappeared from runtime inventory; marking gone",
        ),
    ];

    let mut log_frames = Vec::with_capacity(logs.len());
    for (index, (seq, level, target, message)) in logs.into_iter().enumerate() {
        let offset = u64::try_from(index).unwrap_or(0) * 1_500;
        log_frames.push(SseEvent::message(
            seq.to_string(),
            &LogLineView {
                seq,
                ts_unix_ms: base_ms - 5_000 + offset,
                level: level.to_owned(),
                target: target.to_owned(),
                message: message.to_owned(),
            },
        )?);
    }

    let feed_frame = SseEvent::message(
        "506",
        &EventView {
            id: 506,
            occurred_at_unix: CLOCK_EPOCH_SECS - 5,
            kind: "hot_claimed".to_owned(),
            allocation_id: Some(SAMPLE_ALLOCATION_ID.to_owned()),
            vm_name: Some("flan-hot-01".to_owned()),
            profile: Some("linux-ci".to_owned()),
            actor: Some("manager".to_owned()),
            payload: Some(r#"{"lane":"protected"}"#.to_owned()),
        },
    )?;

    let alloc_frame = SseEvent::message(
        "1",
        &serde_json::json!({
            "id": SAMPLE_ALLOCATION_ID,
            "state": "running",
            "error": serde_json::Value::Null,
            "updated_at_unix": CLOCK_EPOCH_SECS - 12,
        }),
    )?;

    Ok(vec![
        SseRoute {
            path: "/api/v1/logs/stream".to_owned(),
            events: log_frames,
        },
        SseRoute {
            path: "/api/v1/events/stream".to_owned(),
            events: vec![feed_frame],
        },
        SseRoute {
            path: format!("/api/v1/allocations/{SAMPLE_ALLOCATION_ID}/stream"),
            events: vec![alloc_frame],
        },
    ])
}

/// Log stream carrying an explicit `gap` frame so the UI renders the gap badge.
pub fn degraded_sse_events() -> Result<Vec<SseRoute>, serde_json::Error> {
    let base_ms: u64 = 1_760_000_000_000;
    let frames = vec![
        SseEvent::message(
            "201",
            &LogLineView {
                seq: 201,
                ts_unix_ms: base_ms - 4_000,
                level: "WARN".to_owned(),
                target: "flanforge_manager::storage".to_owned(),
                message: "storage pool free space is below 15%".to_owned(),
            },
        )?,
        SseEvent::named("gap", None, &serde_json::json!({ "dropped": 12 }))?,
        SseEvent::message(
            "214",
            &LogLineView {
                seq: 214,
                ts_unix_ms: base_ms - 1_000,
                level: "ERROR".to_owned(),
                target: "flanforge_manager::warm".to_owned(),
                message: "quarantined warm image linux-heavy generation 12".to_owned(),
            },
        )?,
    ];
    Ok(vec![SseRoute {
        path: "/api/v1/logs/stream".to_owned(),
        events: frames,
    }])
}

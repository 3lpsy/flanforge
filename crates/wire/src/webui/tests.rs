use super::*;

#[test]
fn user_info_round_trips() {
    let info = WebuiUserInfo {
        id: 7,
        username: "dev".to_owned(),
        auth_source: "authdb".to_owned(),
        created_at_unix: 1_000,
    };
    let text = serde_json::to_string(&info).unwrap_or_else(|error| unreachable!("{error}"));
    let back: WebuiUserInfo =
        serde_json::from_str(&text).unwrap_or_else(|error| unreachable!("{error}"));
    assert_eq!(back, info);
}

#[test]
fn resident_terminal_allocations_are_terminal_for_polling() {
    let value = serde_json::json!({
        "record": { "id": "a", "profile": "test", "repository": "owner/project",
            "run_id": 1, "run_attempt": 1, "state": "running", "mode": "warm", "vm_name": "guest",
            "created_at_unix": 1, "updated_at_unix": 2 },
        "live": { "id": "a", "profile": "test", "repository": "owner/project", "run_id": 1,
            "run_attempt": 1, "state": "running", "mode": "warm", "vm_name": "guest", "age_seconds": 1 },
        "events": []
    });
    let mut detail: AllocationDetail =
        serde_json::from_value(value).unwrap_or_else(|error| unreachable!("fixture: {error}"));
    assert!(!detail.is_terminal());
    for state in ["completed", "failed", "cancelled"] {
        detail.record.state = state.into();
        assert!(detail.live.is_some());
        assert!(detail.is_terminal());
    }
}

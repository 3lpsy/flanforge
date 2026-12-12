use super::*;

#[test]
fn logout_invalidates_inflight_meta_and_blocks_new_adoption_until_acknowledged()
-> Result<(), &'static str> {
    let mut gate = SessionGate::default();
    let stale = gate.begin_refresh().ok_or("idle session permits refresh")?;
    let logout = gate.begin_auth();
    assert!(!gate.is_current_refresh(stale));
    assert_eq!(gate.begin_refresh(), None);
    gate.end_auth(logout);
    assert!(!gate.is_current_refresh(stale));
    let fresh = gate
        .begin_refresh()
        .ok_or("acknowledged logout permits a new refresh")?;
    assert!(gate.is_current_refresh(fresh));
    Ok(())
}

#[test]
fn old_auth_completion_or_cancel_cannot_release_newer_auth_attempt() {
    let mut gate = SessionGate::default();
    let old = gate.begin_auth();
    let newer = gate.begin_auth();
    assert!(!gate.is_current_auth(old));
    gate.end_auth(old);
    assert_eq!(gate.begin_refresh(), None);
    assert!(gate.is_current_auth(newer));
    gate.end_auth(newer);
    assert!(gate.begin_refresh().is_some());
}

#[test]
fn last_requested_metadata_response_wins_even_if_responses_complete_out_of_order()
-> Result<(), &'static str> {
    let mut gate = SessionGate::default();
    let old = gate.begin_refresh().ok_or("idle session permits refresh")?;
    let newest = gate
        .begin_refresh()
        .ok_or("newer metadata request permits refresh")?;
    assert!(!gate.is_current_refresh(old));
    assert!(gate.is_current_refresh(newest));
    Ok(())
}

use super::*;

fn view(managed: &[&str], retiring: &[&str]) -> ConfigView {
    ConfigView {
        document: serde_json::json!({}),
        effective: serde_json::json!({}),
        schema: Vec::new(),
        version: String::new(),
        restart_pending: Vec::new(),
        generation: 0,
        writable: true,
        managed_profiles: managed.iter().map(|name| (*name).to_owned()).collect(),
        retiring_profiles: retiring.iter().map(|name| (*name).to_owned()).collect(),
    }
}

#[test]
fn managed_profiles_are_badged_and_lose_their_controls() {
    let config = view(&["example", "old"], &["old"]);
    assert_eq!(profile_badge(&config, "example"), Some("managed by config"));
    assert_eq!(
        profile_badge(&config, "old"),
        Some("managed by config, removal pending")
    );
    assert!(!is_profile_editable(&config, "example"));
    assert!(!is_profile_editable(&config, "old"));
}

#[test]
fn web_ui_profiles_keep_their_controls() {
    let config = view(&["example"], &[]);
    assert_eq!(profile_badge(&config, "ui-only"), None);
    assert!(is_profile_editable(&config, "ui-only"));
    let read_only = ConfigView {
        writable: false,
        ..config
    };
    assert!(!is_profile_editable(&read_only, "ui-only"));
}

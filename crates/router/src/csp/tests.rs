use super::{POLICY, policy, with_rum_origin};

#[test]
fn scripts_run_only_from_files() {
    let script = POLICY
        .split("; ")
        .find(|directive| directive.starts_with("script-src"));
    assert_eq!(script, Some("script-src 'self' 'wasm-unsafe-eval'"));
    assert!(POLICY.contains("; connect-src 'self';"));
}

#[test]
fn a_rum_site_joins_connect_src_and_nothing_else() {
    assert_eq!(policy(None), POLICY);
    let with_site = with_rum_origin("https://rum.example:8443");
    assert!(with_site.contains("; connect-src 'self' https://rum.example:8443; frame-ancestors"));
    assert_eq!(with_site.replace(" https://rum.example:8443", ""), POLICY);
    assert_eq!(policy(Some("https://rum.example:8443")), with_site.as_str());
}

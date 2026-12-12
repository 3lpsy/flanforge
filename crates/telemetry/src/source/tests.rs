use super::*;

#[test]
fn explicit_revision_keeps_priority_over_the_shared_build_fallback() {
    let explicit = "0123456789abcdef0123456789abcdef01234567";
    let fallback = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    assert_eq!(
        select_revision(Some(explicit), Some(fallback)),
        Some(explicit)
    );
    assert_eq!(select_revision(None, Some(fallback)), Some(fallback));
    assert_eq!(select_revision(Some("invalid"), Some(fallback)), None);
}

#[test]
fn absent_and_malformed_metadata_are_omitted() {
    assert_eq!(select_revision(None, None), None);
    for invalid in [
        "",
        "branch-name",
        "https://example.invalid/?secret",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/",
    ] {
        assert_eq!(select_revision(None, Some(invalid)), None);
    }
}

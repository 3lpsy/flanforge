use crate::{
    bounded_text, is_glob_match, is_safe_git_ref, is_safe_git_ref_pattern, is_supported_libvirt_uri,
};

#[test]
fn authenticated_libvirt_transports_are_supported() {
    for uri in [
        "qemu:///system",
        "qemu:///session",
        "qemu+unix:///system",
        "qemu+ssh://host/system",
        "qemu+ssh://operator@host.example/system",
        "qemu+ssh://host.example:2222/system",
        "qemu+tls://host.example/system",
        "test:///default",
    ] {
        assert!(is_supported_libvirt_uri(uri, false), "refused {uri}");
    }
}

#[test]
fn clear_text_libvirt_transport_needs_the_operator_opt_in() {
    assert!(!is_supported_libvirt_uri("qemu+tcp://host/system", false));
    assert!(is_supported_libvirt_uri("qemu+tcp://host/system", true));
}

#[test]
fn unsupported_libvirt_uris_are_refused() {
    for uri in [
        "",
        "qemu:///",
        "qemu:///systemd",
        "qemu://host/system",
        "xen:///system",
        "qemu+rdp://host/system",
        "qemu+ssh:///system",
        "qemu+ssh://@host/system",
        "qemu+ssh://host:/system",
        "qemu+ssh://host:70000/system",
        "qemu+ssh://ho st/system",
        "qemu+tls://host/system?no_verify=1",
        "qemu+ssh://host/system#fragment",
        "qemu+ssh://.host/system",
        "qemu+ssh://host../system",
        "/var/run/libvirt/libvirt-sock",
        "test:///tmp/node.xml",
        "test://host/default",
    ] {
        assert!(!is_supported_libvirt_uri(uri, true), "accepted {uri}");
    }
}

#[test]
fn a_pattern_without_wildcards_matches_only_itself() {
    assert!(is_glob_match("refs/heads/main", "refs/heads/main"));
    for other in [
        "refs/heads/mainx",
        "refs/heads/main/x",
        "xrefs/heads/main",
        "refs/heads/mai",
        "",
    ] {
        assert!(!is_glob_match("refs/heads/main", other), "matched {other}");
    }
}

#[test]
fn wildcards_are_anchored_at_both_ends() {
    assert!(is_glob_match("refs/tags/v*", "refs/tags/v1.2.3"));
    assert!(is_glob_match("refs/tags/v*", "refs/tags/v"));
    assert!(!is_glob_match("refs/tags/v*", "refs/tags/other"));
    assert!(!is_glob_match("refs/tags/v*", "xrefs/tags/v1"));
    assert!(!is_glob_match("*.yml", "apple.yml.bak"));
    assert!(is_glob_match("*.yml", "apple.yml"));
}

#[test]
fn a_star_crosses_path_separators_and_a_question_mark_takes_exactly_one() {
    assert!(is_glob_match("refs/heads/*", "refs/heads/feature/apple"));
    assert!(is_glob_match("*", "anything/at/all"));
    assert!(is_glob_match("", ""));
    assert!(!is_glob_match("", "x"));

    assert!(is_glob_match("ios-v?", "ios-v1"));
    assert!(!is_glob_match("ios-v?", "ios-v"));
    assert!(!is_glob_match("ios-v?", "ios-v12"));
}

#[test]
fn repeated_wildcards_terminate_without_backtracking_blowup() {
    let pattern = "refs/heads/*a*a*a*a*a*a*a*a*a*b";
    let value = format!("refs/heads/{}", "a".repeat(2_048));
    assert!(!is_glob_match(pattern, &value));
    assert!(is_glob_match(pattern, &format!("{value}b")));
    assert!(is_glob_match("****", "abc"));
}

#[test]
fn ref_patterns_allow_wildcards_but_keep_every_other_rule() {
    for valid in ["refs/tags/v*", "refs/heads/*", "refs/heads/release-?"] {
        assert!(is_safe_git_ref_pattern(valid), "rejected {valid}");
        assert!(!is_safe_git_ref(valid), "plain rule accepted {valid}");
    }
    for invalid in ["*", "heads/*", "refs/heads/../*", "refs/heads/*;touch"] {
        assert!(!is_safe_git_ref_pattern(invalid), "accepted {invalid}");
    }
}

#[test]
fn truncates_only_at_utf8_boundaries() {
    assert_eq!(
        bounded_text(format!("{}é", "x".repeat(511)), 512),
        "x".repeat(511)
    );
    assert_eq!(
        bounded_text(format!("{}€", "x".repeat(510)), 512),
        "x".repeat(510)
    );
    assert_eq!(bounded_text("🦀", 3), "");
    assert_eq!(bounded_text("🦀", 4), "🦀");
}

#[test]
fn git_refs_have_a_conservative_command_safe_shape() {
    for valid in [
        "refs/heads/main",
        "refs/heads/feature/apple-build_1",
        "refs/tags/v1.2.3",
    ] {
        assert!(is_safe_git_ref(valid), "rejected {valid}");
    }
    for invalid in [
        "main",
        "refs/heads/main;touch",
        "refs/heads/main branch",
        "refs/heads/../main",
        "refs//main",
        "refs/heads/.hidden",
        "refs/heads/main.lock",
        "refs/heads/main/",
    ] {
        assert!(!is_safe_git_ref(invalid), "accepted {invalid}");
    }
}

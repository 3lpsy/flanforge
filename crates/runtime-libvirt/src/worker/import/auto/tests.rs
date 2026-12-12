use super::*;

#[test]
fn candidates_pair_manifests_with_siblings_and_skip_orphans() {
    let root = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let versioned = root.path().join("base-1");
    std::fs::create_dir(&versioned).unwrap_or_else(|error| unreachable!("{error}"));
    for (dir, name) in [
        (root.path(), "top"),
        (versioned.as_path(), "flanforge-base"),
    ] {
        std::fs::write(dir.join(format!("{name}.qcow2")), b"qcow2")
            .unwrap_or_else(|error| unreachable!("{error}"));
        std::fs::write(dir.join(format!("{name}.manifest.json")), b"{}")
            .unwrap_or_else(|error| unreachable!("{error}"));
    }
    // Orphan manifest, unpaired image, and an invalid name are all skipped.
    std::fs::write(root.path().join("orphan.manifest.json"), b"{}")
        .unwrap_or_else(|error| unreachable!("{error}"));
    std::fs::write(root.path().join("unpaired.qcow2"), b"qcow2")
        .unwrap_or_else(|error| unreachable!("{error}"));
    std::fs::write(root.path().join("-bad.manifest.json"), b"{}")
        .unwrap_or_else(|error| unreachable!("{error}"));
    std::fs::write(root.path().join("-bad.qcow2"), b"qcow2")
        .unwrap_or_else(|error| unreachable!("{error}"));

    let candidates = collect_candidates(root.path(), MAX_SCAN_DEPTH)
        .unwrap_or_else(|error| unreachable!("{error}"));
    let names = candidates
        .iter()
        .map(|candidate| candidate.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, ["flanforge-base", "top"]);
}

#[test]
fn the_scan_does_not_descend_past_the_versioned_level() {
    let root = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let deep = root.path().join("a").join("b");
    std::fs::create_dir_all(&deep).unwrap_or_else(|error| unreachable!("{error}"));
    std::fs::write(deep.join("deep.qcow2"), b"qcow2")
        .unwrap_or_else(|error| unreachable!("{error}"));
    std::fs::write(deep.join("deep.manifest.json"), b"{}")
        .unwrap_or_else(|error| unreachable!("{error}"));
    let candidates = collect_candidates(root.path(), MAX_SCAN_DEPTH)
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert!(candidates.is_empty(), "not empty: {candidates:?}");
}

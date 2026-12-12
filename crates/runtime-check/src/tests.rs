use crate::{daemon::configure, request::Request};
use std::{fs::Permissions, os::unix::fs::PermissionsExt, path::PathBuf};
use toml_edit::DocumentMut;

type Outcome = Result<(), String>;

// A private work root, as forge-ci prepares it whatever the umask.
fn private() -> Result<tempfile::TempDir, String> {
    tempfile::Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir()
        .map_err(|e| e.to_string())
}

fn request(inventory: &[&str], work: PathBuf) -> Request {
    Request {
        schema: 1,
        bundle_root: PathBuf::from("/work/source/__forge_ci_bundle"),
        results_path: work.join("results.json"),
        work_root: work,
        inventory: inventory.iter().map(|case| (*case).to_owned()).collect(),
    }
}

#[test]
fn inventory_names_known_cases_once() -> Outcome {
    let work = private()?;
    let path = work.path().to_path_buf();
    assert_eq!(
        request(&["health", "rum-off"], path.clone()).ensure_valid(),
        Ok(())
    );
    for bad in [&[][..], &["health", "health"], &["browser"]] {
        assert!(
            request(bad, path.clone()).ensure_valid().is_err(),
            "{bad:?}"
        );
    }
    Ok(())
}

#[test]
fn paths_stay_absolute_disjoint_and_private() -> Outcome {
    let directory = private()?;
    let work = directory.path().to_path_buf();
    let mut relative = request(&["health"], work.clone());
    relative.bundle_root = PathBuf::from("bundle");
    assert!(relative.ensure_valid().is_err());
    let mut inside = request(&["health"], work.clone());
    inside.bundle_root = work.join("bundle");
    assert!(inside.ensure_valid().is_err());
    let mut elsewhere = request(&["health"], work.clone());
    elsewhere.results_path = PathBuf::from("/tmp/results.json");
    assert!(elsewhere.ensure_valid().is_err());
    std::fs::set_permissions(&work, Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    assert!(
        request(&["health"], work).ensure_valid().is_err(),
        "a shared work root"
    );
    Ok(())
}

#[test]
fn the_executable_sits_under_bin_in_bundles_and_images() {
    let mut image = request(&["layout"], PathBuf::from("/w"));
    image.bundle_root = PathBuf::from("/job/source/usr/local");
    assert_eq!(
        image.executable(),
        PathBuf::from("/job/source/usr/local/bin/flanforged")
    );
}

// The shipped starter keeps every other choice; only loopback, state and the mock hypervisor move.
#[test]
fn the_check_configuration_points_the_starter_at_the_mock() -> Outcome {
    let starter = include_str!("../../../config.libvirt.example.toml");
    let configured = configure(starter, 9999, std::path::Path::new("/state"))?;
    let document: DocumentMut = configured.parse().map_err(|e| format!("{e}"))?;
    let read = |table: &str, key: &str| document[table][key].as_str().map(str::to_owned);
    let backend = |key: &str| {
        document["runtime"]["backend"][key]
            .as_str()
            .map(str::to_owned)
    };
    assert_eq!(read("server", "listen").as_deref(), Some("127.0.0.1:9999"));
    assert_eq!(
        read("runtime", "state_dir").as_deref(),
        Some("/state/runtime")
    );
    assert_eq!(backend("uri").as_deref(), Some("test:///default"));
    assert_eq!(backend("pool").as_deref(), Some("default-pool"));
    assert_eq!(backend("network").as_deref(), Some("default"));
    assert_eq!(
        read("forgejo", "api_token_file").as_deref(),
        Some("/state/forgejo-token")
    );
    assert_eq!(
        document["guest"]["channel"].as_str(),
        Some("agent"),
        "the starter's other settings stay"
    );
    Ok(())
}

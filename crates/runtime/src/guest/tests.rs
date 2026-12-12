use super::input::GuestRunnerInput;
use super::marker::retention_marker_script;
use super::paths::{temporary_guest_paths, temporary_guest_patterns};
use super::reachability::{reachability_script, unreachable_message};
use super::script::runner_script;
use super::tailscale::daemon;
use crate::channel::GuestExit;
use flanforge_config_model::RuntimeBackendKind;
use validator::Validate;

#[test]
fn legacy_temporary_path_metadata_is_not_a_retention_command() {
    let marker = retention_marker_script();
    assert_eq!(temporary_guest_paths().len(), 3);
    assert_eq!(temporary_guest_patterns().len(), 3);
    for value in temporary_guest_paths()
        .iter()
        .chain(temporary_guest_patterns())
    {
        assert!(!marker.contains(value), "{value}: {marker}");
    }
}

/// The join wipes this directory, so a wrong path leaves the machine key in place.
#[test]
fn tailscale_daemon_is_selected_by_guest_platform() {
    let tart = daemon(RuntimeBackendKind::Tart);
    assert_eq!(tart.cli, "/opt/homebrew/bin/tailscale");
    assert_eq!(tart.state, "/Library/Tailscale");
    assert_eq!(tart.start.first(), Some(&"/bin/launchctl"));
    let libvirt = daemon(RuntimeBackendKind::Libvirt);
    assert_eq!(libvirt.cli, "/usr/bin/tailscale");
    assert_eq!(libvirt.state, "/var/lib/tailscale");
    assert_eq!(
        libvirt.stop,
        ["/usr/bin/systemctl", "stop", "tailscaled.service"]
    );
}

/// CORE-321: Forgejo publishes the job handle as opaque, so any bounded
/// shell-safe token is accepted while the runner registration UUID stays one.
#[test]
fn an_opaque_job_handle_is_accepted_but_an_unbounded_or_hostile_one_is_not() {
    let input = |handle: &str| GuestRunnerInput {
        runner_path: "/usr/local/bin/forgejo-runner".into(),
        server_url: "https://git.example".into(),
        uuid: "392c9434-6bb9-454b-b9ff-646875cf6691".into(),
        label: "macos-allocation:host".into(),
        handle: handle.to_owned(),
    };
    let longest = "a".repeat(128);
    for handle in [
        "job_01HZX3QK",
        "33ba7d51-59c6-44f8-9d2b-1b94f4033973",
        "forgejo:run.42-1",
        longest.as_str(),
    ] {
        assert!(input(handle).validate().is_ok(), "{handle}");
    }

    let too_long = "a".repeat(129);
    for handle in [
        "",
        too_long.as_str(),
        "$(touch /tmp/host)",
        "job'01HZX3QK",
        "job 01HZX3QK",
        "job;touch",
        "job\n01HZX3QK",
    ] {
        assert!(input(handle).validate().is_err(), "{handle:?}");
    }

    // The runner registration UUID is a real UUID upstream and stays checked.
    let mut opaque_uuid = input("job_01HZX3QK");
    opaque_uuid.uuid = "runner_01HZX3QK".into();
    assert!(opaque_uuid.validate().is_err());
}

/// The bounded charset replaces the UUID check only because every interpolated
/// value reaches the guest as a single-quoted shell word (CORE-321).
#[test]
fn the_runner_command_single_quotes_the_job_handle() {
    let script = runner_script(
        "/usr/local/bin/forgejo-runner",
        "https://git.example",
        "392c9434-6bb9-454b-b9ff-646875cf6691",
        "macos-allocation:host",
        "job_01HZX3QK",
        "/tmp/runner.log",
    );
    assert!(script.contains("--handle 'job_01HZX3QK'"), "{script}");
}

/// Names zsh, the Tart accounts' login shell, refuses to assign (`status`,
/// `pipestatus`) or ties to other state (`path` is `PATH`, `argv` is `$@`).
const ZSH_RESERVED: [&str; 4] = ["status", "pipestatus", "path", "argv"];

/// The zsh-reserved names a generated guest script assigns.
pub(super) fn zsh_reserved_assignments(script: &str) -> Vec<String> {
    script
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '='))
        .filter_map(|word| word.split_once('=').map(|(name, _)| name))
        .filter(|name| ZSH_RESERVED.contains(name))
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_runner_script_assigns_no_zsh_reserved_name() {
    let script = runner_script(
        "/Users/runner/bin/forgejo-runner",
        "https://git.example",
        "392c9434-6bb9-454b-b9ff-646875cf6691",
        "macos-allocation:host",
        "job_01HZX3QK",
        "/tmp/runner.log",
    );
    assert_eq!(
        zsh_reserved_assignments(&script),
        Vec::<String>::new(),
        "{script}"
    );
    assert_eq!(
        zsh_reserved_assignments("x=1; status=$?; exit \"$status\""),
        ["status"]
    );
}

/// Runs the reachability script against a stand-in curl that fails with
/// `code` until its `successes_after`-th call.
#[cfg(unix)]
fn reachability_exit(code: i32, successes_after: u32, wait: u32) -> (Option<i32>, usize) {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let calls = directory.path().join("calls");
    let curl = directory.path().join("curl");
    let source = format!(
        "#!/bin/sh\necho \"$*\" >> '{calls}'\n[ \"$(/usr/bin/wc -l < '{calls}')\" -ge {successes_after} ] || exit {code}\n",
        calls = calls.display(),
    );
    std::fs::write(&curl, source).unwrap_or_else(|error| unreachable!("fixture: {error}"));
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o700))
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let script = reachability_script(
        &curl.to_string_lossy(),
        "https://git.example/api/v1/version",
        wait,
        0,
    );
    let status = std::process::Command::new("/bin/sh")
        .args(["-c", &script])
        .status()
        .unwrap_or_else(|error| unreachable!("shell: {error}"));
    let attempts = std::fs::read_to_string(calls).unwrap_or_default();
    assert!(
        attempts
            .lines()
            .all(|line| line.ends_with(" https://git.example/api/v1/version")),
        "{attempts}"
    );
    (status.code(), attempts.lines().count())
}

/// A guest whose route appears late is waited for; one that never gets it
/// fails with curl's own last code, which is what the error names.
#[cfg(unix)]
#[test]
fn the_reachability_check_retries_inside_its_wait_and_reports_the_last_failure() {
    assert_eq!(reachability_exit(6, 1, 30), (Some(0), 1));
    assert_eq!(reachability_exit(7, 3, 30), (Some(0), 3));
    assert_eq!(reachability_exit(6, u32::MAX, 0), (Some(6), 1));

    let missing = reachability_script("/nonexistent/curl", "https://git.example/", 30, 0);
    let status = std::process::Command::new("/bin/sh")
        .args(["-c", &missing])
        .status()
        .unwrap_or_else(|error| unreachable!("shell: {error}"));
    assert_eq!(status.code(), Some(127));
}

#[test]
fn the_reachability_check_sends_no_credential_and_names_its_failure() {
    let script = reachability_script("/usr/bin/curl", "https://git.example/", 90, 2);
    for forbidden in ["--insecure", " -k ", "--header", "--user", "token"] {
        assert!(!script.contains(forbidden), "{forbidden}: {script}");
    }
    assert_eq!(zsh_reserved_assignments(&script), Vec::<String>::new());

    for (exit, message) in [
        (6, "DNS lookup failed after 90s"),
        (7, "connection refused or no route after 90s"),
        (28, "request timed out after 90s"),
        (35, "TLS handshake failed after 90s"),
        (60, "TLS certificate is not trusted after 90s"),
        (52, "curl exit 52 after 90s"),
    ] {
        assert_eq!(
            unreachable_message(GuestExit::Code(exit)),
            format!("guest cannot reach Forgejo before the runner start: {message}")
        );
    }
    assert_eq!(
        unreachable_message(GuestExit::Code(127)),
        "guest cannot check that it reaches Forgejo: the image has no /usr/bin/curl"
    );
}

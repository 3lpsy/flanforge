use std::{
    collections::BTreeSet,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use url::Url;

use super::*;
use crate::guest::GuestSession;

const KEY: &str = "headscale-preauth-secret-value";
const KEY_FILE_PREFIX: &str = "flanforged-tailscale-preauth-key.";

/// The unpinned session every Tart guest is driven through.
fn session() -> GuestSession {
    GuestSession::configured("127.0.0.1").unwrap_or_else(|error| unreachable!("fixture: {error}"))
}

fn position(script: &str, needle: &str) -> usize {
    script
        .find(needle)
        .unwrap_or_else(|| unreachable!("{needle} is missing from {script}"))
}

#[test]
fn script_uses_file_credential_and_quotes_each_argument() {
    let script = tailscale_script(
        &TART_TAILSCALE,
        "https://headscale.example/",
        Some("ci-guest"),
        &[
            "--accept-dns=false".into(),
            "--advertise-tags=tag:ci".into(),
            "--hostname=$(touch /tmp/host)".into(),
        ],
        "runner",
    );
    assert!(script.contains("mktemp '/tmp/flanforged-tailscale-preauth-key.XXXXXX'"));
    assert!(script.contains("\"--auth-key=file:$key_path\""));
    assert!(script.contains("chmod 0600"));
    assert!(script.contains("'--login-server=https://headscale.example/'"));
    assert!(script.contains("'--hostname=ci-guest'"));
    assert!(script.contains("'--accept-dns=false'"));
    assert!(script.contains("'--advertise-tags=tag:ci'"));
    assert!(script.contains("'--hostname=$(touch /tmp/host)'"));
    assert!(!script.contains("--auth-key=$key"));
    // An external printf would put the key in an argv other accounts can read.
    assert!(script.contains("; printf %s \"$key\" > \"$key_path\""));
    assert!(!script.contains("/usr/bin/printf"));
    assert!(script.contains("unset key"));
    assert!(script.contains("trap cleanup EXIT"));
    assert!(!script.contains("logout"), "{script}");
    let extra_hostname = position(&script, "'--hostname=$(touch /tmp/host)'");
    let owned_login = position(&script, "'--login-server=https://headscale.example/'");
    let owned_hostname = position(&script, "'--hostname=ci-guest'");
    let auth_key = position(&script, "\"--auth-key=file:$key_path\"");
    assert!(extra_hostname < owned_login);
    assert!(owned_login < owned_hostname);
    assert!(owned_hostname < auth_key);
    // Stop, wipe, start, join, then the status that decides.
    let stop = position(&script, "sudo -n '/bin/sh' '-c' '/bin/launchctl bootout");
    let wipe = position(&script, "sudo -n /bin/rm -rf '/Library/Tailscale'");
    let start = position(&script, "sudo -n '/bin/launchctl' 'bootstrap'");
    let login = position(&script, "sudo -n '/opt/homebrew/bin/tailscale' up");
    let status = script
        .rfind("'/opt/homebrew/bin/tailscale' status --json |")
        .unwrap_or_else(|| unreachable!("status"));
    assert!(stop < wipe);
    assert!(wipe < start);
    assert!(start < login);
    assert!(login < status);
}

#[test]
fn login_reasserts_the_configured_operator_before_the_status_check() {
    let script = tailscale_script(
        &LIBVIRT_TAILSCALE,
        "https://headscale.example/",
        None,
        &[],
        "builder",
    );
    let login = position(&script, "tailscale' up");
    let operator = position(&script, "'--operator=builder'");
    let status = script
        .rfind("tailscale' status")
        .unwrap_or_else(|| unreachable!("status"));
    assert!(login < operator);
    assert!(operator < status);
}

/// One run of the generated join under `/bin/sh`, with every root command and
/// the CLI replaced by fakes that log what they were asked to do.
struct JoinRun {
    is_success: bool,
    code: Option<i32>,
    log: Vec<String>,
    is_state_kept: bool,
    seen_key: Option<String>,
}

fn run_join(stop_exit: u8, start_exit: u8, up_exit: u8, running: bool) -> JoinRun {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let bin = directory.path().join("bin");
    std::fs::create_dir(&bin).unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let log = directory.path().join("log");
    let seen = directory.path().join("seen-key");
    let state = directory.path().join("state");
    std::fs::create_dir(&state).unwrap_or_else(|error| unreachable!("fixture: {error}"));
    std::fs::write(state.join("tailscaled.state"), "machine key")
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let logged = shell_quote(&log.to_string_lossy());
    // `sudo -n` is the only form the join may use, since nobody can answer a prompt.
    let _ = flanforge_test_support::executable(
        &bin,
        "sudo",
        "[ \"$1\" = -n ] || exit 97\nshift\nexport FAKE_ROOT=yes\nexec \"$@\"\n",
    );
    let stop = flanforge_test_support::executable(
        directory.path(),
        "stop",
        &format!("printf 'stop\\n' >> {logged}\nexit {stop_exit}\n"),
    );
    let start = flanforge_test_support::executable(
        directory.path(),
        "start",
        &format!("printf 'start\\n' >> {logged}\nexit {start_exit}\n"),
    );
    let backend_state = if running { "Running" } else { "NeedsLogin" };
    let cli = flanforge_test_support::executable(
        directory.path(),
        "tailscale",
        &format!(
            "[ \"$FAKE_ROOT\" = yes ] || exit 97\nprintf '%s\\n' \"$*\" >> {logged}\ncase \"$1\" in\n  status) printf '{{\"BackendState\":\"{backend_state}\"}}\\n' ;;\n  up) for argument; do case \"$argument\" in --auth-key=file:*) /bin/cat \"${{argument#--auth-key=file:}}\" > {seen} ;; esac; done; exit {up_exit} ;;\nesac\n",
            seen = shell_quote(&seen.to_string_lossy()),
        ),
    );
    let (stop, start, cli, state_path) = (
        path_text(&stop),
        path_text(&start),
        path_text(&cli),
        path_text(&state),
    );
    let daemon = TailscaleDaemon {
        cli: &cli,
        stop: &[stop.as_str()],
        start: &[start.as_str()],
        state: &state_path,
    };
    let script = tailscale_script(
        &daemon,
        "https://headscale.example/",
        None,
        &["--accept-dns=false".into()],
        "runner",
    );

    let mut child = Command::new("/bin/sh")
        .arg("-c")
        .arg(&script)
        .env_clear()
        .env("PATH", &bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|error| unreachable!("shell: {error}"));
    child
        .stdin
        .take()
        .unwrap_or_else(|| unreachable!("stdin"))
        .write_all(format!("{KEY}\n").as_bytes())
        .unwrap_or_else(|error| unreachable!("stdin: {error}"));
    let status = child
        .wait()
        .unwrap_or_else(|error| unreachable!("shell: {error}"));
    let log = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(!log.contains(KEY), "a logged argument holds the key: {log}");
    let key_file = log
        .split_whitespace()
        .find_map(|argument| argument.strip_prefix("--auth-key=file:"));
    assert!(
        key_file.is_none_or(|path| !Path::new(path).exists()),
        "the join left its key file behind: {key_file:?}"
    );
    JoinRun {
        is_success: status.success(),
        code: status.code(),
        log: log.lines().map(ToOwned::to_owned).collect(),
        is_state_kept: state.join("tailscaled.state").exists(),
        seen_key: std::fs::read_to_string(&seen).ok(),
    }
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Every key file in the fixed guest location, so the test can prove that no
/// case left one behind, including a case that never reached `up`.
fn key_files() -> BTreeSet<PathBuf> {
    std::fs::read_dir("/tmp")
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(KEY_FILE_PREFIX)
                })
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn the_join_restarts_tailscaled_from_empty_state_and_up_decides() {
    let before = key_files();
    let joined = run_join(0, 0, 0, true);
    assert!(joined.is_success, "{:?}", joined.log);
    assert_eq!(joined.log.len(), 5, "{:?}", joined.log);
    assert_eq!(joined.log[..3], ["stop", "start", "status --json"]);
    let login = &joined.log[3];
    assert!(login.starts_with("up --accept-dns=false "), "{login}");
    assert!(login.contains(" --operator=runner "), "{login}");
    assert!(
        login.contains(" --auth-key=file:/tmp/flanforged-tailscale-preauth-key."),
        "{login}"
    );
    assert_eq!(joined.log[4], "status --json");
    assert!(!joined.is_state_kept, "the previous machine key survived");
    assert_eq!(joined.seen_key.as_deref(), Some(KEY));

    let refused = run_join(0, 0, 1, true);
    assert!(!refused.is_success);
    assert_eq!(refused.code, Some(85));
    assert_eq!(refused.log.len(), 4, "the status ran after a failed up");
    assert!(refused.log[3].starts_with("up "));

    let stuck = run_join(1, 0, 0, true);
    assert!(!stuck.is_success);
    assert_eq!(stuck.code, Some(81));
    assert_eq!(stuck.log, ["stop"]);
    assert!(
        stuck.is_state_kept,
        "state was wiped under a running daemon"
    );
    assert!(stuck.seen_key.is_none(), "up ran: {:?}", stuck.seen_key);

    let start_failed = run_join(0, 1, 0, true);
    assert_eq!(start_failed.code, Some(83));
    assert_eq!(start_failed.log, ["stop", "start"]);
    let disconnected = run_join(0, 0, 0, false);
    assert_eq!(disconnected.code, Some(86));

    let left = key_files().difference(&before).cloned().collect::<Vec<_>>();
    assert!(left.is_empty(), "a join left its key file behind: {left:?}");
}

#[tokio::test]
async fn disabled_bootstrap_does_not_read_a_key_or_start_ssh() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let mut config = (*flanforge_test_support::config(directory.path().to_path_buf())).clone();
    config.runtime.ssh_path = "/path/that/does/not/exist".into();
    let guest = GuestControl::new(
        config.guest,
        config.tailscale,
        config.runtime.ssh_path,
        config.runtime.scp_path,
    )
    .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    guest
        .ensure_tailscale_connected(&session())
        .await
        .unwrap_or_else(|error| unreachable!("disabled: {error}"));
}

/// The join runs as the privileged account, so the key reaches only that
/// account's stdin and never the job account.
#[tokio::test]
async fn key_is_delivered_over_stdin_and_never_put_in_the_ssh_command() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let key_path = directory.path().join("headscale-key");
    std::fs::write(&key_path, format!("{KEY}\n"))
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let arguments_path = directory.path().join("arguments");
    let input_path = directory.path().join("input");
    let source = format!(
        "printf '%s\\n' \"$*\" > {}\nIFS= read -r key\nprintf '%s' \"$key\" > {}\n",
        shell_quote(&arguments_path.to_string_lossy()),
        shell_quote(&input_path.to_string_lossy()),
    );
    let ssh_path = flanforge_test_support::executable(directory.path(), "ssh", &source);

    let mut config = (*flanforge_test_support::config(directory.path().to_path_buf())).clone();
    config.runtime.ssh_path = ssh_path;
    config.tailscale.enabled = true;
    config.tailscale.preauth_key_file = Some(key_path);
    config.tailscale.login_server = Some(
        Url::parse("https://headscale.example")
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    config.tailscale.hostname = Some("ci-guest".into());
    config.tailscale.extra_args = "--accept-dns=false --advertise-tags='tag:ci builder'".into();
    config
        .ensure_valid()
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let guest = GuestControl::new(
        config.guest,
        config.tailscale,
        config.runtime.ssh_path,
        config.runtime.scp_path,
    )
    .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    guest
        .ensure_tailscale_connected(&session())
        .await
        .unwrap_or_else(|error| unreachable!("bootstrap: {error}"));

    let arguments = std::fs::read_to_string(arguments_path)
        .unwrap_or_else(|error| unreachable!("arguments: {error}"));
    assert!(!arguments.contains(KEY));
    assert!(arguments.contains(" prunner@127.0.0.1 "), "{arguments}");
    assert!(!arguments.contains(" runner@"), "{arguments}");
    assert!(arguments.contains("--auth-key=file:$key_path"));
    assert!(arguments.contains("'--advertise-tags=tag:ci builder'"));
    assert!(arguments.contains("'--operator=runner'"));
    let delivered =
        std::fs::read_to_string(input_path).unwrap_or_else(|error| unreachable!("input: {error}"));
    assert_eq!(delivered, KEY);
}

#[tokio::test]
async fn group_readable_key_file_is_rejected_before_ssh() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let key_path = directory.path().join("headscale-key");
    std::fs::write(&key_path, KEY).unwrap_or_else(|error| unreachable!("fixture: {error}"));
    std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o640))
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let mut config = (*flanforge_test_support::config(directory.path().to_path_buf())).clone();
    config.runtime.ssh_path = "/path/that/does/not/exist".into();
    config.tailscale.enabled = true;
    config.tailscale.preauth_key_file = Some(key_path);
    config.tailscale.login_server = Some(
        Url::parse("https://headscale.example")
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
    );
    let guest = GuestControl::new(
        config.guest,
        config.tailscale,
        config.runtime.ssh_path,
        config.runtime.scp_path,
    )
    .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    assert!(guest.ensure_tailscale_connected(&session()).await.is_err());
}

#[test]
fn the_join_script_assigns_no_zsh_reserved_name() {
    let script = tailscale_script(
        &TART_TAILSCALE,
        "https://headscale.example/",
        Some("ci-guest"),
        &[],
        "runner",
    );
    assert!(
        crate::guest::tests::zsh_reserved_assignments(&script).is_empty(),
        "{script}"
    );
}

#[test]
fn tart_stop_waits_for_launchd_to_remove_the_service() {
    for stays_loaded in [false, true] {
        let directory =
            tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
        let counter = directory.path().join("polls");
        let count_path = shell_quote(&counter.to_string_lossy());
        let launchctl = flanforge_test_support::executable(
            directory.path(),
            "launchctl",
            &format!(
                "[ \"$1\" = print ] || exit 0\ncount=$(/bin/cat {count_path} 2>/dev/null || echo 0)\ncount=$((count + 1))\nprintf %s \"$count\" > {count_path}\n[ \"$count\" -le {} ]\n",
                if stays_loaded { 100 } else { 2 }
            ),
        );
        let script = TART_TAILSCALE.stop[2]
            .replace("/bin/launchctl", &shell_quote(&launchctl.to_string_lossy()))
            .replace("/bin/sleep 1", ":");
        let exit = Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .status()
            .unwrap_or_else(|error| unreachable!("shell: {error}"));
        assert_eq!(exit.success(), !stays_loaded);
        assert_eq!(
            std::fs::read_to_string(counter).unwrap_or_default(),
            if stays_loaded { "31" } else { "3" }
        );
    }
}

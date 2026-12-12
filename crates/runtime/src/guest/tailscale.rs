use std::path::Path;

use flanforge_config_model::RuntimeBackendKind;
use flanforge_manager::WorkerError;

use super::{
    GuestControl, GuestSession, paths::TAILSCALE_KEY_TEMPLATE as GUEST_KEY_TEMPLATE, shell_quote,
};
use crate::channel::{GuestCapture, GuestCommand, GuestProgram, GuestSecret};

const MAX_KEY_BYTES: u64 = 1_024;
/// One readiness probe a second, so a daemon that never answers ends the join.
const READY_ATTEMPTS: u8 = 30;

/// How one guest platform runs tailscaled: its CLI, the root commands that
/// stop and start it, and the one directory that holds all of its state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct TailscaleDaemon<'a> {
    pub(super) cli: &'a str,
    /// Succeeds only once the daemon is stopped, including when it already was.
    pub(super) stop: &'a [&'a str],
    pub(super) start: &'a [&'a str],
    pub(super) state: &'a str,
}

pub(super) const LIBVIRT_TAILSCALE: TailscaleDaemon<'static> = TailscaleDaemon {
    cli: "/usr/bin/tailscale",
    stop: &["/usr/bin/systemctl", "stop", "tailscaled.service"],
    start: &["/usr/bin/systemctl", "start", "tailscaled.service"],
    state: "/var/lib/tailscale",
};

/// `launchctl bootout` fails on a service that is not loaded, so the stop is
/// judged by `launchctl print` no longer finding it rather than by its status.
pub(super) const TART_TAILSCALE: TailscaleDaemon<'static> = TailscaleDaemon {
    cli: "/opt/homebrew/bin/tailscale",
    stop: &[
        "/bin/sh",
        "-c",
        "/bin/launchctl bootout system/com.tailscale.tailscaled >/dev/null 2>&1; \
         attempt=0; while /bin/launchctl print system/com.tailscale.tailscaled >/dev/null 2>&1; do \
         [ \"$attempt\" -lt 30 ] || exit 1; attempt=$((attempt + 1)); /bin/sleep 1; done",
    ],
    start: &[
        "/bin/launchctl",
        "bootstrap",
        "system",
        "/Library/LaunchDaemons/com.tailscale.tailscaled.plist",
    ],
    state: "/Library/Tailscale",
};

impl GuestControl {
    pub(crate) async fn ensure_tailscale_connected(
        &self,
        session: &GuestSession,
    ) -> Result<(), WorkerError> {
        if !self.tailscale.enabled {
            tracing::trace!("guest Tailscale bootstrap is disabled");
            return Ok(());
        }
        let key_path = self
            .tailscale
            .preauth_key_file
            .as_deref()
            .ok_or_else(|| WorkerError::new("Tailscale preauth key file is not configured"))?;
        let login_server = self
            .tailscale
            .login_server
            .as_ref()
            .ok_or_else(|| WorkerError::new("Tailscale login server is not configured"))?;
        let key = read_preauth_key(key_path).await?;
        let extra_args = self
            .tailscale
            .extra_arguments()
            .map_err(|_| WorkerError::new("Tailscale extra arguments are structurally invalid"))?;
        let script = tailscale_script(
            &self.tailscale_daemon,
            login_server.as_str(),
            self.tailscale.hostname.as_deref(),
            &extra_args,
            &self.runner_user,
        );
        let secret = GuestSecret::line(&key)?;
        let command = GuestCommand::new(
            GuestProgram::Script(&script),
            Some(&secret),
            GuestCapture::Discard,
        )?;
        // The join needs root, and running it as the privileged account keeps
        // the key away from the job account on every channel.
        let exit = self
            .channel
            .run_privileged(session, &command)
            .await
            .map_err(|error| {
                WorkerError::new(format!("cannot start guest Tailscale bootstrap: {error}"))
            })?
            .exit();
        if exit.is_success() {
            tracing::info!("guest Tailscale connection is ready");
            Ok(())
        } else {
            let stage = bootstrap_stage(exit.code());
            tracing::warn!(
                exit_code = exit.code(),
                stage,
                "guest Tailscale bootstrap failed"
            );
            Err(WorkerError::new(format!(
                "guest Tailscale bootstrap failed at {stage} (exit {:?})",
                exit.code()
            )))
        }
    }
}

async fn read_preauth_key(path: &Path) -> Result<String, WorkerError> {
    let metadata = tokio::fs::symlink_metadata(path)
        .await
        .map_err(|_| WorkerError::new("cannot inspect Tailscale preauth key file"))?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_KEY_BYTES {
        return Err(WorkerError::new("Tailscale preauth key file is invalid"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(WorkerError::new(
                "Tailscale preauth key file permissions are not private",
            ));
        }
    }
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|_| WorkerError::new("cannot read Tailscale preauth key file"))?;
    let raw = std::str::from_utf8(&bytes)
        .map_err(|_| WorkerError::new("Tailscale preauth key is not UTF-8"))?;
    let key = raw.trim_end_matches(['\r', '\n']);
    if !(8..=512).contains(&key.len())
        || key
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || !byte.is_ascii_graphic())
    {
        return Err(WorkerError::new(
            "Tailscale preauth key is structurally invalid",
        ));
    }
    Ok(key.to_owned())
}

/// Stops tailscaled, removes its state, starts it, and joins: every join is a
/// new node with a new machine key, whatever the image or the last job left.
fn tailscale_script(
    daemon: &TailscaleDaemon<'_>,
    login_server: &str,
    hostname: Option<&str>,
    extra_args: &[String],
    operator: &str,
) -> String {
    // Every join starts a new profile, so the operator is asserted each time
    // or the job account loses local API access.
    let mut arguments = extra_args.to_vec();
    arguments.extend([
        format!("--login-server={login_server}"),
        format!("--operator={operator}"),
    ]);
    if let Some(hostname) = hostname {
        arguments.push(format!("--hostname={hostname}"));
    }
    let arguments = command_line(arguments.iter().map(String::as_str));
    let key_template = shell_quote(GUEST_KEY_TEMPLATE);
    let cli = shell_quote(daemon.cli);
    let stop = command_line(daemon.stop.iter().copied());
    let start = command_line(daemon.start.iter().copied());
    let state = shell_quote(daemon.state);
    // The shell's builtin printf writes the key, so it is never in an argv that
    // another guest account could read from the process table.
    let key = format!(
        "umask 077; key_path=$(/usr/bin/mktemp {key_template}) || exit 80; /bin/chmod 0600 \"$key_path\" || {{ /bin/rm -f \"$key_path\"; exit 80; }}; cleanup() {{ /bin/rm -f \"$key_path\"; }}; on_signal() {{ cleanup; trap - EXIT; exit 1; }}; trap cleanup EXIT; trap on_signal HUP INT TERM; IFS= read -r key || exit 80; printf %s \"$key\" > \"$key_path\" || exit 80; unset key;"
    );
    // The wipe runs only after a stop that succeeded, so a running daemon
    // never loses its state underneath it.
    let restart = format!(
        "sudo -n {stop} || exit 81; sudo -n /bin/rm -rf {state} || exit 82; sudo -n {start} || exit 83; attempt=1; until sudo -n {cli} status --json >/dev/null 2>&1; do [ \"$attempt\" -lt {READY_ATTEMPTS} ] || exit 84; attempt=$((attempt + 1)); /bin/sleep 1; done;"
    );
    let join = format!(
        "sudo -n {cli} up {arguments} \"--auth-key=file:$key_path\" >/dev/null || exit 85; sudo -n {cli} status --json | /usr/bin/grep -Eq '\"BackendState\"[[:space:]]*:[[:space:]]*\"Running\"' || exit 86"
    );
    format!("{key} {restart} {join}")
}

// Commands carrying a credential discard output; only these fixed stages reach logs.
fn bootstrap_stage(code: Option<i32>) -> &'static str {
    match code {
        Some(80) => "credential staging",
        Some(81) => "daemon stop",
        Some(82) => "state reset",
        Some(83) => "daemon start",
        Some(84) => "daemon readiness",
        Some(85) => "tailnet join",
        Some(86) => "connected-state verification",
        _ => "guest command execution",
    }
}

fn command_line<'a>(words: impl Iterator<Item = &'a str>) -> String {
    words.map(shell_quote).collect::<Vec<_>>().join(" ")
}

pub(super) const fn daemon(backend: RuntimeBackendKind) -> TailscaleDaemon<'static> {
    match backend {
        RuntimeBackendKind::Tart => TART_TAILSCALE,
        RuntimeBackendKind::Libvirt => LIBVIRT_TAILSCALE,
    }
}

#[cfg(test)]
mod tests;

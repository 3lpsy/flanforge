use flanforge_manager::WorkerError;

use super::{GuestControl, GuestSession, input::validate_server_url, shell_quote};
use crate::channel::{GuestCommand, GuestExit};

/// Both base images ship it here, and the check refuses a guest without it.
const CURL: &str = "/usr/bin/curl";
/// Exit of the script itself, outside what curl returns, for a missing curl.
const NO_CURL: i32 = 127;
/// A guest that has just joined a tailnet can hold an incomplete netmap for
/// most of a minute. This outlasts that with margin, and a healthy guest
/// answers on the first attempt, so only an unreachable one pays it.
const WAIT_SECONDS: u32 = 90;
const ATTEMPT_SECONDS: u32 = 5;
const PAUSE_SECONDS: u32 = 2;

impl GuestControl {
    /// Waits until the guest gets any HTTP answer from the Forgejo the runner
    /// will use, so a runner is never started where it cannot fetch its job.
    /// The request carries no credential and verifies TLS as the runner does.
    ///
    /// # Errors
    /// Returns an error naming the last failure when the guest has no curl or
    /// cannot reach Forgejo before the wait ends.
    pub(crate) async fn ensure_forgejo_reachable(
        &self,
        session: &GuestSession,
        server_url: &url::Url,
    ) -> Result<(), WorkerError> {
        let probe = server_url
            .join("api/v1/version")
            .map_err(|_| WorkerError::new("Forgejo URL is structurally invalid"))?;
        validate_server_url(probe.as_str())
            .map_err(|_| WorkerError::new("Forgejo URL is structurally invalid"))?;
        let script = reachability_script(CURL, probe.as_str(), WAIT_SECONDS, PAUSE_SECONDS);
        let command = GuestCommand::quiet(&script)?;
        let exit = self
            .channel
            .run(session, &command)
            .await
            .map_err(|_| WorkerError::new("cannot run the guest Forgejo reachability check"))?
            .exit();
        if exit.is_success() {
            tracing::info!("guest reached Forgejo");
            return Ok(());
        }
        tracing::warn!(exit_code = exit.code(), "guest cannot reach Forgejo");
        Err(WorkerError::new(unreachable_message(exit)))
    }
}

/// Retries one bounded request until it gets an HTTP answer or the wait ends,
/// then exits with curl's last code. Any status counts: the question is the
/// route, the name and the certificate, not what Forgejo thinks of the caller.
pub(super) fn reachability_script(curl: &str, url: &str, wait: u32, pause: u32) -> String {
    let curl = shell_quote(curl);
    let url = shell_quote(url);
    format!(
        "[ -x {curl} ] || exit {NO_CURL}; start=$(/bin/date +%s); while :; do {curl} --disable --silent --output /dev/null --max-time {ATTEMPT_SECONDS} {url}; code=$?; [ \"$code\" -eq 0 ] && exit 0; [ $(( $(/bin/date +%s) - start )) -lt {wait} ] || exit \"$code\"; /bin/sleep {pause}; done"
    )
}

/// Only these fixed phrases reach the allocation: the request's output is discarded.
pub(super) fn unreachable_message(exit: GuestExit) -> String {
    let failure = match exit.code() {
        Some(NO_CURL) => {
            return format!("guest cannot check that it reaches Forgejo: the image has no {CURL}");
        }
        Some(6) => "DNS lookup failed".to_owned(),
        Some(7) => "connection refused or no route".to_owned(),
        Some(28) => "request timed out".to_owned(),
        Some(35) => "TLS handshake failed".to_owned(),
        Some(60) => "TLS certificate is not trusted".to_owned(),
        Some(255) => "guest command channel failed".to_owned(),
        Some(code) => format!("curl exit {code}"),
        None => exit.to_string(),
    };
    format!("guest cannot reach Forgejo before the runner start: {failure} after {WAIT_SECONDS}s")
}

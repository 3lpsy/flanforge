use std::time::Duration;

use super::{GuestControl, GuestSession, shell_quote};
use crate::channel::{GuestCapture, GuestCommand, GuestProgram};

/// How much of the log's end is read from the guest.
const READ_BYTES: usize = 2_048;
/// How much of that an allocation error keeps, inside the error's own bound.
const TAIL_BYTES: usize = 400;
/// The read runs while the allocation is failing, so it may not hold teardown.
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// The one-job runner's own output in its guest, readable once after an
/// unsuccessful exit. `Debug` prints the path only.
#[derive(Clone)]
pub struct RunnerLog {
    control: GuestControl,
    session: GuestSession,
    path: String,
    token: String,
}

impl std::fmt::Debug for RunnerLog {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RunnerLog")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl RunnerLog {
    pub(super) fn new(
        control: GuestControl,
        session: GuestSession,
        path: String,
        token: String,
    ) -> Self {
        Self {
            control,
            session,
            path,
            token,
        }
    }

    /// Reads the end of the log as one line and removes the file. `None` when
    /// the guest cannot be asked or the runner wrote nothing.
    pub(crate) async fn take_tail(&self) -> Option<String> {
        let path = shell_quote(&self.path);
        let script = format!("/usr/bin/tail -c {READ_BYTES} {path}; /bin/rm -f {path}");
        let command = GuestCommand::new(
            GuestProgram::Script(&script),
            None,
            GuestCapture::Bounded(READ_BYTES),
        )
        .ok()?;
        let read = self.control.channel.run(&self.session, &command);
        match tokio::time::timeout(READ_TIMEOUT, read).await {
            Ok(Ok(output)) => summarize(output.stdout(), &self.token),
            Ok(Err(error)) => {
                tracing::debug!(%error, "cannot read the guest runner's output");
                None
            }
            Err(_) => {
                tracing::debug!("reading the guest runner's output exceeded its timeout");
                None
            }
        }
    }
}

/// The end of the runner's output as one bounded line without the runner token.
fn summarize(raw: &[u8], token: &str) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    // A read that filled its bound may start mid-line, and a token cut in half
    // would escape the redaction, so the possibly cut first line is dropped.
    let whole = if raw.len() < READ_BYTES {
        text.as_ref()
    } else {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    };
    let redacted = if token.is_empty() {
        whole.to_owned()
    } else {
        whole.replace(token, "[redacted]")
    };
    let line = redacted
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" | ")
        .replace(char::is_control, " ");
    let mut start = line.len().saturating_sub(TAIL_BYTES);
    while !line.is_char_boundary(start) {
        start += 1;
    }
    let tail = line.get(start..)?.trim();
    (!tail.is_empty()).then(|| tail.to_owned())
}

#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use opentelemetry::trace::TraceContextExt;
use opentelemetry::{Context, KeyValue};

/// The kind of service an outbound call reaches, one of `DESTINATIONS`.
pub const DESTINATION_ATTRIBUTE: &str = "flanforge.destination";
/// The HTTP status an outbound call was answered with.
pub const STATUS_ATTRIBUTE: &str = "http.response.status_code";
/// How often an outbound request was sent again after its first attempt.
pub const RESEND_ATTRIBUTE: &str = "http.request.resend_count";
/// How a subprocess a unit ran exited, where its exit was observed.
pub const EXIT_CODE_ATTRIBUTE: &str = "process.exit.code";
/// How many things one unit carried, such as the machines one sweep looked at.
pub const ITEMS_ATTRIBUTE: &str = "flanforge.items";

/// The most items a span admits to; more is a caller's mistake, not a count worth keeping.
pub const MAX_ITEMS: i64 = 100_000;
/// The most resends a span admits to.
pub const MAX_RESENDS: i64 = 16;

const MAX_HOST_BYTES: usize = 255;
const MAX_PATH_BYTES: usize = 128;
const MAX_CODE_BYTES: usize = 64;

/// What an outbound call says of itself while it runs. The unit around it reads this back
/// for the one line it logs when the call ends. It stays in the process: no span carries it.
#[derive(Debug, Default)]
pub(crate) struct Noted {
    status: AtomicU32,
    resends: AtomicU32,
    peer: Mutex<Option<(String, Option<String>)>>,
    code: Mutex<Option<String>>,
}

impl Noted {
    pub(crate) fn status(&self) -> Option<u16> {
        u16::try_from(self.status.load(Ordering::Relaxed))
            .ok()
            .filter(|code| *code != 0)
    }

    /// How often the request was sent, the first time included.
    pub(crate) fn attempts(&self) -> u32 {
        self.resends.load(Ordering::Relaxed).saturating_add(1)
    }

    pub(crate) fn peer(&self) -> (Option<String>, Option<String>) {
        let peer = self.peer.lock().unwrap_or_else(PoisonError::into_inner);
        match &*peer {
            Some((host, path)) => (Some(host.clone()), path.clone()),
            None => (None, None),
        }
    }

    pub(crate) fn code(&self) -> Option<String> {
        let code = self.code.lock().unwrap_or_else(PoisonError::into_inner);
        code.clone()
    }
}

/// The notes of the outbound unit the current task runs in.
#[derive(Clone)]
pub(crate) struct NotedHandle(pub(crate) Arc<Noted>);

fn noted(write: impl FnOnce(&Noted)) {
    if let Some(NotedHandle(noted)) = Context::current().get::<NotedHandle>() {
        write(noted);
    }
}

fn note_number(key: &'static str, value: i64) {
    let context = Context::current();
    context.span().set_attribute(KeyValue::new(key, value));
}

/// Records the status an outbound call was answered with, on the unit around it. A number
/// only: never the URL, a header or the body.
pub fn note_status(code: u16) {
    noted(|noted| noted.status.store(u32::from(code), Ordering::Relaxed));
    note_number(STATUS_ATTRIBUTE, i64::from(code));
}

/// Records how often the unit's request was sent again.
pub fn note_resends(count: u32) {
    noted(|noted| noted.resends.store(count, Ordering::Relaxed));
    note_number(RESEND_ATTRIBUTE, i64::from(count).min(MAX_RESENDS));
}

/// Whether a value is a host with an optional port and nothing else.
fn is_host(value: &str) -> bool {
    (1..=MAX_HOST_BYTES).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-:[]".contains(&byte))
}

/// Whether a value is a plain path: no query, no fragment, no userinfo, no escape.
fn is_path(value: &str) -> bool {
    value.starts_with('/')
        && value.len() <= MAX_PATH_BYTES
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/._~-".contains(&byte))
}

/// Names what the unit's call is sent to, for its log line only: the host, and the path when
/// the caller knows it holds no secret. Pass no path for a URL that carries a token or an
/// object key. Anything that is not a plain host or path is left out.
pub fn note_peer(host: &str, path: Option<&str>) {
    if !is_host(host) {
        return;
    }
    let path = path.filter(|path| is_path(path)).map(str::to_owned);
    noted(|noted| {
        let mut peer = noted.peer.lock().unwrap_or_else(PoisonError::into_inner);
        *peer = Some((host.to_owned(), path));
    });
}

/// Records the short machine code an upstream gave for its refusal (`invalid_grant`,
/// `rate_limit_exceeded`), for the unit's log line. Never free text: an upstream's message
/// can quote what was sent.
pub fn note_upstream_code(code: &str) {
    let is_code = (1..=MAX_CODE_BYTES).contains(&code.len())
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte));
    if is_code {
        noted(|noted| {
            let mut kept = noted.code.lock().unwrap_or_else(PoisonError::into_inner);
            *kept = Some(code.to_owned());
        });
    }
}

/// The exit code of the process the current unit ran.
pub fn note_exit_code(code: i32) {
    Context::current()
        .span()
        .set_attribute(KeyValue::new(EXIT_CODE_ATTRIBUTE, i64::from(code)));
}

/// How many things the current unit handled, such as the machines one sweep deleted. Counted
/// once the work knows it; past `MAX_ITEMS` it is capped.
pub fn note_items(count: usize) {
    let count = i64::try_from(count).unwrap_or(MAX_ITEMS).min(MAX_ITEMS);
    Context::current()
        .span()
        .set_attribute(KeyValue::new(ITEMS_ATTRIBUTE, count));
}

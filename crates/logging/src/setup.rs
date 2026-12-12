use std::{
    io,
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use tracing_subscriber::{
    EnvFilter, Registry,
    field::RecordFields,
    fmt::{
        FormatFields,
        format::{DefaultFields, Writer},
    },
    prelude::*,
    reload,
};

use crate::{
    file::{FileWriter, ensure_log_file},
    json,
    level::{filter_directives, resolve_level},
    tee,
};

static FILTER_HANDLE: OnceLock<reload::Handle<EnvFilter, Registry>> = OnceLock::new();
static JSON_FORMAT: AtomicBool = AtomicBool::new(false);

/// Switch output encoding without changing filtering, the log hub, or its local message content.
pub fn set_json_format(enabled: bool) {
    JSON_FORMAT.store(enabled, Ordering::Release);
}

/// Installs stdout tracing and the panic hook immediately.
pub fn init() {
    if FILTER_HANDLE.get().is_some() {
        return;
    }
    install_panic_hook();
    let directives = filter_directives("info", std::env::var("RUST_LOG").ok().as_deref());
    let (filter, handle) = reload::Layer::new(EnvFilter::new(&directives));
    let stdout_layer = tracing_subscriber::fmt::layer()
        .with_writer(io::stdout)
        .with_filter(tracing_subscriber::filter::dynamic_filter_fn(|_, _| {
            !JSON_FORMAT.load(Ordering::Acquire)
        }));
    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .log_internal_errors(true)
        .fmt_fields(PlainFields(DefaultFields::new()))
        .with_writer(|| FileWriter)
        .with_filter(tracing_subscriber::filter::dynamic_filter_fn(|_, _| {
            !JSON_FORMAT.load(Ordering::Acquire)
        }));
    let json_stdout = tracing_subscriber::fmt::layer()
        .fmt_fields(tracing_subscriber::fmt::format::JsonFields::new())
        .event_format(json::CorrelatedJson)
        .with_writer(io::stdout)
        .with_filter(tracing_subscriber::filter::dynamic_filter_fn(|_, _| {
            JSON_FORMAT.load(Ordering::Acquire)
        }));
    let json_file = tracing_subscriber::fmt::layer()
        .fmt_fields(tracing_subscriber::fmt::format::JsonFields::new())
        .event_format(json::CorrelatedJson)
        .with_writer(|| FileWriter)
        .with_filter(tracing_subscriber::filter::dynamic_filter_fn(|_, _| {
            JSON_FORMAT.load(Ordering::Acquire)
        }));

    let _ = FILTER_HANDLE.set(handle);
    tracing_subscriber::registry()
        .with(filter)
        .with(stdout_layer)
        .with(file_layer)
        .with(json_stdout)
        .with(json_file)
        .with(tee::HubLayer)
        .init();
}

/// Applies the configured filter and optionally starts teeing to `log_path`.
///
/// # Errors
///
/// Returns an error if the filter cannot be reloaded or the file cannot be
/// opened.
pub fn configure(level: &str, log_path: Option<&Path>) -> Result<(), String> {
    if let Some(handle) = FILTER_HANDLE.get() {
        let directives = filter_directives(level, std::env::var("RUST_LOG").ok().as_deref());
        handle
            .reload(EnvFilter::new(&directives))
            .map_err(|error| format!("cannot reload log filter: {error}"))?;
    }
    ensure_log_file(log_path)?;
    tracing::info!(level = %resolve_level(level), file = log_path.is_some(), "logging configured");
    Ok(())
}

struct PlainFields(DefaultFields);

impl<'writer> FormatFields<'writer> for PlainFields {
    fn format_fields<R: RecordFields>(
        &self,
        writer: Writer<'writer>,
        fields: R,
    ) -> std::fmt::Result {
        self.0.format_fields(writer, fields)
    }
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("<non-string panic payload>");
        let location = info
            .location()
            .map_or_else(|| "<unknown>".to_owned(), ToString::to_string);
        let backtrace = std::backtrace::Backtrace::force_capture();
        tracing::error!(%location, "panic: {message}\n{backtrace}");
    }));
}

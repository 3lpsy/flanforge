use std::fmt::Write as _;

const QUIET_TARGETS: &[&str] = &["h2", "hyper", "reqwest", "rustls"];
const LEVELS: [&str; 6] = ["trace", "debug", "info", "warn", "error", "off"];

pub(crate) fn resolve_level(level: &str) -> String {
    let trimmed = level.trim();
    if LEVELS
        .iter()
        .any(|known| trimmed.eq_ignore_ascii_case(known))
    {
        return trimmed.to_ascii_lowercase();
    }
    eprintln!(
        "warning: unknown log level `{level}`; falling back to `info` (accepted: {})",
        LEVELS.join(", ")
    );
    "info".to_owned()
}

pub(crate) fn filter_directives(level: &str, rust_log: Option<&str>) -> String {
    match rust_log {
        Some(value) if !value.is_empty() => value.to_owned(),
        _ => {
            let mut directives = resolve_level(level);
            for target in QUIET_TARGETS {
                let _ = write!(directives, ",{target}=warn");
            }
            directives
        }
    }
}

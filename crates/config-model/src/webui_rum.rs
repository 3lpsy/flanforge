use super::{ConfigError, model::WebuiRumConfig, validate::ensure_range};

/// Refuse a malformed `[webui.rum]` value by name. Only shape is checked, and only while RUM is on: these are not
/// security postures an administrator might choose to relax.
pub(super) fn ensure_webui_rum_valid(rum: &WebuiRumConfig) -> Result<(), ConfigError> {
    if !rum.enabled {
        return Ok(());
    }
    let unsafe_value = |field| Err(ConfigError::UnsafeValue { field });
    if !is_token(&rum.organization, 64) {
        return unsafe_value("webui.rum.organization");
    }
    if !is_token(&rum.client_token, 128) {
        return unsafe_value("webui.rum.client_token");
    }
    if !rum.site.is_empty() && !is_site(&rum.site) {
        return unsafe_value("webui.rum.site");
    }
    if !is_name(&rum.service) {
        return unsafe_value("webui.rum.service");
    }
    if !is_name(&rum.env) {
        return unsafe_value("webui.rum.env");
    }
    ensure_range(
        "webui.rum.session_sample_rate",
        &rum.session_sample_rate,
        0,
        100,
    )
}

fn is_token(value: &str, max: usize) -> bool {
    (1..=max).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn is_name(value: &str) -> bool {
    let mut bytes = value.bytes();
    value.len() <= 64
        && bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && bytes.all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        })
}

fn is_site(value: &str) -> bool {
    let (host, port) = match value.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (value, None),
    };
    let is_port = port.is_none_or(|port| {
        (1..=5).contains(&port.len())
            && port.bytes().all(|byte| byte.is_ascii_digit())
            && port
                .parse::<u32>()
                .is_ok_and(|number| (1..=65_535).contains(&number))
    });
    let is_label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    value.len() <= 255 && is_port && host.split('.').all(is_label)
}

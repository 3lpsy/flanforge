use std::fmt::Write as _;

use crate::ApiRequest;

/// Required on every mutating `/api/v1` request; a cross-site page cannot set it
/// without a CORS preflight the server never answers.
pub(crate) const CSRF_HEADER: &str = "x-flanforge-webui";

/// Trims trailing slashes so joined paths never carry a double slash.
pub(crate) fn base(raw: &str) -> String {
    raw.trim_end_matches('/').to_owned()
}

/// Builds the full request URL from the transport base, path, and optional query.
pub(crate) fn join(base: &str, request: &ApiRequest) -> String {
    let tail = request.path_and_query();
    if base.is_empty() {
        tail
    } else {
        format!("{base}{tail}")
    }
}

/// Percent-encodes a single URL path segment or query value (RFC 3986 unreserved set).
pub(crate) fn encode_segment(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

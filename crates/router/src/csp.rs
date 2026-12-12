//! The browser surface's Content-Security-Policy: scripts, styles, images and connections stay same-origin, and the
//! inline style source covers rsx `style:` attributes.

use axum::{
    extract::State,
    http::{HeaderValue, header},
    response::Response,
};

const POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; \
                      img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; \
                      form-action 'self'";

/// Built once when the surface starts. A RUM site joins `connect-src`; without one the policy is unchanged.
pub(crate) fn policy(rum_origin: Option<&str>) -> HeaderValue {
    match rum_origin {
        Some(origin) => HeaderValue::from_str(&with_rum_origin(origin))
            .unwrap_or_else(|_| HeaderValue::from_static(POLICY)),
        None => HeaderValue::from_static(POLICY),
    }
}

fn with_rum_origin(origin: &str) -> String {
    POLICY.replacen(
        "connect-src 'self';",
        &format!("connect-src 'self' {origin};"),
        1,
    )
}

/// `map_response_with_state` hook; a handler that sets its own policy keeps it.
pub(crate) async fn apply(State(policy): State<HeaderValue>, mut response: Response) -> Response {
    response
        .headers_mut()
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(policy);
    response
}

#[cfg(test)]
mod tests;

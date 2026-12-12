use std::{path::PathBuf, sync::Arc};

use axum::{
    extract::{Request, State},
    http::{StatusCode, header::AUTHORIZATION},
    middleware::Next,
    response::Response,
};
use flanforge_extractors::error_response;
use flanforge_manager::is_token_match;

/// Where the provisioning API's one credential lives: `server.provisioning_token_file`.
#[derive(Clone, Debug)]
pub struct ProvisioningToken(Arc<PathBuf>);

impl ProvisioningToken {
    #[must_use]
    pub fn new(token_file: PathBuf) -> Self {
        Self(Arc::new(token_file))
    }
}

/// Admits a request carrying exactly one `Authorization: Bearer` header with
/// the token, read per request so a rotation applies at once. Applied over
/// the whole surface as one unit.
pub async fn ensure_provisioning_token(
    State(token_file): State<ProvisioningToken>,
    request: Request,
    next: Next,
) -> Response {
    let Ok(expected) = flanforge_forgejo::read_secret_file(&token_file.0).await else {
        tracing::error!(path = %token_file.0.display(), "the provisioning credential file is unreadable or unsafe");
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "internal service error");
    };
    let mut values = request.headers().get_all(AUTHORIZATION).iter();
    let presented = values
        .next()
        .filter(|_| values.next().is_none())
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    if presented.is_some_and(|presented| is_token_match(presented, &expected)) {
        return next.run(request).await;
    }
    tracing::warn!(path = %request.uri().path(), "provisioning request rejected");
    error_response(StatusCode::UNAUTHORIZED, "authentication required")
}

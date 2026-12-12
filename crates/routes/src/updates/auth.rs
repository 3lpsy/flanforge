use std::path::PathBuf;

use axum::{
    extract::{FromRef, Request, State},
    http::header::AUTHORIZATION,
    middleware::Next,
    response::Response,
};
use flanforge_manager::is_token_match;
use flanforge_updater::UpdateController;

use super::super::error::ApiError;

/// The network update surface: the controller and the file its bearer credential lives in.
#[derive(Clone, Debug)]
pub struct UpdateState {
    controller: UpdateController,
    token_file: PathBuf,
}

impl UpdateState {
    #[must_use]
    pub fn new(controller: UpdateController, token_file: PathBuf) -> Self {
        Self {
            controller,
            token_file,
        }
    }
}

impl FromRef<UpdateState> for Option<UpdateController> {
    fn from_ref(state: &UpdateState) -> Self {
        Some(state.controller.clone())
    }
}

/// Admits a request with exactly one `Authorization: Bearer` header whose token equals `updater.token_file`, read per request so a
/// rotated credential applies at once. This credential reaches the update routes only.
///
/// # Errors
///
/// Returns an authentication rejection for an absent or wrong token, and an internal one
/// when the credential file is unreadable or unsafe.
pub async fn ensure_update_token(
    State(state): State<UpdateState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let expected = flanforge_forgejo::read_secret_file(&state.token_file)
        .await
        .map_err(|_| {
            tracing::error!(path = %state.token_file.display(), "the update credential file is unreadable or unsafe");
            ApiError::Internal
        })?;
    let mut values = request.headers().get_all(AUTHORIZATION).iter();
    let presented = values
        .next()
        .filter(|_| values.next().is_none())
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    if presented.is_some_and(|token| is_token_match(token, &expected)) {
        Ok(next.run(request).await)
    } else {
        tracing::warn!(path = %request.uri().path(), "update request rejected: credential absent or wrong");
        Err(ApiError::Authentication)
    }
}

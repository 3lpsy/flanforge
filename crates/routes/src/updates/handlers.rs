use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use flanforge_updater::{UpdateController, UpdateError};
use flanforge_wire::{HostUpdateAccepted, HostUpdateCheck, HostUpdateInstall, HostUpdateStatus};
use serde::Serialize;

/// An update refusal; its message is meant for the operator and carries no secret.
#[derive(Debug)]
pub struct UpdateRejection(UpdateError);

impl From<UpdateError> for UpdateRejection {
    fn from(error: UpdateError) -> Self {
        Self(error)
    }
}

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

impl IntoResponse for UpdateRejection {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            UpdateError::Invalid(_) => StatusCode::BAD_REQUEST,
            UpdateError::Conflict(_) => StatusCode::CONFLICT,
            UpdateError::Upstream(_) => StatusCode::BAD_GATEWAY,
            UpdateError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        tracing::warn!(status = status.as_u16(), error = %self.0, "update request refused");
        let error = match self.0 {
            UpdateError::Internal(_) => "internal service error".to_owned(),
            other => other.to_string(),
        };
        (status, Json(ErrorBody { error })).into_response()
    }
}

fn controller(state: Option<UpdateController>) -> Result<UpdateController, UpdateRejection> {
    state.ok_or_else(|| UpdateError::Conflict("this daemon has no updater".into()).into())
}

/// `GET .../updates/status`: the running version, the selection and the last install.
///
/// # Errors
///
/// Returns a conflict when the daemon was started without an updater.
pub async fn status(
    State(state): State<Option<UpdateController>>,
) -> Result<Json<HostUpdateStatus>, UpdateRejection> {
    Ok(Json(controller(state)?.status().await))
}

/// `POST .../updates/check`: verify and select one exact release.
///
/// # Errors
///
/// Returns the controller's refusal.
pub async fn check(
    State(state): State<Option<UpdateController>>,
    Json(input): Json<HostUpdateCheck>,
) -> Result<Json<HostUpdateStatus>, UpdateRejection> {
    tracing::info!(version = %input.version, allow_downgrade = input.allow_downgrade, "update check requested");
    Ok(Json(controller(state)?.check(input).await?))
}

/// `POST .../updates/install`: stage the selected release and restart into it.
///
/// # Errors
///
/// Returns the controller's refusal.
pub async fn install(
    State(state): State<Option<UpdateController>>,
    Json(input): Json<HostUpdateInstall>,
) -> Result<Json<HostUpdateAccepted>, UpdateRejection> {
    tracing::info!("update install requested");
    Ok(Json(controller(state)?.install(input).await?))
}

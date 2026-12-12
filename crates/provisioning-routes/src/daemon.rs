use axum::{Json, extract::State};
use flanforge_handlers::WebuiServices;
use flanforge_wire::DaemonView;

/// The running version and backend.
pub async fn daemon(State(services): State<WebuiServices>) -> Json<DaemonView> {
    Json(flanforge_handlers::provisioning::daemon(&services))
}

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use flanforge_extractors::Body;
use flanforge_handlers::{WebuiFault, WebuiServices, provisioning};
use flanforge_webui_routes::fault_response;
use flanforge_wire::{AccountPut, ProfilePut, RegistrationTokenPut, SettingsUpdate};

fn respond<T: serde::Serialize>(result: Result<T, WebuiFault>) -> Response {
    match result {
        Ok(value) => Json(value).into_response(),
        Err(fault) => fault_response(&fault),
    }
}

/// 201 for a new resource, 200 for a replaced one.
fn written<T: serde::Serialize>(result: Result<(T, bool), WebuiFault>) -> Response {
    match result {
        Ok((value, true)) => (StatusCode::CREATED, Json(value)).into_response(),
        Ok((value, false)) => Json(value).into_response(),
        Err(fault) => fault_response(&fault),
    }
}

fn removed(result: Result<(), WebuiFault>) -> Response {
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(fault) => fault_response(&fault),
    }
}

pub async fn settings_get(State(services): State<WebuiServices>) -> Response {
    respond(flanforge_handlers::config::get(&services).await)
}

pub async fn settings_patch(
    State(services): State<WebuiServices>,
    Body(request): Body<SettingsUpdate>,
) -> Response {
    respond(provisioning::settings_update(&services, &request).await)
}

pub async fn profile_get(
    State(services): State<WebuiServices>,
    Path(name): Path<String>,
) -> Response {
    respond(provisioning::profile_get(&services, &name).await)
}

pub async fn profile_put(
    State(services): State<WebuiServices>,
    Path(name): Path<String>,
    Body(request): Body<ProfilePut>,
) -> Response {
    written(provisioning::profile_put(&services, &name, &request).await)
}

pub async fn profile_delete(
    State(services): State<WebuiServices>,
    Path(name): Path<String>,
) -> Response {
    removed(provisioning::profile_delete(&services, &name).await)
}

pub async fn accounts(State(services): State<WebuiServices>) -> Response {
    respond(provisioning::account_list(&services).await)
}

pub async fn account_put(
    State(services): State<WebuiServices>,
    Path(username): Path<String>,
    Body(request): Body<AccountPut>,
) -> Response {
    written(provisioning::account_put(&services, &username, &request).await)
}

pub async fn account_delete(
    State(services): State<WebuiServices>,
    Path(username): Path<String>,
) -> Response {
    removed(provisioning::account_delete(&services, &username).await)
}

pub async fn registration_tokens(State(services): State<WebuiServices>) -> Response {
    respond(provisioning::registration_tokens(&services).await)
}

pub async fn registration_token_put(
    State(services): State<WebuiServices>,
    Path((owner, name)): Path<(String, String)>,
    Body(request): Body<RegistrationTokenPut>,
) -> Response {
    match provisioning::registration_token_put(&services, &owner, &name, &request).await {
        Ok(true) => StatusCode::CREATED.into_response(),
        Ok(false) => StatusCode::NO_CONTENT.into_response(),
        Err(fault) => fault_response(&fault),
    }
}

pub async fn registration_token_delete(
    State(services): State<WebuiServices>,
    Path((owner, name)): Path<(String, String)>,
) -> Response {
    removed(provisioning::registration_token_delete(&services, &owner, &name).await)
}

use std::{os::unix::fs::PermissionsExt, path::Path, sync::Arc};

use axum::{Json, Router, routing::get};
use flanforge_config_model::ForgejoConfig;
use flanforge_identifiers::RepositoryName;
use serde_json::json;
use url::Url;

use crate::{ForgejoClient, JobBinding};

/// The API token every fake server sees in `Authorization`.
pub(crate) const API_TOKEN: &str = "12345678901234567890";

pub(crate) const FORGEJO_15: &str = "15.0.6+gitea-1.22.0";
pub(crate) const FORGEJO_16: &str = "16.0.6+gitea-1.22.0";

/// Answers the version read a detecting client makes first.
pub(crate) fn with_version(application: Router, version: &'static str) -> Router {
    application.route(
        "/api/v1/version",
        get(move || async move { Json(json!({ "version": version })) }),
    )
}

/// Serves `application` on loopback and points a client at it.
pub(crate) async fn serve(application: Router) -> ForgejoClient {
    serve_with_tokens(application, None).await
}

/// As `serve`, reading registration tokens from `tokens` when given.
pub(crate) async fn serve_with_tokens(application: Router, tokens: Option<&Path>) -> ForgejoClient {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let address = listener
        .local_addr()
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    tokio::spawn(async move {
        let _ = axum::serve(listener, application).await;
    });
    let config = Arc::new(ForgejoConfig {
        api_url: Url::parse(&format!("http://{address}/api/v1/"))
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
        api_token_file: "/unused".into(),
        registration_tokens_file: tokens.map(Path::to_path_buf),
        http_timeout_seconds: 5,
    });
    ForgejoClient::new(config, API_TOKEN.into())
        .unwrap_or_else(|error| unreachable!("client: {error}"))
}

pub(crate) fn repository() -> RepositoryName {
    RepositoryName::new("owner/project").unwrap_or_else(|error| unreachable!("fixture: {error}"))
}

/// The signed identity every job fixture is measured against.
pub(crate) fn binding() -> JobBinding<'static> {
    JobBinding {
        label: "macos-allocation",
        job_name: "apple-build",
        run_id: 42,
    }
}

/// Writes `contents` to `path` with the given mode.
pub(crate) fn write_file(path: &Path, contents: &str, mode: u32) {
    std::fs::write(path, contents).unwrap_or_else(|error| unreachable!("fixture: {error}"));
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
}

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use tower::ServiceExt;

use super::assets_router;

// A dist directory shaped like `just cargo-ui-build`'s output, read through the dev override.
fn dist() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let vendor = directory.path().join("vendor");
    std::fs::create_dir(&vendor).unwrap_or_else(|error| unreachable!("fixture: {error}"));
    for (path, contents) in [
        (directory.path().join("index.html"), "<!doctype html>"),
        (vendor.join("openobserve-rum.js"), "export {};"),
        (vendor.join("openobserve-rum-LICENSE"), "Apache License"),
    ] {
        std::fs::write(path, contents).unwrap_or_else(|error| unreachable!("fixture: {error}"));
    }
    directory
}

async fn get(directory: &tempfile::TempDir, path: &str) -> (StatusCode, String, String) {
    let response = assets_router(Some(directory.path().to_path_buf()))
        .oneshot(
            Request::get(path)
                .body(Body::empty())
                .unwrap_or_else(|error| unreachable!("request: {error}")),
        )
        .await
        .unwrap_or_else(|error| unreachable!("response: {error}"));
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let body = to_bytes(response.into_body(), 16_384)
        .await
        .unwrap_or_else(|error| unreachable!("body: {error}"));
    (
        status,
        content_type,
        String::from_utf8_lossy(&body).into_owned(),
    )
}

// The SDK's notice must be served as itself, never as the SPA shell a client route gets.
#[tokio::test]
async fn vendored_files_are_served_as_themselves() {
    let directory = dist();
    let (status, content_type, body) = get(&directory, "/ui/vendor/openobserve-rum-LICENSE").await;
    assert_eq!(
        (status, content_type.as_str(), body.as_str()),
        (
            StatusCode::OK,
            "text/plain; charset=utf-8",
            "Apache License"
        )
    );
    let (status, content_type, _) = get(&directory, "/ui/vendor/openobserve-rum.js").await;
    assert_eq!(
        (status, content_type.as_str()),
        (StatusCode::OK, "text/javascript")
    );
    let (status, _, _) = get(&directory, "/ui/vendor/missing").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn client_routes_still_fall_back_to_the_shell() {
    let directory = dist();
    for path in ["/ui", "/ui/runs/owner.repo", "/ui/events"] {
        let (status, content_type, body) = get(&directory, path).await;
        assert_eq!(
            (status, content_type.as_str(), body.as_str()),
            (
                StatusCode::OK,
                "text/html; charset=utf-8",
                "<!doctype html>"
            ),
            "{path}"
        );
    }
}

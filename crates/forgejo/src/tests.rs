use std::os::unix::fs::PermissionsExt;

use axum::{
    Json, Router,
    http::{StatusCode, header::CONTENT_TYPE},
    routing::get,
};
use flanforge_identifiers::RepositoryName;
use serde_json::json;

use super::{
    BoundJob, ForgejoError, JobDiagnosis, JobPoll, read_secret_file,
    test_support::{FORGEJO_15, FORGEJO_16, binding, repository, serve, with_version},
};

#[tokio::test]
async fn reads_a_private_token_file() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let path = directory.path().join("token");
    tokio::fs::write(&path, "12345678901234567890\n")
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    assert_eq!(
        read_secret_file(&path).await.as_deref(),
        Ok("12345678901234567890")
    );
}

#[tokio::test]
async fn rejects_a_group_readable_token_file() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let path = directory.path().join("token");
    tokio::fs::write(&path, "12345678901234567890")
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640))
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    assert_eq!(read_secret_file(&path).await, Err(ForgejoError::Credential));
}

#[tokio::test]
async fn an_absent_job_listing_means_keep_waiting_rather_than_a_failure() {
    // Forgejo answers a search with no matches as `null`, and an empty body is
    // the same absence; both must poll again instead of failing the allocation.
    let application = Router::new()
        .route(
            "/api/v1/repos/owner/project/actions/runners/jobs",
            get(|| async { ([(CONTENT_TYPE, "application/json")], "null") }),
        )
        .route(
            "/api/v1/repos/owner/empty/actions/runners/jobs",
            get(|| async { ([(CONTENT_TYPE, "application/json")], "") }),
        );
    let client = serve(with_version(application, FORGEJO_15)).await;
    let empty =
        RepositoryName::new("owner/empty").unwrap_or_else(|error| unreachable!("fixture: {error}"));

    for repository in [repository(), empty] {
        assert_eq!(
            client.poll_job(&repository, &binding()).await,
            Ok(JobPoll::Waiting(JobDiagnosis::Pending)),
            "{repository}"
        );
    }
}

#[tokio::test]
async fn server_errors_and_rate_limits_are_transient_but_client_errors_are_not() {
    let application = Router::new()
        .route(
            "/api/v1/repos/owner/project/actions/runs/42/jobs",
            get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
        )
        .route(
            "/api/v1/repos/owner/limited/actions/runs/42/jobs",
            get(|| async { StatusCode::TOO_MANY_REQUESTS }),
        )
        .route(
            "/api/v1/repos/owner/refused/actions/runs/42/jobs",
            get(|| async { StatusCode::BAD_REQUEST }),
        );
    let client = serve(with_version(application, FORGEJO_16)).await;

    for (owner, expected) in [
        (
            "owner/project",
            ForgejoError::Transient(StatusCode::SERVICE_UNAVAILABLE),
        ),
        (
            "owner/limited",
            ForgejoError::Transient(StatusCode::TOO_MANY_REQUESTS),
        ),
        ("owner/refused", ForgejoError::Api),
    ] {
        let repository =
            RepositoryName::new(owner).unwrap_or_else(|error| unreachable!("fixture: {error}"));
        assert_eq!(
            client.poll_job(&repository, &binding()).await,
            Err(expected),
            "{owner}"
        );
    }
    assert!(ForgejoError::Unavailable.is_retryable());
    assert!(ForgejoError::Transient(StatusCode::BAD_GATEWAY).is_retryable());
    // An absent resource never comes back, so it joins the non-retryable set.
    assert!(!ForgejoError::Absent.is_retryable());
    assert!(!ForgejoError::Api.is_retryable());
}

#[tokio::test]
async fn an_unreadable_response_is_malformed_rather_than_a_rejection() {
    // A renamed status or a changed payload is Forgejo answering, not Forgejo
    // refusing: the job it describes may still be running.
    let job = |status: &str| {
        Json(json!([{
            "id": 7,
            "attempt": 1,
            "run_id": 42,
            "handle": "33ba7d51-59c6-44f8-9d2b-1b94f4033973",
            "name": "apple-build",
            "runs_on": ["macos-allocation"],
            "status": status,
            "task_id": 9
        }]))
    };
    let application = Router::new()
        .route(
            "/api/v1/repos/owner/project/actions/runs/42/jobs",
            get(move || async move { job("occupied") }),
        )
        .route(
            "/api/v1/repos/owner/empty/actions/runs/42/jobs",
            get(|| async { ([(CONTENT_TYPE, "application/json")], "{") }),
        )
        .route(
            "/api/v1/repos/owner/blank/actions/runs/42/jobs",
            get(move || async move { job("") }),
        );
    let client = serve(with_version(application, FORGEJO_16)).await;
    let bound = BoundJob {
        id: 7,
        handle: "33ba7d51-59c6-44f8-9d2b-1b94f4033973".into(),
    };

    for owner in ["owner/project", "owner/empty", "owner/blank"] {
        let repository =
            RepositoryName::new(owner).unwrap_or_else(|error| unreachable!("fixture: {error}"));
        assert_eq!(
            client.job_state(&repository, &binding(), &bound).await,
            Err(ForgejoError::Malformed),
            "{owner}"
        );
    }
    // Unreadable is neither retryable nor a rejection, so an observer holds its
    // idle window open instead of giving up on the allocation.
    assert!(!ForgejoError::Malformed.is_retryable());
    assert!(!ForgejoError::Malformed.is_rejection());
    assert!(ForgejoError::Api.is_rejection());
    assert!(ForgejoError::Absent.is_rejection());
    assert!(ForgejoError::ReadDenied.is_rejection());
    assert!(ForgejoError::Configuration.is_rejection());
    assert!(!ForgejoError::Unavailable.is_rejection());
    assert!(!ForgejoError::Transient(StatusCode::BAD_GATEWAY).is_rejection());
}

/// CORE-321: a response rejected at the JSON boundary logged only a Rust type
/// name, so a changed Forgejo format was undiagnosable from the daemon log.
#[test]
fn a_response_rejected_at_the_json_boundary_names_the_failing_field() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let (polled, logged) = flanforge_test_support::capture_logs(|| {
        runtime.block_on(async {
            let application = Router::new().route(
                "/api/v1/version",
                get(|| async { Json(json!({ "version": "16.0.6\u{7}" })) }),
            );
            serve(application)
                .await
                .poll_job(&repository(), &binding())
                .await
        })
    });

    assert_eq!(polled, Err(ForgejoError::Malformed));
    assert!(
        logged.contains("field=\"version\"") && logged.contains("code=\"text\""),
        "{logged}"
    );
}

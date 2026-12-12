use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{
        HeaderMap, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, LOCATION},
    },
    routing::post,
};
use flanforge_identifiers::RepositoryName;
use serde_json::{Value, json};
use tempfile::TempDir;
use validator::Validate;

use super::{RegistrationTokens, RunnerCredentials};
use crate::{
    ForgejoClient, ForgejoError,
    test_support::{FORGEJO_16, repository, serve_with_tokens, with_version, write_file},
};

const REGISTER: &str = "/api/actions/runner.v1.RunnerService/Register";
const REGISTRATION_TOKEN: &str = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_abcd";
const ROTATED_TOKEN: &str = "ZyXwVuTsRqPoNmLkJiHgFeDcBa9876543210_-zyxw";
const RUNNER_UUID: &str = "392c9434-6bb9-454b-b9ff-646875cf6691";
const RUNNER_TOKEN: &str = "09d130cf90f9d757d83e5cc5a5338c470f04b71c";

type Requests = Arc<Mutex<Vec<(HeaderMap, Value)>>>;

/// A fake `Register` endpoint that records every request and gives one reply.
struct FakeForgejo {
    client: ForgejoClient,
    requests: Requests,
    tokens: PathBuf,
    _directory: TempDir,
}

impl FakeForgejo {
    async fn new(status: StatusCode, reply: String) -> Self {
        let directory =
            tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
        let tokens = directory.path().join("registration-tokens.json");
        write_file(&tokens, &tokens_json(REGISTRATION_TOKEN), 0o600);
        let requests = Requests::default();
        let application = Router::new()
            .route(
                REGISTER,
                post(
                    move |State(requests): State<Requests>, headers: HeaderMap, body: Bytes| {
                        let reply = reply.clone();
                        async move {
                            let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
                            if let Ok(mut requests) = requests.lock() {
                                requests.push((headers, body));
                            }
                            (status, [(CONTENT_TYPE, "application/json")], reply)
                        }
                    },
                ),
            )
            .with_state(requests.clone());
        let client = serve_with_tokens(with_version(application, FORGEJO_16), Some(&tokens)).await;
        Self {
            client,
            requests,
            tokens,
            _directory: directory,
        }
    }

    async fn register(&self) -> Result<RunnerCredentials, ForgejoError> {
        self.client
            .register_ephemeral_runner(&repository(), "flanforged-test", "macos-allocation")
            .await
    }

    fn requests(&self) -> Vec<(HeaderMap, Value)> {
        self.requests
            .lock()
            .map(|requests| requests.clone())
            .unwrap_or_default()
    }
}

fn tokens_json(token: &str) -> String {
    json!({ "owner/project": token }).to_string()
}

fn runner_reply(id: &Value, ephemeral: Option<bool>) -> String {
    let mut runner = json!({
        "id": id,
        "uuid": RUNNER_UUID,
        "token": RUNNER_TOKEN,
        "name": "flanforged-test",
        "labels": ["macos-allocation"],
    });
    if let Some(ephemeral) = ephemeral {
        runner["ephemeral"] = json!(ephemeral);
    }
    json!({ "runner": runner }).to_string()
}

#[tokio::test]
async fn register_sends_one_ephemeral_connect_request_without_the_api_token() {
    let forgejo = FakeForgejo::new(StatusCode::OK, runner_reply(&json!("73"), Some(true))).await;

    let credentials = forgejo
        .register()
        .await
        .unwrap_or_else(|error| unreachable!("register: {error}"));
    assert_eq!(credentials.id, 73);
    assert_eq!(credentials.uuid, RUNNER_UUID);
    assert_eq!(credentials.token, RUNNER_TOKEN);

    let requests = forgejo.requests();
    let [(headers, body)] = requests.as_slice() else {
        unreachable!("one request, got {}", requests.len());
    };
    assert!(!headers.contains_key(AUTHORIZATION));
    assert_eq!(headers[CONTENT_TYPE], "application/json");
    assert_eq!(headers["connect-protocol-version"], "1");
    assert_eq!(
        *body,
        json!({
            "name": "flanforged-test",
            "token": REGISTRATION_TOKEN,
            "version": concat!("flanforged/", env!("CARGO_PKG_VERSION")),
            "labels": ["macos-allocation"],
            "ephemeral": true,
        })
    );
}

#[tokio::test]
async fn a_runner_id_reads_as_a_proto_string_or_a_number() {
    for id in [json!("73"), json!(73)] {
        let forgejo = FakeForgejo::new(StatusCode::OK, runner_reply(&id, Some(true))).await;
        assert_eq!(
            forgejo.register().await.map(|runner| runner.id),
            Ok(73),
            "{id}"
        );
    }
}

#[tokio::test]
async fn a_runner_not_echoed_as_ephemeral_is_unsupported() {
    // proto3 JSON drops a false bool, so absence is the same answer as false.
    for ephemeral in [Some(false), None] {
        let forgejo = FakeForgejo::new(StatusCode::OK, runner_reply(&json!("73"), ephemeral)).await;
        assert_eq!(
            forgejo.register().await.map(|runner| runner.id),
            Err(ForgejoError::Unsupported),
            "{ephemeral:?}"
        );
    }
}

#[tokio::test]
async fn malformed_runner_credentials_are_refused() {
    let replace = |field: &str, value: Value| {
        let mut reply: Value = serde_json::from_str(&runner_reply(&json!("73"), Some(true)))
            .unwrap_or_else(|error| unreachable!("fixture: {error}"));
        reply["runner"][field] = value;
        reply.to_string()
    };
    for reply in [
        replace("uuid", json!("$(touch)")),
        replace("token", json!("not-a-runner-token")),
        replace("id", json!("0")),
        replace("id", json!("seventy")),
        "x".repeat(70_000),
    ] {
        let forgejo = FakeForgejo::new(StatusCode::OK, reply).await;
        assert_eq!(
            forgejo.register().await.map(|runner| runner.id),
            Err(ForgejoError::Malformed)
        );
    }
}

#[tokio::test]
async fn refusals_map_by_status_and_connect_code() {
    let refused =
        json!({"code": "invalid_argument", "message": "runner registration token not found"});
    for (status, reply, expected) in [
        (
            StatusCode::BAD_REQUEST,
            refused.to_string(),
            ForgejoError::RegistrationRefused,
        ),
        (
            StatusCode::BAD_REQUEST,
            json!({"code": "failed_precondition"}).to_string(),
            ForgejoError::Api,
        ),
        (
            StatusCode::BAD_REQUEST,
            "<html>".to_owned(),
            ForgejoError::Api,
        ),
        (StatusCode::NOT_FOUND, String::new(), ForgejoError::Api),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            String::new(),
            ForgejoError::Transient(StatusCode::SERVICE_UNAVAILABLE),
        ),
        (
            StatusCode::TOO_MANY_REQUESTS,
            String::new(),
            ForgejoError::Transient(StatusCode::TOO_MANY_REQUESTS),
        ),
    ] {
        let forgejo = FakeForgejo::new(status, reply).await;
        assert_eq!(
            forgejo.register().await.map(|runner| runner.id),
            Err(expected),
            "{status}"
        );
    }
    assert!(ForgejoError::RegistrationRefused.is_rejection());
    assert!(!ForgejoError::RegistrationRefused.is_retryable());
}

#[tokio::test]
async fn a_repository_without_a_token_or_a_safe_label_makes_no_request() {
    let forgejo = FakeForgejo::new(StatusCode::OK, runner_reply(&json!("73"), Some(true))).await;
    let unserved =
        RepositoryName::new("owner/other").unwrap_or_else(|error| unreachable!("fixture: {error}"));

    assert_eq!(
        forgejo
            .client
            .register_ephemeral_runner(&unserved, "flanforged-test", "macos-allocation")
            .await
            .map(|runner| runner.id),
        Err(ForgejoError::MissingRegistrationToken)
    );
    assert_eq!(
        forgejo
            .client
            .register_ephemeral_runner(&repository(), "flanforged-test", "label;touch")
            .await
            .map(|runner| runner.id),
        Err(ForgejoError::Configuration)
    );
    assert!(
        forgejo.requests().is_empty(),
        "not empty: {:?}",
        forgejo.requests()
    );
    assert_eq!(
        forgejo.client.is_repository_served(&unserved).await,
        Ok(false)
    );
    assert_eq!(
        forgejo.client.is_repository_served(&repository()).await,
        Ok(true)
    );
}

#[tokio::test]
async fn a_redirect_to_another_origin_never_receives_the_registration_token() {
    let foreign = FakeForgejo::new(StatusCode::OK, runner_reply(&json!("73"), Some(true))).await;
    let target = format!("{}{}", foreign.client.server_url(), &REGISTER[1..]);
    let redirecting = Router::new().route(
        REGISTER,
        post(move || async move { (StatusCode::TEMPORARY_REDIRECT, [(LOCATION, target)]) }),
    );
    let client =
        serve_with_tokens(with_version(redirecting, FORGEJO_16), Some(&foreign.tokens)).await;

    assert_eq!(
        client
            .register_ephemeral_runner(&repository(), "flanforged-test", "macos-allocation")
            .await
            .map(|runner| runner.id),
        Err(ForgejoError::Api)
    );
    assert!(
        foreign.requests().is_empty(),
        "not empty: {:?}",
        foreign.requests()
    );
}

#[test]
fn no_token_reaches_debug_output_or_logs() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let ((credentials, tokens), logged) = flanforge_test_support::capture_logs(|| {
        runtime.block_on(async {
            let refused = FakeForgejo::new(
                StatusCode::BAD_REQUEST,
                json!({"code": "invalid_argument", "message": REGISTRATION_TOKEN}).to_string(),
            )
            .await;
            assert_eq!(
                refused.register().await.map(|runner| runner.id),
                Err(ForgejoError::RegistrationRefused)
            );
            let forgejo =
                FakeForgejo::new(StatusCode::OK, runner_reply(&json!("73"), Some(true))).await;
            let credentials = forgejo
                .register()
                .await
                .unwrap_or_else(|error| unreachable!("register: {error}"));
            let tokens = RegistrationTokens::load(&forgejo.tokens)
                .await
                .unwrap_or_else(|error| unreachable!("tokens: {error}"));
            (credentials, tokens)
        })
    });
    let printed = format!("{credentials:?} {tokens:?} {logged}");
    assert!(logged.contains("code=\"invalid_argument\""), "{logged}");
    assert!(printed.contains("owner/project"), "{printed}");
    for secret in [REGISTRATION_TOKEN, RUNNER_TOKEN, RUNNER_UUID] {
        assert!(!printed.contains(secret), "{secret} leaked: {printed}");
    }
}

#[tokio::test]
async fn a_rewritten_tokens_file_is_read_again_on_the_next_registration() {
    let forgejo = FakeForgejo::new(StatusCode::OK, runner_reply(&json!("73"), Some(true))).await;
    assert!(forgejo.register().await.is_ok());
    write_file(&forgejo.tokens, &tokens_json(ROTATED_TOKEN), 0o600);
    assert!(forgejo.register().await.is_ok());

    let sent: Vec<Value> = forgejo
        .requests()
        .into_iter()
        .map(|(_, body)| body["token"].clone())
        .collect();
    assert_eq!(sent, [json!(REGISTRATION_TOKEN), json!(ROTATED_TOKEN)]);

    write_file(&forgejo.tokens, "{}", 0o600);
    assert_eq!(
        forgejo.register().await.map(|runner| runner.id),
        Err(ForgejoError::MissingRegistrationToken)
    );
}

#[tokio::test]
async fn the_tokens_file_must_be_a_small_private_regular_file() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let path = directory.path().join("registration-tokens.json");
    write_file(&path, &tokens_json(REGISTRATION_TOKEN), 0o600);
    let tokens = RegistrationTokens::load(&path)
        .await
        .unwrap_or_else(|error| unreachable!("load: {error}"));
    assert_eq!(tokens.len(), 1);

    let link = directory.path().join("link.json");
    std::os::unix::fs::symlink(&path, &link).unwrap_or_else(|error| unreachable!("{error}"));
    let oversized = directory.path().join("oversized.json");
    write_file(
        &oversized,
        &format!("{{\"owner/project\": \"{}\"}}", "a".repeat(70_000)),
        0o600,
    );
    let readable = directory.path().join("readable.json");
    write_file(&readable, &tokens_json(REGISTRATION_TOKEN), 0o640);
    for rejected in [
        link,
        oversized,
        readable,
        directory.path().join("missing.json"),
    ] {
        assert_eq!(
            RegistrationTokens::load(&rejected)
                .await
                .map(|tokens| tokens.len()),
            Err(ForgejoError::Credential),
            "{}",
            rejected.display()
        );
    }
}

#[test]
fn the_tokens_document_names_the_check_it_fails() {
    let many: serde_json::Map<String, Value> = (0..257)
        .map(|index| (format!("owner/repo{index}"), json!(REGISTRATION_TOKEN)))
        .collect();
    for (document, check) in [
        (b"\xff".to_vec(), "utf8"),
        (b"{".to_vec(), "json"),
        (b"[]".to_vec(), "object"),
        (Value::Object(many).to_string().into_bytes(), "entries"),
        (
            json!({"owner": REGISTRATION_TOKEN})
                .to_string()
                .into_bytes(),
            "repository",
        ),
        (
            json!({"owner/../x": REGISTRATION_TOKEN})
                .to_string()
                .into_bytes(),
            "repository",
        ),
        (
            json!({"owner/project": "short"}).to_string().into_bytes(),
            "token",
        ),
        (
            json!({"owner/project": "a".repeat(256)})
                .to_string()
                .into_bytes(),
            "token",
        ),
        (
            json!({"owner/project": format!("{REGISTRATION_TOKEN} ")})
                .to_string()
                .into_bytes(),
            "token",
        ),
        (
            json!({"owner/project": 12_345}).to_string().into_bytes(),
            "token",
        ),
    ] {
        assert_eq!(
            RegistrationTokens::parse(&document).map(|tokens| tokens.len()),
            Err(check),
            "{check}"
        );
    }
    assert_eq!(
        RegistrationTokens::parse(b"{}").map(|tokens| tokens.is_empty()),
        Ok(true)
    );
}

#[test]
fn a_token_matches_only_the_exact_repository_spelling() {
    let tokens = RegistrationTokens::parse(tokens_json(REGISTRATION_TOKEN).as_bytes())
        .unwrap_or_else(|check| unreachable!("parse: {check}"));
    let differently_cased =
        RepositoryName::new("Owner/Project").unwrap_or_else(|error| unreachable!("{error}"));
    assert!(tokens.is_served(&repository()));
    assert_eq!(tokens.token(&repository()), Some(REGISTRATION_TOKEN));
    assert!(!tokens.is_served(&differently_cased));
    assert_eq!(tokens.token(&differently_cased), None);
}

#[test]
fn runner_credentials_are_structurally_validated() {
    let credentials = || RunnerCredentials {
        id: 73,
        uuid: RUNNER_UUID.into(),
        token: RUNNER_TOKEN.into(),
    };
    assert!(credentials().validate().is_ok());

    let mut invalid = credentials();
    invalid.id = 0;
    assert!(invalid.validate().is_err());

    let mut invalid = credentials();
    invalid.uuid = "$(touch)".into();
    assert!(invalid.validate().is_err());

    let mut invalid = credentials();
    invalid.token = "$(touch)".into();
    assert!(invalid.validate().is_err());
}

#[tokio::test]
async fn a_stored_token_is_read_back_privately_and_forgotten() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let path = directory.path().join("registration-tokens.json");
    let project = repository();
    let other = RepositoryName::new("owner/other").unwrap_or_else(|error| unreachable!("{error}"));
    assert_eq!(
        RegistrationTokens::store(&path, &project, REGISTRATION_TOKEN).await,
        Ok(true)
    );
    assert_eq!(
        RegistrationTokens::store(&path, &other, ROTATED_TOKEN).await,
        Ok(true)
    );
    assert_eq!(
        RegistrationTokens::store(&path, &project, ROTATED_TOKEN).await,
        Ok(false)
    );
    let mode = std::fs::metadata(&path)
        .unwrap_or_else(|error| unreachable!("{error}"))
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let tokens = RegistrationTokens::load(&path)
        .await
        .unwrap_or_else(|error| unreachable!("load: {error}"));
    assert_eq!(tokens.token(&project), Some(ROTATED_TOKEN));
    assert_eq!(tokens.repositories(), ["owner/other", "owner/project"]);

    assert_eq!(RegistrationTokens::forget(&path, &project).await, Ok(true));
    assert_eq!(RegistrationTokens::forget(&path, &project).await, Ok(false));
    assert_eq!(
        RegistrationTokens::store(&path, &project, "not a token").await,
        Err(ForgejoError::Credential)
    );
    let left = RegistrationTokens::load(&path)
        .await
        .unwrap_or_else(|error| unreachable!("load: {error}"));
    assert_eq!(left.repositories(), ["owner/other"]);
}

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

use flanforge_wire::{
    ConfigUpdate, ConfigUpdateResult, CreateUserRequest, EventPage, HotGuestView, LoginRequest,
    ProfileCreate, ProfileDelete, ProfileDeleteResult, SetPasswordRequest, WarmImageReapMode,
    WarmImageReapResult, WebuiErrorBody, WebuiMeta, WebuiSessionUser, WebuiUserInfo,
};

use crate::{ApiClient, ApiClientError, ApiFailure, ApiRequest, ApiResponse, Method, Transport};

type Outcome = Result<(), String>;

#[derive(Debug, Eq, PartialEq)]
struct RecordedFailure {
    method: Method,
    url: String,
    kind: &'static str,
    status: Option<u16>,
    body: Option<String>,
}

#[derive(Debug, Default)]
struct MockTransport {
    responses: Mutex<VecDeque<Result<ApiResponse, ApiClientError>>>,
    requests: Mutex<Vec<ApiRequest>>,
    failures: Mutex<Vec<RecordedFailure>>,
}

impl MockTransport {
    fn with_response(response: Result<ApiResponse, ApiClientError>) -> Self {
        let mut queue = VecDeque::new();
        queue.push_back(response);
        Self {
            responses: Mutex::new(queue),
            requests: Mutex::new(Vec::new()),
            failures: Mutex::new(Vec::new()),
        }
    }

    fn ok_json<T: serde::Serialize>(value: &T) -> Result<Self, String> {
        let body = serde_json::to_string(value).map_err(|error| error.to_string())?;
        Ok(Self::with_response(Ok(ApiResponse { status: 200, body })))
    }

    fn take_requests(&self) -> Result<Vec<ApiRequest>, String> {
        let mut guard = self
            .requests
            .lock()
            .map_err(|_| "requests mutex poisoned".to_owned())?;
        Ok(std::mem::take(&mut *guard))
    }

    fn take_failures(&self) -> Result<Vec<RecordedFailure>, String> {
        let mut guard = self
            .failures
            .lock()
            .map_err(|_| "failures mutex poisoned".to_owned())?;
        Ok(std::mem::take(&mut *guard))
    }
}

impl Transport for MockTransport {
    fn send(
        &self,
        request: ApiRequest,
    ) -> impl Future<Output = Result<ApiResponse, ApiClientError>> {
        if let Ok(mut guard) = self.requests.lock() {
            guard.push(request);
        }
        let next = self
            .responses
            .lock()
            .ok()
            .and_then(|mut queue| queue.pop_front());
        std::future::ready(next.unwrap_or_else(|| {
            Err(ApiClientError::Transport(
                "no queued mock response".to_owned(),
            ))
        }))
    }

    fn report(&self, failure: &ApiFailure<'_>) {
        if let Ok(mut guard) = self.failures.lock() {
            guard.push(RecordedFailure {
                method: failure.method,
                url: failure.url(),
                kind: failure.kind(),
                status: failure.error.status(),
                body: failure.body.map(str::to_owned),
            });
        }
    }
}

#[tokio::test]
async fn meta_decodes_response_and_records_no_failure() -> Outcome {
    let expected = WebuiMeta {
        version: "0.18.1".to_owned(),
        backend: "libvirt".to_owned(),
        authdb_enabled: true,
        oidc_enabled: false,
        public_read_only: false,
        needs_bootstrap: false,
        user: Some(WebuiSessionUser {
            id: 1,
            username: "operator".to_owned(),
            auth_source: "authdb".to_owned(),
        }),
        rum: None,
    };
    let transport = MockTransport::ok_json(&expected)?;
    let client = ApiClient::new(transport);
    let actual = client.meta().await.map_err(|error| error.to_string())?;
    assert_eq!(actual, expected);
    Ok(())
}

#[tokio::test]
async fn query_and_path_encoding_work_for_history_events_and_reap() -> Outcome {
    let page = EventPage {
        items: Vec::new(),
        next_cursor: None,
    };
    let transport = MockTransport::ok_json(&page)?;
    let client = ApiClient::new(transport);
    let fetched = client
        .events(100, Some("hot_claimed"), Some(42))
        .await
        .map_err(|error| error.to_string())?;
    assert_eq!(fetched, page);

    let reap_result = WarmImageReapResult {
        images: Vec::new(),
        retired: Vec::new(),
    };
    let body = serde_json::to_string(&reap_result).map_err(|error| error.to_string())?;
    let transport = MockTransport::with_response(Ok(ApiResponse { status: 200, body }));
    let client = ApiClient::new(transport);
    let _ = client
        .reap_warm_images("team/linux ci", WarmImageReapMode::Oldest)
        .await
        .map_err(|error| error.to_string())?;
    let requests = client.transport_requests_for_test()?;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, Method::Post);
    assert_eq!(
        requests[0].path,
        "/api/v1/warm-images/team%2Flinux%20ci/reap"
    );
    assert_eq!(requests[0].body.as_deref(), Some(r#"{"mode":"oldest"}"#));
    Ok(())
}

#[tokio::test]
async fn session_and_user_mutations_send_expected_requests() -> Outcome {
    let transport = MockTransport::with_response(Ok(ApiResponse {
        status: 204,
        body: String::new(),
    }));
    let client = ApiClient::new(transport);
    client
        .login(&LoginRequest {
            username: "operator".to_owned(),
            password: "correct-horse-battery".to_owned(),
        })
        .await
        .map_err(|error| error.to_string())?;
    let requests = client.transport_requests_for_test()?;
    assert_eq!(requests[0].method, Method::Post);
    assert_eq!(requests[0].path, "/api/v1/session");
    assert!(requests[0].body.is_some());

    let transport = MockTransport::with_response(Ok(ApiResponse {
        status: 204,
        body: String::new(),
    }));
    let client = ApiClient::new(transport);
    client.logout().await.map_err(|error| error.to_string())?;
    let requests = client.transport_requests_for_test()?;
    assert_eq!(requests[0].method, Method::Delete);
    assert_eq!(requests[0].path, "/api/v1/session");
    assert!(requests[0].body.is_none());

    let user = WebuiUserInfo {
        id: 7,
        username: "reviewer".to_owned(),
        auth_source: "authdb".to_owned(),
        created_at_unix: 1_760_000_000,
    };
    let transport = MockTransport::ok_json(&user)?;
    let client = ApiClient::new(transport);
    let created = client
        .create_user(&CreateUserRequest {
            username: "reviewer".to_owned(),
            password: "correct-horse-battery".to_owned(),
        })
        .await
        .map_err(|error| error.to_string())?;
    assert_eq!(created, user);

    let transport = MockTransport::with_response(Ok(ApiResponse {
        status: 204,
        body: String::new(),
    }));
    let client = ApiClient::new(transport);
    client
        .set_user_password(
            7,
            &SetPasswordRequest {
                password: "new-password-123".to_owned(),
            },
        )
        .await
        .map_err(|error| error.to_string())?;
    let requests = client.transport_requests_for_test()?;
    assert_eq!(requests[0].method, Method::Post);
    assert_eq!(requests[0].path, "/api/v1/users/7/password");
    Ok(())
}

#[tokio::test]
async fn config_and_profile_mutations_send_expected_requests() -> Outcome {
    let update_result = ConfigUpdateResult {
        version: "a".repeat(64),
        restart_pending: Vec::new(),
        reloaded: true,
    };
    let transport = MockTransport::ok_json(&update_result)?;
    let client = ApiClient::new(transport);
    let mut changes = BTreeMap::new();
    changes.insert("logging.level".to_owned(), serde_json::json!("debug"));
    let updated = client
        .update_config(&ConfigUpdate {
            version: "0".repeat(64),
            changes,
        })
        .await
        .map_err(|error| error.to_string())?;
    assert_eq!(updated, update_result);

    let transport = MockTransport::ok_json(&update_result)?;
    let client = ApiClient::new(transport);
    let _ = client
        .create_profile(
            "linux-ci",
            &ProfileCreate {
                version: "0".repeat(64),
                profile: serde_json::json!({}),
            },
        )
        .await
        .map_err(|error| error.to_string())?;
    let requests = client.transport_requests_for_test()?;
    assert_eq!(requests[0].method, Method::Put);
    assert_eq!(requests[0].path, "/api/v1/profiles/linux-ci");

    let delete_result = ProfileDeleteResult {
        version: "b".repeat(64),
        restart_pending: Vec::new(),
        reloaded: true,
        hot_machines: vec!["hot-1".to_owned()],
    };
    let transport = MockTransport::ok_json(&delete_result)?;
    let client = ApiClient::new(transport);
    let deleted = client
        .delete_profile(
            "linux-ci",
            &ProfileDelete {
                version: "a".repeat(64),
            },
        )
        .await
        .map_err(|error| error.to_string())?;
    assert_eq!(deleted, delete_result);
    Ok(())
}

#[tokio::test]
async fn errors_decode_envelope_and_report_once() -> Outcome {
    let transport = MockTransport::with_response(Ok(ApiResponse {
        status: 401,
        body: serde_json::to_string(&WebuiErrorBody {
            error: "authentication required".to_owned(),
        })
        .map_err(|error| error.to_string())?,
    }));
    let client = ApiClient::new(transport);
    let Err(error) = client.users().await else {
        return Err("expected 401 error".to_owned());
    };
    assert!(error.is_unauthorized());
    assert_eq!(error.status(), Some(401));
    let failures = client.transport_failures_for_test()?;
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "server");
    assert_eq!(failures[0].status, Some(401));

    let transport = MockTransport::with_response(Ok(ApiResponse {
        status: 403,
        body: r#"{"error":"forbidden"}"#.to_owned(),
    }));
    let client = ApiClient::new(transport);
    let Err(error) = client.delete_user(1).await else {
        return Err("expected 403 error".to_owned());
    };
    assert!(error.is_forbidden());

    let transport = MockTransport::with_response(Ok(ApiResponse {
        status: 503,
        body: r#"{"error":"lane 7 busy"}"#.to_owned(),
    }));
    let client = ApiClient::new(transport);
    let Err(error) = client.retire_hot_guest("hot-7", true).await else {
        return Err("expected 503 error".to_owned());
    };
    assert_eq!(
        error,
        ApiClientError::Http {
            status: 503,
            message: "lane 7 busy".to_owned(),
        }
    );
    let failures = client.transport_failures_for_test()?;
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].method, Method::Post);
    assert_eq!(failures[0].url, "/api/v1/hot/hot-7/retire");
    assert_eq!(
        failures[0].body.as_deref(),
        Some(r#"{"error":"lane 7 busy"}"#)
    );

    let transport = MockTransport::with_response(Ok(ApiResponse {
        status: 200,
        body: "not-json".to_owned(),
    }));
    let client = ApiClient::new(transport);
    let Err(error) = client.hot_guests().await else {
        return Err("expected decode error".to_owned());
    };
    assert!(matches!(error, ApiClientError::Decode(_)));
    let failures = client.transport_failures_for_test()?;
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "local");

    let transport = MockTransport::with_response(Err(ApiClientError::Transport(
        "connection refused".to_owned(),
    )));
    let client = ApiClient::new(transport);
    let Err(error) = client
        .get_json::<Vec<HotGuestView>>("/api/v1/hot?x=1")
        .await
    else {
        return Err("expected transport error".to_owned());
    };
    assert_eq!(
        error,
        ApiClientError::Transport("connection refused".to_owned())
    );
    let failures = client.transport_failures_for_test()?;
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "transport");
    assert_eq!(failures[0].url, "/api/v1/hot?x=1");
    assert!(failures[0].body.is_none());
    Ok(())
}

impl ApiClient<MockTransport> {
    fn transport_requests_for_test(&self) -> Result<Vec<ApiRequest>, String> {
        self.transport_ref_for_test().take_requests()
    }

    fn transport_failures_for_test(&self) -> Result<Vec<RecordedFailure>, String> {
        self.transport_ref_for_test().take_failures()
    }
}

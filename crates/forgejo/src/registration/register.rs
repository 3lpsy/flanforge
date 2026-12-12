use flanforge_identifiers::RepositoryName;
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Deserializer, Serialize};
use validator::Validate;

use crate::{
    ForgejoClient, ForgejoError,
    client::USER_AGENT,
    models::{RESPONSE_BYTES, bounded_json, is_opaque_token, is_transient_status},
};

/// The runner protocol's unary `Register` call, spoken as Connect JSON.
const REGISTER_PATH: [&str; 4] = ["api", "actions", "runner.v1.RunnerService", "Register"];

/// What `Register` hands back for one runner. Only the guest that runs the
/// bound job ever sees it, and `Debug` redacts both secrets.
#[derive(Deserialize, Validate)]
pub struct RunnerCredentials {
    #[serde(deserialize_with = "proto_int64")]
    #[validate(range(min = 1))]
    pub id: i64,
    #[validate(custom(function = "crate::models::validate_uuid"))]
    pub uuid: String,
    #[validate(custom(function = "crate::models::validate_runner_token"))]
    pub token: String,
}

impl std::fmt::Debug for RunnerCredentials {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RunnerCredentials")
            .field("id", &self.id)
            .field("uuid", &"[REDACTED]")
            .field("token", &"[REDACTED]")
            .finish()
    }
}

#[derive(Serialize)]
struct RegisterRequest<'a> {
    name: &'a str,
    token: &'a str,
    version: &'static str,
    labels: [&'a str; 1],
    ephemeral: bool,
}

#[derive(Deserialize, Validate)]
struct RegisterResponse {
    #[validate(nested)]
    runner: RegisteredRunner,
}

#[derive(Deserialize, Validate)]
struct RegisteredRunner {
    #[serde(flatten)]
    #[validate(nested)]
    credentials: RunnerCredentials,
    // proto3 JSON omits a false bool, so absence is the false echo.
    #[serde(default)]
    ephemeral: bool,
}

#[derive(Deserialize, Validate)]
struct ConnectError {
    #[validate(length(min = 1, max = 32))]
    #[validate(custom(function = "crate::models::validate_token"))]
    code: String,
}

impl ForgejoClient {
    /// Registers one ephemeral runner with this repository's registration
    /// token. The guest only ever receives the returned runner credentials.
    ///
    /// # Errors
    ///
    /// Returns `Unsupported` below Forgejo 15 or when Forgejo does not echo the
    /// runner as ephemeral, `MissingRegistrationToken` without a request when
    /// the tokens file has no entry, and `RegistrationRefused` for a rejected token.
    pub async fn register_ephemeral_runner(
        &self,
        repository: &RepositoryName,
        name: &str,
        label: &str,
    ) -> Result<RunnerCredentials, ForgejoError> {
        if !is_opaque_token(name) || !is_opaque_token(label) {
            return Err(ForgejoError::Configuration);
        }
        // An old server would keep the runner persistent, so refuse before `Register`.
        self.job_api().await?;
        let tokens = self.registration_tokens().await?;
        let Some(token) = tokens.token(repository) else {
            tracing::warn!(%repository, "no runner registration token is configured");
            return Err(ForgejoError::MissingRegistrationToken);
        };
        tracing::debug!(%repository, runner = name, "registering ephemeral Forgejo runner");
        let url = self.register_url()?;
        let registered: RegisterResponse = flanforge_trace_context::operation_result(
            flanforge_trace_context::Operation::ForgejoRegister,
            async {
                crate::client::note_host(&url);
                let response = self
                    .client
                    .post(url)
                    .header("Connect-Protocol-Version", "1")
                    .json(&RegisterRequest {
                        name,
                        token,
                        version: USER_AGENT,
                        labels: [label],
                        ephemeral: true,
                    })
                    .send()
                    .await
                    .map_err(|_| ForgejoError::Unavailable)?;
                flanforge_trace_context::note_status(response.status().as_u16());
                if !response.status().is_success() {
                    return Err(registration_error(repository, response).await);
                }
                bounded_json(response, RESPONSE_BYTES).await
            },
        )
        .await?;
        let runner = registered.runner;
        if !runner.ephemeral {
            tracing::warn!(
                %repository,
                runner = name,
                runner_id = runner.credentials.id,
                "Forgejo registered the runner as persistent; remove it by name"
            );
            return Err(ForgejoError::Unsupported);
        }
        tracing::info!(%repository, runner = name, runner_id = runner.credentials.id, "ephemeral Forgejo runner registered");
        Ok(runner.credentials)
    }

    fn register_url(&self) -> Result<Url, ForgejoError> {
        let mut url = self.server_url();
        url.path_segments_mut()
            .map_err(|()| ForgejoError::Configuration)?
            .pop_if_empty()
            .extend(REGISTER_PATH);
        Ok(url)
    }
}

/// Maps a refused `Register`. Only the Connect code is logged: the message
/// body is Forgejo's text, and nothing here may echo a token.
async fn registration_error(
    repository: &RepositoryName,
    response: reqwest::Response,
) -> ForgejoError {
    let status = response.status();
    if is_transient_status(status) {
        tracing::warn!(%repository, status = status.as_u16(), "Forgejo runner registration failed transiently");
        return ForgejoError::Transient(status);
    }
    let code = bounded_json::<ConnectError>(response, RESPONSE_BYTES)
        .await
        .ok()
        .map(|error| error.code);
    if let Some(code) = code.as_deref() {
        flanforge_trace_context::note_upstream_code(code);
    }
    tracing::warn!(
        %repository,
        status = status.as_u16(),
        code = code.as_deref().unwrap_or("none"),
        "Forgejo refused the runner registration"
    );
    if status == StatusCode::BAD_REQUEST && code.as_deref() == Some("invalid_argument") {
        ForgejoError::RegistrationRefused
    } else {
        ForgejoError::Api
    }
}

/// proto3 JSON writes an `int64` as a string; a plain number is accepted too.
fn proto_int64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Int64 {
        Number(i64),
        Text(String),
    }
    match Int64::deserialize(deserializer)? {
        Int64::Number(value) => Ok(value),
        Int64::Text(text) => text.parse().map_err(serde::de::Error::custom),
    }
}

use std::time::Duration;

use reqwest::StatusCode;
use serde::Deserialize;
use tokio::{sync::Mutex, time::Instant};
use validator::Validate;

use super::JobApi;
use crate::{
    ForgejoClient, ForgejoError,
    models::{RESPONSE_BYTES, bounded_json, ensure_success},
};

/// How long one version read decides the job routes. It is the whole upgrade
/// story: an in-place move from 15 to 16 switches routes within this window.
const DETECTION_TTL: Duration = Duration::from_mins(10);

/// The Forgejo release the client talks to and the job routes it selects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServerVersion {
    pub version: String,
    /// `None` for a server below Forgejo 15.
    job_api: Option<JobApi>,
}

impl ServerVersion {
    fn new(version: String) -> Self {
        let job_api = job_api_for(&version);
        Self { version, job_api }
    }

    /// The job routes, or `Unsupported` below Forgejo 15.
    ///
    /// # Errors
    ///
    /// Returns `Unsupported` for a server below Forgejo 15.
    pub fn job_api(&self) -> Result<JobApi, ForgejoError> {
        self.job_api.ok_or(ForgejoError::Unsupported)
    }

    fn log(&self) {
        let version = self.version.as_str();
        match self.job_api {
            None => tracing::warn!(version, "{}", ForgejoError::Unsupported),
            Some(job_api) if major(version).is_none() => tracing::warn!(
                version,
                ?job_api,
                "Forgejo version is unparseable; assuming the Forgejo 16 job routes"
            ),
            Some(job_api) => tracing::info!(version, ?job_api, "Forgejo version detected"),
        }
    }
}

/// The last version read, shared by every clone of one client.
#[derive(Debug, Default)]
pub(crate) struct JobApiCache {
    detected: Mutex<Option<(ServerVersion, Instant)>>,
}

#[derive(Deserialize, Validate)]
struct VersionResponse {
    #[validate(length(max = 128))]
    #[validate(custom(function = "crate::models::validate_text"))]
    version: String,
}

impl ForgejoClient {
    /// The server's version, read at most once per `DETECTION_TTL`.
    ///
    /// # Errors
    ///
    /// Returns the first read's error. A failed refresh keeps the previous
    /// answer and is retried on the next call.
    pub(crate) async fn server_version(&self) -> Result<ServerVersion, ForgejoError> {
        let mut detected = self.detection.detected.lock().await;
        if let Some((server, read_at)) = detected.as_ref()
            && read_at.elapsed() < DETECTION_TTL
        {
            return Ok(server.clone());
        }
        match self.read_version().await {
            Ok(version) => {
                let server = ServerVersion::new(version);
                if detected
                    .as_ref()
                    .is_none_or(|(previous, _)| *previous != server)
                {
                    server.log();
                }
                *detected = Some((server.clone(), Instant::now()));
                Ok(server)
            }
            Err(error) => match detected.as_ref() {
                Some((previous, _)) => {
                    tracing::debug!(%error, "Forgejo version refresh failed; keeping the previous answer");
                    Ok(previous.clone())
                }
                None => Err(error),
            },
        }
    }

    /// The job routes this server supports.
    pub(crate) async fn job_api(&self) -> Result<JobApi, ForgejoError> {
        self.server_version().await?.job_api()
    }

    /// Reads `GET /version` with the API token, which a sign-in-only instance
    /// requires even though the route needs no token scope.
    async fn read_version(&self) -> Result<String, ForgejoError> {
        let response = self.get(self.api_url(["version"])?).await?;
        let status = response.status();
        if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
            tracing::warn!(
                status = status.as_u16(),
                "Forgejo refused the API token on the version read; check forgejo.api_token_file"
            );
            return Err(ForgejoError::Credential);
        }
        let response: VersionResponse =
            bounded_json(ensure_success(response)?, RESPONSE_BYTES).await?;
        Ok(response.version)
    }
}

/// Forgejo 16 and newer list a run's jobs to readers; 15 lists jobs only to
/// owners; anything older, Gitea's `1.x` included, is `None`.
pub(super) fn job_api_for(version: &str) -> Option<JobApi> {
    match major(version) {
        Some(16..) | None => Some(JobApi::RunJobs),
        Some(15) => Some(JobApi::OwnerSearch),
        Some(_) => None,
    }
}

/// The leading digits before the first `.`, so every build suffix parses.
fn major(version: &str) -> Option<u64> {
    let (major, _) = version.split_once('.')?;
    if major.is_empty() || !major.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    major.parse().ok()
}

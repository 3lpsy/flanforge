use std::{sync::Arc, time::Duration};

use flanforge_config_model::ForgejoConfig;
use flanforge_identifiers::RepositoryName;
use reqwest::{Url, redirect};

use super::{error::ForgejoError, jobs::JobApiCache};

/// Sent as the user agent and as the version a registered runner reports.
pub(super) const USER_AGENT: &str = concat!("flanforged/", env!("CARGO_PKG_VERSION"));

#[derive(Clone)]
pub struct ForgejoClient {
    pub(super) config: Arc<ForgejoConfig>,
    pub(super) client: reqwest::Client,
    pub(super) token: Arc<Secret>,
    pub(super) detection: Arc<JobApiCache>,
}

pub(super) struct Secret(pub(super) String);

impl std::fmt::Debug for ForgejoClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ForgejoClient")
            .field("api_url", &self.config.api_url)
            .finish_non_exhaustive()
    }
}

impl ForgejoClient {
    /// Constructs a client around a host-only API token.
    ///
    /// # Errors
    ///
    /// Returns an error when the HTTP client cannot be configured.
    pub fn new(config: Arc<ForgejoConfig>, token: String) -> Result<Self, ForgejoError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.http_timeout_seconds))
            .user_agent(USER_AGENT)
            .redirect(same_origin_redirects())
            .build()
            .map_err(|_| ForgejoError::Unavailable)?;
        Ok(Self {
            config,
            client,
            token: Arc::new(Secret(token)),
            detection: Arc::default(),
        })
    }

    #[must_use]
    pub fn server_url(&self) -> Url {
        let mut url = self.config.api_url.clone();
        url.set_path("");
        url.set_query(None);
        url.set_fragment(None);
        url
    }

    /// An API route under `api_url`, such as `["version"]`.
    pub(super) fn api_url<I>(&self, segments: I) -> Result<Url, ForgejoError>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let mut url = self.config.api_url.clone();
        url.path_segments_mut()
            .map_err(|()| ForgejoError::Configuration)?
            .pop_if_empty()
            .extend(segments);
        Ok(url)
    }

    /// An API route under one repository, such as `["actions", "runners"]`.
    pub(super) fn repository_url<I>(
        &self,
        repository: &RepositoryName,
        segments: I,
    ) -> Result<Url, ForgejoError>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let mut url = self.api_url(["repos", repository.owner(), repository.repository()])?;
        url.path_segments_mut()
            .map_err(|()| ForgejoError::Configuration)?
            .extend(segments);
        Ok(url)
    }

    /// Sends one GET carrying the API token.
    pub(super) async fn get(&self, url: Url) -> Result<reqwest::Response, ForgejoError> {
        flanforge_trace_context::operation_result(
            flanforge_trace_context::Operation::ForgejoRequest,
            async {
                note_host(&url);
                let response = self
                    .client
                    .get(url)
                    .bearer_auth(&self.token.0)
                    .send()
                    .await
                    .map_err(|_| ForgejoError::Unavailable)?;
                flanforge_trace_context::note_status(response.status().as_u16());
                Ok(response)
            },
        )
        .await
    }
}

/// Names the Forgejo host on the call's log line; the path holds repository names, so it stays off.
pub(crate) fn note_host(url: &Url) {
    if let Some(host) = url.host_str() {
        match url.port() {
            Some(port) => flanforge_trace_context::note_peer(&format!("{host}:{port}"), None),
            None => flanforge_trace_context::note_peer(host, None),
        }
    }
}

/// A redirect to another origin would carry a registration token in its body
/// (307 and 308 keep it), so only same-origin redirects are followed.
fn same_origin_redirects() -> redirect::Policy {
    redirect::Policy::custom(|attempt| {
        let is_same_origin = attempt
            .previous()
            .first()
            .is_some_and(|first| first.origin() == attempt.url().origin());
        if is_same_origin && attempt.previous().len() < 10 {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

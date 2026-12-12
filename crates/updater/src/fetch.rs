use std::{path::Path, time::Duration};

use flanforge_config_model::Config;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use url::Url;

use super::UpdateError;

/// Fetches release files over HTTPS only. Forgejo's API token goes only to the Forgejo
/// origin, and reqwest drops it on a redirect elsewhere.
#[derive(Debug)]
pub(crate) struct Fetcher {
    client: reqwest::Client,
    forgejo_origin: url::Origin,
    forgejo_token_file: std::path::PathBuf,
}

impl Fetcher {
    pub(crate) fn new(config: &Config) -> Result<Self, UpdateError> {
        let policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 5 {
                attempt.error("too many release redirects")
            } else if attempt.url().scheme() != "https" {
                attempt.error("a release redirect left HTTPS")
            } else {
                attempt.follow()
            }
        });
        let client = reqwest::Client::builder()
            .redirect(policy)
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(config.updater.download_timeout_seconds))
            .build()
            .map_err(|error| UpdateError::Internal(error.to_string()))?;
        Ok(Self {
            client,
            forgejo_origin: config.forgejo.api_url.origin(),
            forgejo_token_file: config.forgejo.api_token_file.clone(),
        })
    }

    async fn response(&self, url: &Url) -> Result<reqwest::Response, UpdateError> {
        let mut request = self
            .client
            .get(url.clone())
            .header(reqwest::header::CACHE_CONTROL, "no-cache");
        if url.origin() == self.forgejo_origin {
            let token = flanforge_forgejo::read_secret_file(&self.forgejo_token_file)
                .await
                .map_err(|_| UpdateError::Internal("cannot read the Forgejo API token".into()))?;
            request = request.header(reqwest::header::AUTHORIZATION, format!("token {token}"));
        }
        if let Some(host) = url.host_str() {
            flanforge_trace_context::note_peer(host, None);
        }
        let response = request
            .send()
            .await
            .map_err(|error| upstream(url, &error.without_url().to_string()))?;
        flanforge_trace_context::note_status(response.status().as_u16());
        if !response.status().is_success() {
            return Err(upstream(
                url,
                &format!("HTTP {}", response.status().as_u16()),
            ));
        }
        Ok(response)
    }

    /// A small release file, refused past `limit` bytes.
    pub(crate) async fn bytes(&self, url: &Url, limit: usize) -> Result<Vec<u8>, UpdateError> {
        flanforge_trace_context::operation_result(
            flanforge_trace_context::Operation::ReleaseFetch,
            self.read_bytes(url, limit),
        )
        .await
    }

    async fn read_bytes(&self, url: &Url, limit: usize) -> Result<Vec<u8>, UpdateError> {
        let mut response = self.response(url).await?;
        let mut output = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| upstream(url, &error.without_url().to_string()))?
        {
            if chunk.len() > limit.saturating_sub(output.len()) {
                return Err(upstream(
                    url,
                    "the file is larger than a release file can be",
                ));
            }
            output.extend_from_slice(&chunk);
        }
        Ok(output)
    }

    /// Streams the artifact into `path`, bounded, and returns its SHA-256.
    pub(crate) async fn download(&self, url: &Url, path: &Path) -> Result<String, UpdateError> {
        flanforge_trace_context::operation_result(
            flanforge_trace_context::Operation::ReleaseFetch,
            self.stream_to(url, path),
        )
        .await
    }

    async fn stream_to(&self, url: &Url, path: &Path) -> Result<String, UpdateError> {
        let mut response = self.response(url).await?;
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(path)
            .await?;
        let mut digest = Sha256::new();
        let mut count = 0_u64;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| upstream(url, &error.without_url().to_string()))?
        {
            count = count.saturating_add(chunk.len() as u64);
            if count > flanforge_update::ARTIFACT_MAX_BYTES {
                return Err(upstream(url, "the artifact exceeds the size bound"));
            }
            digest.update(&chunk);
            file.write_all(&chunk).await?;
        }
        file.sync_all().await?;
        Ok(format!("{:x}", digest.finalize()))
    }
}

// Names the file, never a query string or credential.
fn upstream(url: &Url, reason: &str) -> UpdateError {
    let name = url
        .path_segments()
        .and_then(Iterator::last)
        .unwrap_or("release file");
    UpdateError::Upstream(format!("cannot fetch {name}: {reason}"))
}

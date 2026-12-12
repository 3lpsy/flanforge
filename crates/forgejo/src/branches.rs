use flanforge_identifiers::RepositoryName;
use flanforge_utils::is_safe_git_ref;
use reqwest::StatusCode;
use serde::Deserialize;
use validator::Validate;

use crate::{
    ForgejoClient, ForgejoError,
    models::{RESPONSE_BYTES, bounded_json, ensure_success},
};

/// The one field of Forgejo's branch record this client reads.
#[derive(Debug, Deserialize, Validate)]
struct Branch {
    protected: bool,
}

impl ForgejoClient {
    /// Whether a protection rule covers the branch `git_ref` names. Only
    /// branches are looked up, so a tag or pull request ref reads as unprotected.
    ///
    /// # Errors
    ///
    /// Returns `Configuration` for an unsafe ref, `Absent` for a branch Forgejo
    /// does not have, `ReadDenied` when the token cannot read the repository, or
    /// the transport and decoding errors.
    pub async fn is_branch_protected(
        &self,
        repository: &RepositoryName,
        git_ref: &str,
    ) -> Result<bool, ForgejoError> {
        if !is_safe_git_ref(git_ref) {
            return Err(ForgejoError::Configuration);
        }
        let Some(branch) = git_ref.strip_prefix("refs/heads/") else {
            return Ok(false);
        };
        let segments = std::iter::once("branches").chain(branch.split('/'));
        let response = self.get(self.repository_url(repository, segments)?).await?;
        if response.status() == StatusCode::FORBIDDEN {
            tracing::warn!(%repository, "{}", ForgejoError::ReadDenied);
            return Err(ForgejoError::ReadDenied);
        }
        let branch: Branch = bounded_json(ensure_success(response)?, RESPONSE_BYTES).await?;
        Ok(branch.protected)
    }
}

#[cfg(test)]
mod tests {
    use axum::{Json, Router, http::StatusCode, routing::get};
    use flanforge_identifiers::RepositoryName;
    use serde_json::json;

    use crate::{
        ForgejoError,
        test_support::{repository, serve},
    };

    #[tokio::test]
    async fn reads_protection_from_the_branch_record() {
        let application = Router::new()
            .route(
                "/api/v1/repos/owner/project/branches/master",
                get(|| async { Json(json!({ "name": "master", "protected": true })) }),
            )
            .route(
                "/api/v1/repos/owner/project/branches/feat/nested",
                get(|| async { Json(json!({ "name": "feat/nested", "protected": false })) }),
            )
            .route(
                "/api/v1/repos/owner/hidden/branches/master",
                get(|| async { StatusCode::FORBIDDEN }),
            );
        let client = serve(application).await;
        let project = repository();
        let hidden = RepositoryName::new("owner/hidden")
            .unwrap_or_else(|error| unreachable!("fixture: {error}"));

        assert_eq!(
            client
                .is_branch_protected(&project, "refs/heads/master")
                .await,
            Ok(true)
        );
        assert_eq!(
            client
                .is_branch_protected(&project, "refs/heads/feat/nested")
                .await,
            Ok(false)
        );
        assert_eq!(
            client
                .is_branch_protected(&project, "refs/heads/gone")
                .await,
            Err(ForgejoError::Absent)
        );
        assert_eq!(
            client
                .is_branch_protected(&hidden, "refs/heads/master")
                .await,
            Err(ForgejoError::ReadDenied)
        );
        // Only branches are looked up; an unsafe ref never reaches the server.
        assert_eq!(
            client.is_branch_protected(&project, "refs/tags/v1").await,
            Ok(false)
        );
        assert_eq!(
            client
                .is_branch_protected(&project, "refs/heads/../admin")
                .await,
            Err(ForgejoError::Configuration)
        );
    }
}

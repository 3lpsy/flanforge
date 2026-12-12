use flanforge_identifiers::RepositoryName;

use super::{BoundJob, JobBinding, JobPoll, JobState, ServerVersion, state};
use crate::{ForgejoClient, ForgejoError};

/// What the daemon logs at start; nothing in it ever fails start.
#[derive(Debug)]
pub struct ForgejoReadiness {
    pub server: Result<ServerVersion, ForgejoError>,
    /// How many repositories the registration tokens file covers.
    pub registration_tokens: Result<usize, ForgejoError>,
    pub repositories: Vec<RepositoryReadiness>,
}

/// One served repository's findings.
#[derive(Debug)]
pub struct RepositoryReadiness {
    pub repository: RepositoryName,
    pub readable: Result<(), ForgejoError>,
    /// Whether the owner search answers; `None` where the server does not need it.
    pub owner_search: Option<Result<(), ForgejoError>>,
}

impl ForgejoClient {
    /// Polls once for the allocation's job, explaining an empty answer.
    ///
    /// # Errors
    ///
    /// Returns `Unsupported` below Forgejo 15, an access error naming its fix,
    /// or an error when Forgejo returns an ambiguous or inconsistent job.
    pub async fn poll_job(
        &self,
        repository: &RepositoryName,
        binding: &JobBinding<'_>,
    ) -> Result<JobPoll, ForgejoError> {
        tracing::trace!(%repository, run_id = binding.run_id, "polling Forgejo for the bound waiting job");
        self.job_api().await?.poll(self, repository, binding).await
    }

    /// Reads the bound job's current state.
    ///
    /// # Errors
    ///
    /// Returns an error when the listing cannot be read, including a 404 for
    /// the listing itself: neither `Absent` nor `ReadDenied` is a job state.
    pub async fn job_state(
        &self,
        repository: &RepositoryName,
        binding: &JobBinding<'_>,
        bound: &BoundJob,
    ) -> Result<JobState, ForgejoError> {
        let jobs = self
            .job_api()
            .await?
            .observe(self, repository, binding)
            .await?;
        let state = state::job_state(&jobs, bound)?;
        tracing::trace!(%repository, job_id = bound.id, ?state, "Forgejo bound job observed");
        Ok(state)
    }

    /// Checks the version, the tokens file and every served repository.
    pub async fn readiness(&self, repositories: &[RepositoryName]) -> ForgejoReadiness {
        let server = self.server_version().await;
        let job_api = server
            .as_ref()
            .ok()
            .and_then(|server| server.job_api().ok());
        let registration_tokens = self.registration_tokens().await.map(|tokens| tokens.len());
        let mut findings = Vec::with_capacity(repositories.len());
        for repository in repositories {
            let owner_search = match job_api {
                Some(job_api) => job_api.probe(self, repository).await,
                None => None,
            };
            findings.push(RepositoryReadiness {
                repository: repository.clone(),
                readable: self.ensure_repository_readable(repository).await,
                owner_search,
            });
        }
        ForgejoReadiness {
            server,
            registration_tokens,
            repositories: findings,
        }
    }
}

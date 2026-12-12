use flanforge_identifiers::RepositoryName;
use reqwest::StatusCode;

use super::{
    JobBinding, JobDiagnosis, JobPoll,
    diagnosis::{diagnose_jobs, is_dependent_job_finished},
    select::select_job_handle,
};
use crate::{
    ForgejoClient, ForgejoError,
    models::{ActionRunJob, ForgejoList, LISTING_BYTES, bounded_json, ensure_success},
};

/// How this server lists jobs: the one version seam, chosen by detection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JobApi {
    /// Forgejo 15: the owner-only label search over the repository's queued jobs.
    OwnerSearch,
    /// Forgejo 16 and newer: the reader-level listing of one run's jobs.
    RunJobs,
}

/// A label no job carries, so the readiness probe lists nothing.
const PROBE_LABEL: &str = "flanforged-readiness-probe";

impl JobApi {
    /// Binds the allocation's job, or says why nothing binds yet.
    pub(super) async fn poll(
        self,
        client: &ForgejoClient,
        repository: &RepositoryName,
        binding: &JobBinding<'_>,
    ) -> Result<JobPoll, ForgejoError> {
        match self {
            Self::OwnerSearch => {
                let labelled = owner_search(client, repository, Some(binding.label)).await?;
                if let Some(bound) = select_job_handle(labelled, binding)? {
                    return Ok(JobPoll::Bound(bound));
                }
                // The unlabelled re-read only explains the wait, so its failure is not fatal.
                let diagnosis = match owner_search(client, repository, None).await {
                    Ok(jobs) => diagnose_jobs(jobs, binding),
                    Err(error) => {
                        tracing::debug!(%repository, %error, "cannot re-read Forgejo jobs to explain the wait");
                        JobDiagnosis::Pending
                    }
                };
                Ok(JobPoll::Waiting(diagnosis))
            }
            Self::RunJobs => {
                let jobs = run_jobs(client, repository, binding.run_id).await?;
                if is_dependent_job_finished(&jobs, binding) {
                    return Ok(JobPoll::Waiting(JobDiagnosis::Finished));
                }
                // The same candidates the owner search hands selection, from one request.
                let queued: Vec<ActionRunJob> = jobs.into_iter().filter(is_queued).collect();
                let labelled = queued
                    .iter()
                    .filter(|job| is_covered(&job.runs_on, binding.label))
                    .cloned()
                    .collect();
                if let Some(bound) = select_job_handle(labelled, binding)? {
                    return Ok(JobPoll::Bound(bound));
                }
                Ok(JobPoll::Waiting(diagnose_jobs(queued, binding)))
            }
        }
    }

    /// Lists the jobs that report the bound job's status.
    pub(super) async fn observe(
        self,
        client: &ForgejoClient,
        repository: &RepositoryName,
        binding: &JobBinding<'_>,
    ) -> Result<Vec<ActionRunJob>, ForgejoError> {
        match self {
            Self::OwnerSearch => owner_search(client, repository, Some(binding.label)).await,
            Self::RunJobs => run_jobs(client, repository, binding.run_id).await,
        }
    }

    /// Whether the token's account may use the owner search, which only
    /// Forgejo 15 needs.
    pub(super) async fn probe(
        self,
        client: &ForgejoClient,
        repository: &RepositoryName,
    ) -> Option<Result<(), ForgejoError>> {
        match self {
            Self::OwnerSearch => Some(
                owner_search(client, repository, Some(PROBE_LABEL))
                    .await
                    .map(drop),
            ),
            Self::RunJobs => None,
        }
    }
}

/// The owner search lists waiting and running jobs whose whole `runs_on` the
/// query labels cover; without a label it lists every such job.
async fn owner_search(
    client: &ForgejoClient,
    repository: &RepositoryName,
    label: Option<&str>,
) -> Result<Vec<ActionRunJob>, ForgejoError> {
    let mut url = client.repository_url(repository, ["actions", "runners", "jobs"])?;
    if let Some(label) = label {
        url.query_pairs_mut().append_pair("labels", label);
    }
    let response = client.get(url).await?;
    if response.status() == StatusCode::FORBIDDEN {
        tracing::warn!(%repository, "{}", ForgejoError::OwnerRequired);
        return Err(ForgejoError::OwnerRequired);
    }
    listing(response).await
}

/// Every job of one run in every status. A 404 is a repository the account
/// cannot see, or a run that is gone; one repository read tells them apart.
async fn run_jobs(
    client: &ForgejoClient,
    repository: &RepositoryName,
    run_id: u64,
) -> Result<Vec<ActionRunJob>, ForgejoError> {
    let run_id = run_id.to_string();
    let url = client.repository_url(repository, ["actions", "runs", &run_id, "jobs"])?;
    let response = client.get(url).await?;
    match response.status() {
        StatusCode::FORBIDDEN => {
            tracing::warn!(%repository, "{}", ForgejoError::ReadDenied);
            Err(ForgejoError::ReadDenied)
        }
        StatusCode::NOT_FOUND => {
            client.ensure_repository_readable(repository).await?;
            tracing::debug!(%repository, run_id, "Forgejo has no such run");
            Err(ForgejoError::Absent)
        }
        _ => listing(response).await,
    }
}

async fn listing(response: reqwest::Response) -> Result<Vec<ActionRunJob>, ForgejoError> {
    let jobs: ForgejoList<ActionRunJob> =
        bounded_json(ensure_success(response)?, LISTING_BYTES).await?;
    Ok(jobs.into_inner())
}

impl ForgejoClient {
    /// Reads the repository, so a hidden one is `ReadDenied` rather than absent.
    pub(super) async fn ensure_repository_readable(
        &self,
        repository: &RepositoryName,
    ) -> Result<(), ForgejoError> {
        let url = self.repository_url(repository, std::iter::empty::<&str>())?;
        let response = self.get(url).await?;
        if matches!(
            response.status(),
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
        ) {
            tracing::warn!(%repository, "{}", ForgejoError::ReadDenied);
            return Err(ForgejoError::ReadDenied);
        }
        ensure_success(response).map(drop)
    }
}

/// The owner search's status filter (`shared/runners.go` at v15.0.6).
fn is_queued(job: &ActionRunJob) -> bool {
    matches!(job.status.as_str(), "waiting" | "running")
}

/// Forgejo's `ItRunsOn`: every `runs_on` entry is among the query labels.
fn is_covered(runs_on: &[String], label: &str) -> bool {
    !runs_on.is_empty() && runs_on.iter().all(|entry| entry == label)
}

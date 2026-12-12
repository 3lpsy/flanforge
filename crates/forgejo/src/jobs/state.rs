use flanforge_core::first_field_error;
use validator::Validate;

use super::BoundJob;
use crate::{ForgejoError, models::ActionRunJob};

/// What a listing says about the bound job. Only the handle the daemon chose
/// and the per-allocation label let a runner take it, so `Running` is ours.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JobState {
    Waiting,
    Running,
    /// The job ended, was re-run under a new handle, or left the listing.
    /// `picked` says a runner took it first, which only Forgejo 16 and newer show.
    Finished {
        picked: bool,
    },
}

/// A status no runner will ever pick the job up from again.
pub(super) fn is_finished_status(status: &str) -> bool {
    matches!(status, "success" | "failure" | "cancelled" | "skipped")
}

/// Maps a listing that answered to the bound job's state.
pub(super) fn job_state(jobs: &[ActionRunJob], bound: &BoundJob) -> Result<JobState, ForgejoError> {
    let mut matching = jobs.iter().filter(|job| job.id == bound.id);
    let Some(job) = matching.next() else {
        return Ok(JobState::Finished { picked: false });
    };
    if matching.next().is_some() {
        tracing::warn!(
            job_id = bound.id,
            "Forgejo listed the bound job more than once"
        );
        return Err(ForgejoError::Malformed);
    }
    if let Err(errors) = job.validate() {
        let (field, code) = first_field_error(&errors);
        tracing::warn!(
            job_id = bound.id,
            field,
            code,
            "Forgejo bound job failed structural validation"
        );
        return Err(ForgejoError::Malformed);
    }
    if job.handle != bound.handle {
        tracing::debug!(
            job_id = bound.id,
            "Forgejo bound job was re-run under a new handle"
        );
        return Ok(JobState::Finished { picked: false });
    }
    match job.status.as_str() {
        "waiting" | "blocked" => Ok(JobState::Waiting),
        "running" => Ok(JobState::Running),
        status if is_finished_status(status) => Ok(JobState::Finished {
            picked: job.task_id > 0,
        }),
        status => {
            tracing::warn!(
                job_id = bound.id,
                status,
                "Forgejo bound job has an unknown status"
            );
            Err(ForgejoError::Malformed)
        }
    }
}

use super::JobDiagnosis;

/// The signed identity a listed job must carry before it can be bound.
///
/// `run_id` comes from the allocation request, which `ensure_authorized` has
/// already pinned to the OIDC `run_id` claim. The job's own `attempt` is not
/// part of the binding: it is a per-row counter on a different row from the
/// allocator's signed one, so the two diverge after any single-job re-run
/// (CORE-322).
#[derive(Clone, Copy, Debug)]
pub struct JobBinding<'a> {
    pub label: &'a str,
    pub job_name: &'a str,
    pub run_id: u64,
}

/// The one job bound to an allocation. Its handle selects the job for
/// `one-job`, so `Debug` prints only the row id.
#[derive(Clone, Eq, PartialEq)]
pub struct BoundJob {
    pub id: i64,
    pub handle: String,
}

impl std::fmt::Debug for BoundJob {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BoundJob")
            .field("id", &self.id)
            .field("handle", &"[REDACTED]")
            .finish()
    }
}

/// One poll for the allocation's job: bound, or why it is still waiting.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JobPoll {
    Bound(BoundJob),
    Waiting(JobDiagnosis),
}

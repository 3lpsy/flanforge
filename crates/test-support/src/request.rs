use flanforge_core::{AllocationRequest, ForgejoClaims};
use flanforge_identifiers::RepositoryName;

use crate::profile_name;

#[must_use]
pub fn request() -> AllocationRequest {
    AllocationRequest {
        job_name: None,
        profile: profile_name(),
        repository: RepositoryName::new("owner/project")
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
        run_id: 42,
        run_attempt: 1,
    }
}

#[must_use]
pub fn claims() -> ForgejoClaims {
    ForgejoClaims {
        actor: "developer".into(),
        aud: "flanforged".into(),
        event_name: "push".into(),
        exp: 4_000_000_000,
        iat: 3_999_999_000,
        iss: "https://git.example/api/actions".into(),
        nbf: 3_999_999_000,
        git_ref: "refs/heads/main".into(),
        ref_protected: "true".into(),
        ref_type: "branch".into(),
        repository: "owner/project".into(),
        repository_id: None,
        repository_owner: "owner".into(),
        repository_owner_id: None,
        run_attempt: "1".into(),
        run_id: "42".into(),
        run_number: "7".into(),
        sha: "0123456789012345678901234567890123456789".into(),
        sub: "repo:owner/project:ref:refs/heads/main".into(),
        workflow: "apple.yml".into(),
        workflow_ref: "owner/project/.forgejo/workflows/apple.yml@refs/heads/main".into(),
    }
}

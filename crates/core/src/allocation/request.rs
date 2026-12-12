use serde::{Deserialize, Serialize};
use validator::Validate;

use flanforge_identifiers::{ProfileName, RepositoryName};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct AllocationRequest {
    #[validate(nested)]
    pub profile: ProfileName,
    #[validate(nested)]
    pub repository: RepositoryName,
    #[validate(range(min = 1))]
    pub run_id: u64,
    #[validate(range(min = 1))]
    pub run_attempt: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[validate(length(min = 1, max = 128))]
    #[validate(custom(function = "validate_job_name"))]
    pub job_name: Option<String>,
}

impl AllocationRequest {
    #[must_use]
    pub fn is_same_attempt(&self, other: &Self, default_job_name: &str) -> bool {
        self.repository == other.repository
            && self.run_id == other.run_id
            && self.run_attempt == other.run_attempt
            && self.profile == other.profile
            && self.job_name.as_deref().unwrap_or(default_job_name)
                == other.job_name.as_deref().unwrap_or(default_job_name)
    }
}

fn validate_job_name(value: &str) -> Result<(), validator::ValidationError> {
    if value
        .bytes()
        .any(|byte| byte.is_ascii_control() || matches!(byte, b'*' | b'?'))
    {
        Err(validator::ValidationError::new("job_name"))
    } else {
        Ok(())
    }
}

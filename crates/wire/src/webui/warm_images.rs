use serde::{Deserialize, Serialize};

use super::WarmImageView;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WarmImageReapMode {
    Oldest,
    All,
}

#[derive(Clone, Debug, Deserialize, Serialize, validator::Validate)]
#[serde(deny_unknown_fields)]
pub struct WarmImageReapRequest {
    pub mode: WarmImageReapMode,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct WarmImageReapResult {
    pub images: Vec<WarmImageView>,
    pub retired: Vec<WarmImageRetiredView>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WarmImageRetiredView {
    pub profile: String,
    pub generation: u64,
    pub age_seconds: u64,
    pub is_deleted: bool,
    pub reason: String,
}

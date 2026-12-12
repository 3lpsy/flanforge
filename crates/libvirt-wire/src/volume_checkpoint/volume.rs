use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CheckpointOwner {
    Allocation { allocation_id: Uuid },
    Import { import_id: Uuid },
    Warm { profile: String, capture_id: Uuid },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointVolumeRole {
    Overlay,
    Seed,
    Base,
    Warm,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckpointVolume {
    pub(super) role: CheckpointVolumeRole,
    pub(super) name: String,
    pub(super) key: String,
}

impl CheckpointVolume {
    #[must_use]
    pub const fn role(&self) -> CheckpointVolumeRole {
        self.role
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }
}

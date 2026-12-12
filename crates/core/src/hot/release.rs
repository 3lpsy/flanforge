use serde::{Deserialize, Serialize};

use super::HotDrainReason;

/// What became of a hot allocation's machine once its job ended, recorded on
/// the allocation so its caller can tell a kept guest from a torn-down one.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum HotRelease {
    /// The machine passed its recycle gate and is idle in its lane.
    Kept,
    /// The machine was destroyed instead, for the reason its record would carry.
    TornDown { reason: HotDrainReason },
}

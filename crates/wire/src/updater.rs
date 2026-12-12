use serde::{Deserialize, Serialize};

/// `POST /v1/host/updates/check`: select one exact release for this host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostUpdateCheck {
    pub version: String,
    #[serde(default)]
    pub allow_downgrade: bool,
}

/// `POST /v1/host/updates/install`: install the release a check selected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostUpdateInstall {
    pub release_id: String,
}

/// The running version, the last check's selection and the last install's journal.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostUpdateStatus {
    pub enabled: bool,
    pub current_version: String,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_id: Option<String>,
    #[serde(default)]
    pub blocked: Vec<String>,
    #[serde(default)]
    pub in_progress: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_update: Option<HostUpdateJournal>,
}

/// `phase` is `downloading`, `preparing`, `replaced`, `complete` or `failed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostUpdateJournal {
    pub version: String,
    pub phase: String,
    pub message: String,
}

/// The install answer, sent just before the daemon drains and restarts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostUpdateAccepted {
    pub status: String,
    pub version: String,
}

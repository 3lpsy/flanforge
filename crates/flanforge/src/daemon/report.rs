use std::path::Path;

use flanforge_config::{Change, ManagedConfig, ManagedConfigError, Plan};

/// What one pass found, as the log shows it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Outcome {
    digest: String,
    lines: Vec<String>,
    profiles: usize,
    settings: usize,
}

impl Outcome {
    pub(super) fn of(source: &ManagedConfig, plan: &Plan) -> Self {
        Self {
            digest: source.digest().to_owned(),
            lines: plan.changes().iter().flat_map(Change::lines).collect(),
            profiles: plan.owned_after().profiles.len(),
            settings: plan.owned_after().settings.len(),
        }
    }
}

/// One reconcile pass's result, kept so it can be logged again.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Report {
    /// Plan mode: what `managed` would change, and why it would refuse.
    Planned {
        outcome: Outcome,
        refusal: Option<String>,
    },
    Applied(Outcome),
    /// Managed mode with nothing to write.
    InForce(Outcome),
    /// The managed config was unusable; the live file stands as it was.
    Refused {
        path: String,
        error: String,
    },
}

impl Report {
    pub(super) fn planned(source: &ManagedConfig, plan: &Plan) -> Self {
        Self::Planned {
            outcome: Outcome::of(source, plan),
            refusal: plan.refusal().map(str::to_owned),
        }
    }

    pub(super) fn refused(managed: &Path, error: &ManagedConfigError) -> Self {
        Self::Refused {
            path: managed.display().to_string(),
            error: error.to_string(),
        }
    }

    pub(super) fn log(&self) {
        match self {
            Self::Planned { outcome, refusal } => log_plan(outcome, refusal.as_deref()),
            Self::Applied(outcome) => {
                let digest = outcome.digest.as_str();
                for line in &outcome.lines {
                    tracing::info!(digest, "managed config applied: {line}");
                }
                tracing::info!(
                    digest,
                    profiles = outcome.profiles,
                    settings = outcome.settings,
                    "managed config applied"
                );
            }
            Self::InForce(outcome) => tracing::info!(
                digest = outcome.digest.as_str(),
                profiles = outcome.profiles,
                settings = outcome.settings,
                "managed config is in force"
            ),
            Self::Refused { path, error } => tracing::error!(
                path = %path,
                error = %error,
                "managed config not applied; the last good configuration stays in force"
            ),
        }
    }
}

fn log_plan(outcome: &Outcome, refusal: Option<&str>) {
    let digest = outcome.digest.as_str();
    for line in &outcome.lines {
        tracing::warn!(digest, "managed config plan: would change {line}");
    }
    if let Some(refusal) = refusal {
        tracing::error!(
            digest,
            refusal,
            "managed config plan: managed mode would refuse this and change nothing"
        );
    }
    tracing::warn!(
        digest,
        changes = outcome.lines.len(),
        profiles = outcome.profiles,
        settings = outcome.settings,
        "managed config plan: nothing applied; set [managed] mode = \"managed\" to take ownership"
    );
}

use std::{collections::BTreeSet, path::Path};

use flanforge_config::{
    LiveFile, ManagedConfig, ManagedConfigError, ManagedMode, Plan, apply_managed, plan_managed,
};
use flanforge_identifiers::ProfileName;

use super::report::{Outcome, Report};

/// Consecutive mid-swap reads, about a minute of polls, before one warning.
const CHANGING_WARN_AFTER: u32 = 12;

/// One read, plan and apply at a time, logging each distinct outcome once so
/// a broken source is loud without repeating every poll.
#[derive(Default)]
pub(super) struct Reconciler {
    latest: Option<Report>,
    changing: u32,
}

impl Reconciler {
    /// Returns the applied plan when the live file was written.
    pub(super) async fn pass(
        &mut self,
        live: &Path,
        managed: &Path,
        drained: &BTreeSet<ProfileName>,
        live_file: LiveFile,
    ) -> Result<Option<Plan>, ManagedConfigError> {
        let source = match ManagedConfig::read(managed).await {
            Ok(source) => source,
            // A ConfigMap swap in progress; the next poll reads the new generation.
            Err(ManagedConfigError::Changing) => {
                self.changing += 1;
                if self.changing == CHANGING_WARN_AFTER {
                    tracing::warn!(path = %managed.display(), "managed config keeps changing while it is read");
                }
                return Ok(None);
            }
            Err(error) => return Err(self.refuse(managed, error)),
        };
        self.changing = 0;
        if source.mode() == ManagedMode::Plan {
            let plan = plan_managed(live, &source, drained)
                .await
                .map_err(|error| self.refuse(managed, error))?;
            self.record(Report::planned(&source, &plan));
            return Ok(None);
        }
        let plan = apply_managed(live, &source, drained, live_file)
            .await
            .map_err(|error| self.refuse(managed, error))?;
        let outcome = Outcome::of(&source, &plan);
        if plan.is_write_needed() {
            self.record(Report::Applied(outcome));
            return Ok(Some(plan));
        }
        self.record(Report::InForce(outcome));
        Ok(None)
    }

    /// Logs the latest pass again: the startup pass runs before `[logging]`
    /// applies, so its lines reach only the default output.
    pub(super) fn log_latest(&self) {
        if let Some(report) = &self.latest {
            report.log();
        }
    }

    fn record(&mut self, report: Report) {
        let is_logged = match &report {
            Report::Applied(_) => true,
            // The steady state of every poll: logged only when it ends a plan or a refusal.
            Report::InForce(_) => matches!(
                self.latest,
                Some(Report::Planned { .. } | Report::Refused { .. })
            ),
            Report::Planned { .. } | Report::Refused { .. } => {
                self.latest.as_ref() != Some(&report)
            }
        };
        if is_logged {
            report.log();
        }
        self.latest = Some(report);
    }

    fn refuse(&mut self, managed: &Path, error: ManagedConfigError) -> ManagedConfigError {
        self.record(Report::refused(managed, &error));
        error
    }
}

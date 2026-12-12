use std::path::Path;

use anyhow::Result;
use flanforge_config::ConfigOverrides;
use flanforge_manager::SweepReport;
use reqwest::Method;
use serde::Serialize;

use flanforge_cli::ReaperCommand;

use super::client::OperatorClient;

/// What the sweep is allowed to do. Absent or false plans only.
#[derive(Debug, Serialize)]
pub(crate) struct ReapBody {
    pub(crate) delete: bool,
}

/// Runs one sweep against the running service.
///
/// # Errors
///
/// Returns an error when the configuration cannot be read, the service is
/// unreachable, or the sweep fails.
pub async fn run_reaper_command(
    path: &Path,
    command: ReaperCommand,
    overrides: &ConfigOverrides,
) -> Result<()> {
    let ReaperCommand::Run(arguments) = command;
    let client = OperatorClient::open(path, overrides).await?;
    let report: SweepReport = client
        .send(
            Method::POST,
            "/v1/operator/reap",
            Some(ReapBody {
                delete: arguments.delete,
            }),
        )
        .await?;
    print_report(&report, arguments.delete);
    Ok(())
}

fn print_report(report: &SweepReport, is_delete: bool) {
    if !is_delete {
        println!("dry run: nothing was deleted");
    }
    if let Some(reason) = report.inert_reason {
        println!("inert: {reason:?}; nothing on this host can be aged");
    }
    println!("planned: {}", report.planned.len());
    for candidate in &report.planned {
        println!(
            "  {} ({:?}, {:?}, {}s)",
            candidate.name, candidate.state, candidate.authorization, candidate.age_seconds
        );
    }
    if !report.deleted.is_empty() {
        println!("deleted: {}", report.deleted.join(", "));
    }
    if !report.skipped.is_empty() {
        println!("skipped: {}", report.skipped.join(", "));
    }
    // Only the populated case prints: a host with nothing unageable stays quiet.
    if !report.unaged.is_empty() {
        println!(
            "never collectable (no determinable age): {}",
            report.unaged.join(", ")
        );
    }
    for image in &report.retired_images {
        println!(
            "  warm generation {} of {} ({}s): {}{}",
            image.generation,
            image.profile,
            image.age_seconds,
            image.reason,
            if image.is_deleted { "" } else { " (retained)" }
        );
    }
    if !report.pruned_records.is_empty() {
        println!(
            "records dropped: {}",
            report
                .pruned_records
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
}

#[cfg(test)]
mod tests;

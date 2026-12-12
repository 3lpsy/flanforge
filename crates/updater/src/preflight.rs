use std::{path::Path, time::Duration};

use tokio::process::Command;

use super::UpdateError;

/// Runs the staged binary's `--version`; clap prints the crate name, so only the last word counts.
pub(crate) async fn ensure_version(path: &Path, version: &str) -> Result<(), UpdateError> {
    flanforge_trace_context::operation_result(
        flanforge_trace_context::Operation::HostVersionProbe,
        probe_version(path, version),
    )
    .await
}

async fn probe_version(path: &Path, version: &str) -> Result<(), UpdateError> {
    let output = tokio::time::timeout(
        Duration::from_secs(10),
        Command::new(path)
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| UpdateError::Upstream("the staged binary did not answer --version".into()))??;
    let text = String::from_utf8_lossy(&output.stdout);
    if output.status.success()
        && output.stdout.len() <= 1_024
        && text.split_whitespace().last() == Some(version)
    {
        Ok(())
    } else {
        Err(UpdateError::Upstream(
            "the staged binary does not report the signed version".into(),
        ))
    }
}

/// macOS keeps privacy grants only for code that meets the running binary's designated
/// requirement, so an update must meet it too. An ad-hoc signature names one exact build.
#[cfg(target_os = "macos")]
pub(crate) async fn ensure_signature(
    running: &Path,
    staged: Option<&Path>,
) -> Result<(), UpdateError> {
    const CODESIGN: &str = "/usr/bin/codesign";
    let codesign = |job| {
        flanforge_trace_context::Unit::new(flanforge_trace_context::Operation::HostCodesign)
            .with_job(job)
    };
    let output = codesign("requirement")
        .run_result(
            Command::new(CODESIGN)
                .args(["-d", "-r-"])
                .arg(running)
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await?;
    let text = [output.stdout, output.stderr].concat();
    let requirement = String::from_utf8_lossy(&text)
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("designated => ")
                .map(str::to_owned)
        })
        .filter(|requirement| !requirement.contains("cdhash"))
        .ok_or_else(|| {
            super::error::conflict(
                "the running daemon carries no stable code signature; update it by hand",
            )
        })?;
    let Some(staged) = staged else {
        return Ok(());
    };
    let status = codesign("verify")
        .run_result(
            Command::new(CODESIGN)
                .args(["--verify", "--strict", "-R"])
                .arg(format!("={requirement}"))
                .arg(staged)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true)
                .status(),
        )
        .await?;
    if status.success() {
        Ok(())
    } else {
        Err(UpdateError::Upstream(
            "the staged binary does not meet the running daemon's code signature requirement"
                .into(),
        ))
    }
}

#[cfg(not(target_os = "macos"))]
#[allow(clippy::unused_async)]
pub(crate) async fn ensure_signature(
    _running: &Path,
    _staged: Option<&Path>,
) -> Result<(), UpdateError> {
    Ok(())
}

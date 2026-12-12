use anyhow::{Result, bail};

use crate::constants::NOT_LOADED_EXIT_CODE;

/// Split from the launchctl call so the stale-code rule is testable.
pub(crate) fn ensure_started(report: &str, previous_exit: Option<i32>) -> Result<()> {
    let exit = last_exit_code(report).filter(|code| *code != 0);
    if !report.contains("state = running") {
        if let Some(code) = exit {
            bail!(
                "service started but exited with status {code}; inspect `flanforged daemon logs`"
            );
        }
        bail!("service did not reach the running state; inspect `flanforged daemon logs`");
    }
    // Running. A code that changed across the start means it died and launchd
    // brought it back; an unchanged one describes a run that already ended --
    // under KeepAlive that is every ordinary restart, including a stop during a
    // job, which exits non-zero by design.
    if let Some(code) = exit
        && exit != previous_exit
    {
        bail!(
            "service restarted after exiting with status {code}; inspect `flanforged daemon logs`"
        );
    }
    Ok(())
}

pub(crate) fn is_not_loaded_exit(code: Option<i32>) -> bool {
    code == Some(NOT_LOADED_EXIT_CODE)
}

pub(crate) fn last_exit_code(report: &str) -> Option<i32> {
    report
        .lines()
        .filter_map(|line| line.split_once("last exit code = "))
        .find_map(|(_, value)| value.trim().parse().ok())
}

pub(crate) fn report_field<'a>(report: &'a str, key: &str) -> Option<&'a str> {
    report
        .lines()
        .find_map(|line| line.trim().strip_prefix(key))
        .map(str::trim)
}

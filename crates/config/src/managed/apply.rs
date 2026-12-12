use std::{collections::BTreeSet, path::Path};

use flanforge_identifiers::ProfileName;

use super::{
    ManagedConfig, ManagedConfigError, ManagedMode,
    compose::compose,
    plan::{Plan, plan},
};
use crate::{ConfigDocument, ConfigWriteLock};

/// Whether a missing live file may be created: only at startup, so a file
/// lost at runtime never becomes a managed-only file without the web UI's
/// profiles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveFile {
    MayCreate,
    MustExist,
}

/// Plans against the live file on disk without writing, and records whether
/// `managed` mode could apply the result: plan mode's whole job.
///
/// # Errors
/// Returns an error when the live file is missing or unreadable, or the plan fails.
pub async fn plan_managed(
    live_path: &Path,
    managed: &ManagedConfig,
    drained: &BTreeSet<ProfileName>,
) -> Result<Plan, ManagedConfigError> {
    if !is_present(live_path).await {
        return Err(ManagedConfigError::MissingLive);
    }
    let document = ConfigDocument::open(live_path).await?;
    let mut plan = plan(&live_table(&document), managed, drained)?;
    if plan.is_write_needed() {
        let formatted = compose(&document, managed, &plan)?;
        if let Err(error) = ConfigDocument::check_managed(&formatted) {
            plan.refuse(error.to_string());
        }
    }
    Ok(plan)
}

/// Reconciles: plans without the lock, so an idle pass never contends with a
/// web UI edit, then re-plans against the locked bytes and makes one
/// validated atomic write of the whole result, or none.
///
/// # Errors
/// Returns an error for plan mode, a missing or unreadable file, or a result
/// that does not validate; the live file is then untouched.
pub async fn apply_managed(
    live_path: &Path,
    managed: &ManagedConfig,
    drained: &BTreeSet<ProfileName>,
    live: LiveFile,
) -> Result<Plan, ManagedConfigError> {
    if managed.mode() != ManagedMode::Managed {
        return Err(ManagedConfigError::Mode);
    }
    if is_present(live_path).await {
        let document = ConfigDocument::open(live_path).await?;
        let plan = plan(&live_table(&document), managed, drained)?;
        if !plan.is_write_needed() {
            return Ok(plan);
        }
    }
    let _lock = ConfigWriteLock::acquire(live_path).await?;
    let mut document = if is_present(live_path).await {
        ConfigDocument::open(live_path).await?
    } else if live == LiveFile::MayCreate {
        ConfigDocument::absent(live_path)
    } else {
        return Err(ManagedConfigError::MissingLive);
    };
    let plan = plan(&live_table(&document), managed, drained)?;
    if !plan.is_write_needed() {
        return Ok(plan);
    }
    let formatted = compose(&document, managed, &plan)?;
    document.save_managed(formatted).await?;
    Ok(plan)
}

async fn is_present(path: &Path) -> bool {
    tokio::fs::symlink_metadata(path).await.is_ok()
}

fn live_table(document: &ConfigDocument) -> toml::Table {
    document.raw().as_table().cloned().unwrap_or_default()
}

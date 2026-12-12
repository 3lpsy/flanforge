use std::{
    collections::HashSet,
    fs::File,
    path::Path,
    time::{Duration, SystemTime},
};

use uuid::Uuid;

use crate::RuntimeError;

use super::paths::CLEANUP_FILE;

/// How long a tombstone outlives the allocation that wrote it. The live set is
/// a snapshot, so this covers an allocation that finished while a sweep ran.
const RETENTION: Duration = Duration::from_secs(3_600);

/// Most directories one pass removes, so a backlog drains over several sweeps
/// rather than stalling one.
const MAX_PRUNED_PER_PASS: usize = 1_024;

/// Removes each allocation directory holding nothing but a tombstone older than
/// the retention, for an allocation `live` does not name.
///
/// A tombstone only answers a retried cleanup, and only a non-terminal record is
/// ever cleaned again. Returns how many directories went.
///
/// # Errors
/// Returns an error when the allocations directory cannot be listed.
pub(crate) fn prune(
    state_dir: &Path,
    live: &HashSet<Uuid>,
    now: SystemTime,
) -> Result<usize, RuntimeError> {
    let allocations = flanforge_paths::libvirt_state_paths(state_dir).allocations;
    let entries = match std::fs::read_dir(&allocations) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(RuntimeError::manifest(error)),
    };
    let finished_before = now.checked_sub(RETENTION).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut pruned = 0_usize;
    for entry in entries {
        if pruned == MAX_PRUNED_PER_PASS {
            break;
        }
        let entry = entry.map_err(RuntimeError::manifest)?;
        // Only the canonical spelling is a directory this crate wrote.
        let Some(allocation_id) = entry.file_name().to_str().and_then(|name| {
            Uuid::parse_str(name)
                .ok()
                .filter(|id| id.to_string() == name)
        }) else {
            continue;
        };
        let directory = entry.path();
        if live.contains(&allocation_id) || !is_tombstone_only(&directory, finished_before) {
            continue;
        }
        if std::fs::remove_file(directory.join(CLEANUP_FILE)).is_ok()
            && std::fs::remove_dir(&directory).is_ok()
        {
            pruned += 1;
        }
    }
    if pruned > 0 {
        File::open(&allocations)
            .and_then(|file| file.sync_all())
            .map_err(RuntimeError::manifest)?;
    }
    Ok(pruned)
}

/// A finished allocation's directory: one regular tombstone, written before
/// `finished_before`, and nothing else. Anything unreadable is kept.
fn is_tombstone_only(directory: &Path, finished_before: SystemTime) -> bool {
    if !std::fs::symlink_metadata(directory).is_ok_and(|metadata| metadata.file_type().is_dir()) {
        return false;
    }
    let Ok(mut names) = std::fs::read_dir(directory) else {
        return false;
    };
    let (Some(Ok(only)), None) = (names.next(), names.next()) else {
        return false;
    };
    only.file_name() == CLEANUP_FILE
        && std::fs::symlink_metadata(only.path()).is_ok_and(|metadata| {
            metadata.file_type().is_file()
                && metadata
                    .modified()
                    .is_ok_and(|modified| modified < finished_before)
        })
}

use std::path::{Path, PathBuf};

use flanforge_config_model::{Config, ImageReimport};
use flanforge_identifiers::VmName;
use flanforge_libvirt_wire::BaseImageManifest;
use flanforge_store::StateMutationLock;

use crate::{RuntimeError, context::backend, image::load_published, image::publication_path};

use super::run::import_base;

const MAX_MANIFEST_BYTES: u64 = 64 * 1_024;
/// The configured directory plus one level of versioned subdirectories.
const MAX_SCAN_DEPTH: usize = 2;

/// Scans `runtime.backend.image_import_dir` and imports every
/// `<name>.qcow2` + `<name>.manifest.json` pair not yet published. Runs at
/// startup under the daemon's own mutation lock, before the listener binds.
///
/// Every failure is a warning, never a refusal to start: a bad drop in the
/// import directory must not take the allocation service down with it.
///
/// # Errors
///
/// Says that the scan or some import failed, for the trace; each was already logged.
pub async fn auto_import_bases(
    config: &Config,
    lock: &StateMutationLock,
) -> Result<(), &'static str> {
    let backend = match backend(config) {
        Ok(backend) => backend,
        Err(error) => {
            tracing::warn!(%error, "image auto-import skipped by configuration");
            return Ok(());
        }
    };
    let Some(import_dir) = backend.image_import_dir.clone() else {
        tracing::debug!("no image import directory configured");
        return Ok(());
    };
    let candidates = match collect_candidates(&import_dir, MAX_SCAN_DEPTH) {
        Ok(candidates) => candidates,
        Err(error) => {
            tracing::warn!(directory = %import_dir.display(), %error, "cannot scan the image import directory");
            return Err("cannot scan the image import directory");
        }
    };
    tracing::info!(directory = %import_dir.display(), candidates = candidates.len(), "image import scan");
    // Every candidate is tried; one that fails does not hold back the rest.
    let mut outcome = Ok(());
    for candidate in candidates {
        let imported = auto_import_one(
            config,
            lock,
            &backend.image_manifest_dir,
            backend.image_reimport,
            &candidate,
        )
        .await;
        outcome = outcome.and(imported);
    }
    outcome
}

#[derive(Debug)]
struct Candidate {
    name: VmName,
    image: PathBuf,
    manifest: PathBuf,
}

async fn auto_import_one(
    config: &Config,
    lock: &StateMutationLock,
    manifest_dir: &Path,
    reimport: ImageReimport,
    candidate: &Candidate,
) -> Result<(), &'static str> {
    let sha256 = match read_manifest_sha256(&candidate.manifest) {
        Ok(sha256) => sha256,
        Err(error) => {
            tracing::warn!(name = %candidate.name, %error, "skipping an unreadable import manifest");
            return Err("an import manifest is unreadable");
        }
    };
    let mut replace = false;
    if publication_path(manifest_dir, &candidate.name).exists() {
        match load_published(manifest_dir, &candidate.name) {
            Ok(existing) if existing.manifest().image_sha256() == sha256 => {
                tracing::info!(name = %candidate.name, "base already published; skipping");
                return Ok(());
            }
            Ok(existing) => match reimport {
                ImageReimport::Supersede => {
                    tracing::info!(
                        name = %candidate.name,
                        superseded_volume = existing.volume_name(),
                        "superseding the published base; the previous volume remains until removed"
                    );
                    replace = true;
                }
                ImageReimport::Refuse => {
                    tracing::warn!(
                        name = %candidate.name,
                        "a different base is already published under this name; \
                         set runtime.backend.image_reimport = \"supersede\" to replace it"
                    );
                    return Ok(());
                }
            },
            Err(error) => {
                tracing::warn!(name = %candidate.name, %error, "cannot read the existing publication; skipping");
                return Err("an existing publication is unreadable");
            }
        }
    }
    tracing::info!(name = %candidate.name, image = %candidate.image.display(), "auto-importing base image");
    match import_base(
        config,
        lock,
        &candidate.name,
        &candidate.image,
        Some(&candidate.manifest),
        replace,
    )
    .await
    {
        Ok(publication) => {
            tracing::info!(
                name = %candidate.name,
                volume = publication.volume_name(),
                "base image auto-imported"
            );
            Ok(())
        }
        Err(error) => {
            tracing::warn!(name = %candidate.name, %error, "base image auto-import failed");
            Err("a base image failed to import")
        }
    }
}

fn read_manifest_sha256(path: &Path) -> Result<String, RuntimeError> {
    let bytes = crate::file::read_bounded_regular(path, MAX_MANIFEST_BYTES, "import manifest")?;
    let manifest = BaseImageManifest::parse(&bytes).map_err(RuntimeError::manifest)?;
    Ok(manifest.image_sha256().to_owned())
}

/// Sorted for a deterministic import order across restarts.
fn collect_candidates(directory: &Path, depth: usize) -> std::io::Result<Vec<Candidate>> {
    let mut candidates = Vec::new();
    scan(directory, depth, &mut candidates)?;
    candidates.sort_by(|a, b| a.image.cmp(&b.image));
    Ok(candidates)
}

fn scan(directory: &Path, depth: usize, candidates: &mut Vec<Candidate>) -> std::io::Result<()> {
    if depth == 0 {
        return Ok(());
    }
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            scan(&path, depth - 1, candidates)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(stem) = file_name.strip_suffix(".manifest.json") else {
            continue;
        };
        let image = path.with_file_name(format!("{stem}.qcow2"));
        if !image.is_file() {
            tracing::warn!(manifest = %path.display(), "import manifest has no sibling qcow2");
            continue;
        }
        match VmName::new(stem) {
            Ok(name) => candidates.push(Candidate {
                name,
                image,
                manifest: path,
            }),
            Err(error) => {
                tracing::warn!(manifest = %path.display(), %error, "import name is not a valid image name");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

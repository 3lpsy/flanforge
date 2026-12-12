//! The bounded request forge-ci hands a bundle or image harness, and the cases it may name.
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fs::File,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

/// Every case this harness knows; a request names a non-empty subset, each once.
pub const CASES: [&str; 4] = ["health", "ui", "rum-off", "layout"];
const LIMIT: u64 = 16 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub schema: u32,
    pub bundle_root: PathBuf,
    pub work_root: PathBuf,
    pub results_path: PathBuf,
    pub inventory: Vec<String>,
}

impl Request {
    pub fn read(path: &Path) -> Result<Self, String> {
        let file = open_nofollow(path).map_err(|e| format!("cannot open the request: {e}"))?;
        let info = file
            .metadata()
            .map_err(|e| format!("cannot inspect the request: {e}"))?;
        if !info.is_file() || info.len() > LIMIT {
            return Err("the request must be a regular file of at most 16 KiB".into());
        }
        let mut bytes = Vec::new();
        file.take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("cannot read the request: {e}"))?;
        let request: Self =
            serde_json::from_slice(&bytes).map_err(|e| format!("invalid request: {e}"))?;
        request.ensure_valid()?;
        Ok(request)
    }

    pub fn ensure_valid(&self) -> Result<(), String> {
        let unique: BTreeSet<_> = self.inventory.iter().map(String::as_str).collect();
        if self.schema != 1
            || self.inventory.is_empty()
            || unique.len() != self.inventory.len()
            || !unique.iter().all(|case| CASES.contains(case))
        {
            return Err("the inventory must name known cases, each once".into());
        }
        for path in [&self.bundle_root, &self.work_root, &self.results_path] {
            let normal = path
                .components()
                .all(|part| matches!(part, Component::RootDir | Component::Normal(_)));
            if !path.is_absolute() || !normal || path.as_os_str().len() > 4096 {
                return Err("request paths must be absolute and normalized".into());
            }
        }
        if self.bundle_root.starts_with(&self.work_root)
            || self.work_root.starts_with(&self.bundle_root)
        {
            return Err("the bundle and work roots must be disjoint".into());
        }
        if self.results_path.parent() != Some(self.work_root.as_path()) {
            return Err("the results file must sit in the work root".into());
        }
        let work = std::fs::symlink_metadata(&self.work_root)
            .map_err(|e| format!("cannot inspect the work root: {e}"))?;
        if !work.is_dir()
            || work.uid() != rustix::process::geteuid().as_raw()
            || work.mode() & 0o077 != 0
        {
            return Err("the work root must be a private directory this user owns".into());
        }
        Ok(())
    }

    /// The candidate: `bin/flanforged` in a bundle, `/usr/local/bin/flanforged` in an image.
    pub fn executable(&self) -> PathBuf {
        self.bundle_root.join("bin/flanforged")
    }
}

/// Opens a file for reading without following a final symlink.
fn open_nofollow(path: &Path) -> std::io::Result<File> {
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
        .open(path)
}

//! Finds the checked files and runs the external checkers on them, each failure as text.
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// Output kept per failing command; the head of a long log rarely names the failure.
const TAIL_BYTES: usize = 4096;

pub fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Regular files under the workspace-relative `directory` whose name ends with `suffix`, sorted.
pub fn files(directory: &str, suffix: &str) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    collect(&workspace().join(directory), suffix, &mut found)?;
    found.sort();
    Ok(found)
}

/// Extensionless regular files under `directory` whose first line is a bash shebang: the guest
/// programs a template installs, which no suffix match finds.
pub fn bash_programs(directory: &str) -> io::Result<Vec<PathBuf>> {
    let mut found = files(directory, "")?;
    found.retain(|path| path.extension().is_none() && is_bash_program(path));
    Ok(found)
}

fn is_bash_program(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|text| {
        matches!(
            text.lines().next(),
            Some("#!/bin/bash" | "#!/usr/bin/env bash")
        )
    })
}

fn collect(directory: &Path, suffix: &str, found: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            collect(&path, suffix, found)?;
        } else if kind.is_file() && path.to_string_lossy().ends_with(suffix) {
            found.push(path);
        }
    }
    Ok(())
}

/// Runs `program` with a private home and temporary directory and no checkpoint calls; returns
/// a failure description, or `None` when it exits 0.
pub fn run(program: &str, arguments: &[&Path], extra: &[&str]) -> Result<Option<String>, String> {
    // A short root keeps the sockets template tests bind under the 108-byte AF_UNIX limit.
    let scratch = tempfile::Builder::new()
        .prefix("ff")
        .tempdir_in("/tmp")
        .or_else(|_| tempfile::tempdir())
        .map_err(|e| format!("cannot create a temporary directory: {e}"))?;
    // forge-ci's analysis search path leaves out /usr/local/bin, where the image keeps Packer.
    let path = std::env::var("PATH").unwrap_or_default() + ":/usr/local/bin";
    let output = Command::new(program)
        .args(extra)
        .args(arguments)
        .current_dir(workspace())
        .env("PATH", path)
        .env("HOME", scratch.path())
        .env("TMPDIR", scratch.path())
        .env("CHECKPOINT_DISABLE", "1")
        .env("PACKER_CONFIG_DIR", scratch.path())
        .env("PACKER_CACHE_DIR", scratch.path())
        .env("PACKER_PLUGIN_PATH", scratch.path())
        .output()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    if output.status.success() {
        return Ok(None);
    }
    let mut log = output.stdout;
    log.extend_from_slice(&output.stderr);
    let tail = String::from_utf8_lossy(&log[log.len().saturating_sub(TAIL_BYTES)..]).into_owned();
    let shown: Vec<_> = arguments.iter().map(|path| relative(path)).collect();
    Ok(Some(format!(
        "{program} {} {}: {}\n{tail}",
        extra.join(" "),
        shown.join(" "),
        output.status
    )))
}

fn relative(path: &Path) -> String {
    let root = workspace();
    path.strip_prefix(&root)
        .unwrap_or(path)
        .display()
        .to_string()
}

//! The source tree the guard reads: every regular file a commit tracks. forge-ci gates see only
//! exported files; a working tree also holds build outputs and local state, which are skipped here.
use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

/// Untracked outputs and local state (see `.gitignore`), the paths forge-ci never exports, and the
/// guard's own pattern samples.
const SKIPPED: &[&str] = &[
    ".agents",
    ".claude",
    ".env",
    ".git",
    "AGENTS.md",
    "CLAUDE.md",
    "config.apple.toml",
    "config.libvirt.toml",
    "config.linux.toml",
    "config.mac.toml",
    "config.toml",
    "crates/rum-guard",
    "data",
    "design/.renders",
    "dist-preview",
    "target",
    "templates/libvirt/.env",
    "templates/libvirt/output",
    "templates/tart/.env",
    "webui/dist",
];
const SKIPPED_NAMES: &[&str] = &["node_modules", "__pycache__", ".DS_Store"];
const SKIPPED_SUFFIXES: &[&str] = &[".db", ".db-wal", ".db-shm", ".log"];

pub struct Tree {
    root: PathBuf,
    files: Vec<String>,
}

impl Tree {
    /// The workspace this crate belongs to.
    pub fn workspace() -> io::Result<Self> {
        Self::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
    }

    pub fn load(root: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let mut files = Vec::new();
        walk(&root, "", &mut files)?;
        files.sort();
        Ok(Self { root, files })
    }

    /// Relative, `/`-separated paths of every regular file.
    pub fn files(&self) -> &[String] {
        &self.files
    }

    pub fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        fs::read(self.root.join(path))
    }

    /// A file's text, or `None` for binary content (`git grep -I` skips it too).
    pub fn text(&self, path: &str) -> io::Result<Option<String>> {
        let bytes = self.read(path)?;
        if bytes.contains(&0) {
            return Ok(None);
        }
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    pub fn size(&self, path: &str) -> io::Result<u64> {
        Ok(fs::symlink_metadata(self.root.join(path))?.len())
    }
}

fn walk(root: &Path, prefix: &str, files: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(root.join(prefix))? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| io::Error::new(ErrorKind::InvalidData, "non-UTF-8 path"))?;
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if is_skipped(&path, &name) {
            continue;
        }
        // Links stay unread: a tracked link's content is only its target path.
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(root, &path, files)?;
        } else if kind.is_file() {
            files.push(path);
        }
    }
    Ok(())
}

fn is_skipped(path: &str, name: &str) -> bool {
    SKIPPED.contains(&path)
        || SKIPPED_NAMES.contains(&name)
        || SKIPPED_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
        || (!path.contains('/')
            && (name.starts_with("flanforged") || name.starts_with("forgejo-runner-")))
}

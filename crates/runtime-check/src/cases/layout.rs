//! The packaged image's filesystem contract: the account, its home and SSH directory, the state
//! default, the working directory and the tools the daemon's configured defaults name.
use crate::run::Context;
use std::{
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};

const OWNER: u32 = 1000;
const TOOLS: [&str; 4] = [
    "usr/bin/virsh",
    "usr/bin/ssh",
    "usr/bin/scp",
    "usr/bin/qemu-img",
];

/// In an image the bundle root is `<image>/usr/local`, so the image root is two levels up.
pub fn layout(context: &Context<'_>) -> Result<(), String> {
    let bundle = &context.request.bundle_root;
    let root = bundle
        .parent()
        .and_then(Path::parent)
        .filter(|_| bundle.ends_with("usr/local"))
        .ok_or("layout needs an image bundle root ending in /usr/local")?;
    let resolve = |path: &Path| {
        path.canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))
    };
    let cwd =
        std::env::current_dir().map_err(|e| format!("cannot read the working directory: {e}"))?;
    if resolve(&cwd)? != resolve(&root.join("home/flanforge"))? {
        return Err(format!(
            "the working directory is {}, not the image's /home/flanforge",
            cwd.display()
        ));
    }
    owned_directory(root, "home/flanforge", 0o022, None)?;
    owned_directory(root, "home/flanforge/.ssh", 0o077, Some(0o700))?;
    owned_directory(root, "var/lib/flanforge", 0o077, Some(0o700))?;
    for tool in TOOLS {
        let info =
            std::fs::symlink_metadata(root.join(tool)).map_err(|e| format!("/{tool}: {e}"))?;
        if !info.is_file() || info.permissions().mode() & 0o111 == 0 {
            return Err(format!("/{tool} is not an executable file"));
        }
    }
    let passwd = std::fs::read_to_string(root.join("etc/passwd"))
        .map_err(|e| format!("/etc/passwd: {e}"))?;
    let account = passwd
        .lines()
        .find(|line| line.starts_with("flanforge:"))
        .ok_or("/etc/passwd has no flanforge account")?;
    let fields: Vec<_> = account.split(':').collect();
    if (fields.get(2), fields.get(3), fields.get(5))
        != (Some(&"1000"), Some(&"1000"), Some(&"/home/flanforge"))
    {
        return Err(format!(
            "the flanforge account is not 1000:1000 at /home/flanforge: {account}"
        ));
    }
    Ok(())
}

/// A directory owned by 1000:1000 with none of `forbidden`'s mode bits, and exactly `mode`.
fn owned_directory(
    root: &Path,
    path: &str,
    forbidden: u32,
    mode: Option<u32>,
) -> Result<(), String> {
    let info = std::fs::symlink_metadata(root.join(path)).map_err(|e| format!("/{path}: {e}"))?;
    let bits = info.mode() & 0o7777;
    if !info.is_dir()
        || info.uid() != OWNER
        || info.gid() != OWNER
        || bits & forbidden != 0
        || mode.is_some_and(|mode| bits != mode)
    {
        return Err(format!(
            "/{path} must be a {OWNER}:{OWNER} directory, mode {bits:o} found"
        ));
    }
    Ok(())
}

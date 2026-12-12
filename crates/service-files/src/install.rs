use std::path::Path;

use anyhow::{Context, Result};

use crate::atomic_write;

/// Atomically installs the running executable at `destination`.
///
/// # Errors
/// Returns an error when the executable cannot be located, read, or published.
pub async fn install_current_binary(destination: &Path, mode: u32) -> Result<()> {
    let source = std::env::current_exe().context("cannot locate current executable")?;
    let bytes = tokio::fs::read(&source)
        .await
        .context("cannot read current executable")?;
    atomic_write(destination, &bytes, mode)
        .await
        .context("cannot install service binary")?;
    Ok(())
}

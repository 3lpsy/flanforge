use std::path::{Path, PathBuf};

/// Tart's own default library, relative to the service account's home.
const DEFAULT_LIBRARY_DIRECTORY: &str = ".tart";

/// The library the `tart` child will read, resolved the way Tart resolves it:
/// the configured path, else the inherited `TART_HOME`, else the service
/// account's `~/.tart`. Deriving rather than requiring is what lets the sweep
/// age a candidate without `runtime.backend.home` being set.
///
/// Kept free of the process environment so the order is directly testable.
/// None where nothing is left to derive from, and equally where `TART_HOME` is
/// set to something unusable: the child would still honour that value, so
/// falling through to `~/.tart` would name a library Tart is not reading.
pub(crate) fn library_home(
    configured: Option<&Path>,
    tart_home: Option<&Path>,
    service_home: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(configured) = configured {
        return Some(configured.to_path_buf());
    }
    if let Some(tart_home) = tart_home {
        return tart_home.is_absolute().then(|| tart_home.to_path_buf());
    }
    service_home.map(|home| home.join(DEFAULT_LIBRARY_DIRECTORY))
}

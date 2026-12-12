use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
pub(crate) static LOG_FILE: Mutex<Option<LogSink>> = Mutex::new(None);

/// Authoritative in both directions: a reload that drops `logging.path` must
/// stop the file trail, not leave the previous sink appending unattended.
pub(crate) fn ensure_log_file(log_path: Option<&Path>) -> Result<(), String> {
    let sink = match log_path {
        Some(path) => Some(
            LogSink::open(path)
                .map_err(|error| format!("cannot open log file {}: {error}", path.display()))?,
        ),
        None => None,
    };
    *LOG_FILE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = sink;
    Ok(())
}

pub(crate) struct LogSink {
    file: File,
    path: PathBuf,
    identity: Option<(u64, u64)>,
}

impl LogSink {
    fn open(path: &Path) -> io::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let mut options = fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path)?;
        Ok(Self {
            file,
            path: path.to_path_buf(),
            identity: file_identity(path),
        })
    }

    fn is_current(&self) -> bool {
        #[cfg(unix)]
        {
            self.identity.is_some() && file_identity(&self.path) == self.identity
        }
        #[cfg(not(unix))]
        {
            true
        }
    }

    /// Reopens the sink when the configured path no longer names the open file,
    /// so an external rotation cannot silently orphan the audit trail.
    fn ensure_current(&mut self) -> io::Result<()> {
        if self.is_current() {
            return Ok(());
        }
        *self = Self::open(&self.path)?;
        Ok(())
    }
}

#[cfg(unix)]
fn file_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::metadata(path).ok()?;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
const fn file_identity(_path: &Path) -> Option<(u64, u64)> {
    None
}

pub(crate) struct FileWriter;

impl Write for FileWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let mut guard = LOG_FILE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(sink) = guard.as_mut() {
            sink.ensure_current()?;
            sink.file.write_all(buffer)?;
        }
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut guard = LOG_FILE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(sink) = guard.as_mut() {
            sink.file.flush()?;
        }
        Ok(())
    }
}

/// Seconds since the Unix epoch, zero when the clock precedes it.
#[must_use]
pub fn unix_time() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimeError;

impl std::fmt::Display for TimeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("system clock is not after the Unix epoch")
    }
}

impl std::error::Error for TimeError {}

/// Returns nonzero seconds since the Unix epoch.
///
/// # Errors
/// Returns an error when the system clock is at or before the epoch.
pub fn try_unix_time() -> Result<u64, TimeError> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| TimeError)?
        .as_secs();
    (seconds != 0).then_some(seconds).ok_or(TimeError)
}

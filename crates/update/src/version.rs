use super::ReleaseError;

/// A stable `major.minor.patch` release version, ordered numerically.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u64, pub u64, pub u64);

impl Version {
    /// # Errors
    ///
    /// Returns `Invalid` unless the text is exactly `x.y.z` without leading zeros.
    pub fn parse(value: &str) -> Result<Self, ReleaseError> {
        let invalid =
            ReleaseError::Invalid("updates need an exact stable major.minor.patch version");
        let parts: Vec<&str> = value.split('.').collect();
        if value.len() > 64 || parts.len() != 3 {
            return Err(invalid);
        }
        let mut numbers = [0_u64; 3];
        for (number, part) in numbers.iter_mut().zip(&parts) {
            if part.is_empty()
                || !part.bytes().all(|b| b.is_ascii_digit())
                || (part.len() > 1 && part.starts_with('0'))
            {
                return Err(invalid);
            }
            *number = part.parse().map_err(|_| invalid.clone())?;
        }
        Ok(Self(numbers[0], numbers[1], numbers[2]))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// # Errors
///
/// Returns `Invalid` unless the text is an exact stable release version.
pub fn ensure_release_version(value: &str) -> Result<(), ReleaseError> {
    Version::parse(value).map(|_| ())
}

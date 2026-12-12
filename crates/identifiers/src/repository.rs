use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use validator::{Validate, ValidationErrors};

use super::names::{IdentifierError, invalid_identifier, is_name_byte};

#[derive(Clone, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RepositoryName(String);

impl RepositoryName {
    /// Creates a validated `owner/repository` identifier.
    ///
    /// # Errors
    ///
    /// Returns an error unless there are exactly two safe path segments.
    pub fn new(value: impl Into<String>) -> Result<Self, IdentifierError> {
        let value = value.into();
        if value.len() > 201 {
            return Err(IdentifierError::Repository);
        }
        let mut parts = value.split('/');
        let owner = parts.next().unwrap_or_default();
        let repository = parts.next().unwrap_or_default();
        if parts.next().is_some()
            || owner.is_empty()
            || repository.is_empty()
            || owner.len() > 100
            || repository.len() > 100
            || matches!(owner, "." | "..")
            || matches!(repository, "." | "..")
            || !owner
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            || !repository
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            || !owner.bytes().all(is_name_byte)
            || !repository.bytes().all(is_name_byte)
        {
            return Err(IdentifierError::Repository);
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn owner(&self) -> &str {
        self.0.split_once('/').map_or("", |(owner, _)| owner)
    }

    #[must_use]
    pub fn repository(&self) -> &str {
        self.0
            .split_once('/')
            .map_or("", |(_, repository)| repository)
    }
}

impl fmt::Debug for RepositoryName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("RepositoryName")
            .field(&self.0)
            .finish()
    }
}

impl fmt::Display for RepositoryName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for RepositoryName {
    type Err = IdentifierError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

impl Validate for RepositoryName {
    fn validate(&self) -> Result<(), ValidationErrors> {
        Self::new(self.0.clone())
            .map(|_| ())
            .map_err(|_| invalid_identifier())
    }
}

impl Serialize for RepositoryName {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for RepositoryName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(de::Error::custom)
    }
}

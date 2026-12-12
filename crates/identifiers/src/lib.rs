mod names;
mod repository;
mod suffix;

pub use names::{IdentifierError, ProfileName, RunnerLabel, VmName, VmPrefix};
pub use repository::RepositoryName;
pub use suffix::{PREVIOUS_SUFFIX, STAGING_SUFFIX};

#[cfg(test)]
mod tests;

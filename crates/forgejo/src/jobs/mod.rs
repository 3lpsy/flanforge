mod api;
mod binding;
mod detect;
mod diagnosis;
mod lookup;
mod select;
mod state;

pub use api::JobApi;
pub use binding::{BoundJob, JobBinding, JobPoll};
pub(crate) use detect::JobApiCache;
pub use detect::ServerVersion;
pub use diagnosis::JobDiagnosis;
pub use lookup::{ForgejoReadiness, RepositoryReadiness};
pub use state::JobState;

#[cfg(test)]
mod tests;

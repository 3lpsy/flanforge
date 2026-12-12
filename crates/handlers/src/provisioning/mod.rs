//! What the provisioning API does: declarative reads and idempotent writes
//! over the same stores the web UI edits. Actions land in the audit log as
//! the `provisioning` actor.

mod accounts;
mod daemon;
mod profiles;
mod registration;
mod settings;

pub use accounts::{delete as account_delete, list as account_list, put as account_put};
pub use daemon::get as daemon;
pub use profiles::{delete as profile_delete, get as profile_get, put as profile_put};
pub use registration::{
    delete as registration_token_delete, list as registration_tokens, put as registration_token_put,
};
pub use settings::update as settings_update;

/// The audit log's actor for every provisioning write.
pub const ACTOR: &str = "provisioning";

#[cfg(test)]
mod tests;

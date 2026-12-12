//! Axum glue for the provisioning API: the bearer token guard and the
//! `/v1/provisioning` route functions. Assembly lives in `flanforge-router`.

mod daemon;
mod guard;
mod resources;

pub use daemon::daemon;
pub use guard::{ProvisioningToken, ensure_provisioning_token};
pub use resources::{
    account_delete, account_put, accounts, profile_delete, profile_get, profile_put,
    registration_token_delete, registration_token_put, registration_tokens, settings_get,
    settings_patch,
};

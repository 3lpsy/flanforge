//! The daemon's self-update: select an exact signed release, stage and check it,
//! then drain and re-exec in place.

mod controller;
mod detach;
mod error;
mod fetch;
mod journal;
mod preflight;
mod restart;
mod selection;
mod target;
mod trial;

pub use controller::UpdateController;
pub use error::UpdateError;
pub use journal::{Journal, Phase, reconcile_at_start};
pub use restart::PendingInstall;
pub use trial::{confirm_trial, ensure_trial_start};

#[cfg(test)]
mod tests;

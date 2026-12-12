mod apply;
mod change;
mod compose;
mod error;
mod fragments;
mod guard;
mod plan;
mod read;
mod source;

pub use apply::{LiveFile, apply_managed, plan_managed};
pub use change::{Change, FieldChange};
pub use error::ManagedConfigError;
pub(crate) use guard::ensure_owned_unchanged;
pub use plan::Plan;
pub use source::{ManagedConfig, ManagedMode, managed_config_path};

#[cfg(test)]
mod tests;

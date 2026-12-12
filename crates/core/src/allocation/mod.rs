mod id;
mod model;
mod origin;
mod outcome;
mod request;
mod size;
mod sizing;
mod source;
mod state;

pub use id::AllocationId;
pub use model::Allocation;
pub use origin::AllocationOrigin;
pub use outcome::TerminalReason;
pub use request::AllocationRequest;
pub use size::GuestSize;
pub use sizing::{
    RequestOptions, SizeCeilingError, is_regeneration_workflow, resolve_mode, resolve_size,
};
pub use source::{AllocationMode, CloneKind, CloneSource, FallbackReason};
pub use state::{AllocationState, StateTransitionError};

#[cfg(test)]
mod tests;

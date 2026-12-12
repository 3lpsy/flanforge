mod lane;
mod record;
mod refusal;
mod release;
mod request;
mod state;

pub use lane::HotLane;
pub use record::HotGuest;
pub use refusal::HotRefusal;
pub use release::HotRelease;
pub use request::{HotCeilingError, HotRequest, resolve_hot_age};
pub use state::{HotDrainReason, HotState, HotTransitionError};

#[cfg(test)]
mod tests;

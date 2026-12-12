//! HTTP router composition for the `FlanForge` control plane.

mod allocations;
mod csp;
mod listener;
mod operator;
mod provisioning;
mod trace;
mod updates;
mod webui;

pub use allocations::build_router;
pub use listener::{BoundedListener, with_peer_info};
pub use operator::build_operator_router;
pub use provisioning::build_provisioning_router;
pub use trace::with_tracing;
pub use updates::build_update_router;
pub use webui::build_webui_router;

#[cfg(test)]
mod tests;

mod channel;
mod hot;
mod profile;
mod tailscale;

pub use channel::{GuestChannelKind, GuestConfig, GuestSshConfig};
pub use hot::{HotConfig, HotLanePolicy, SimulatorReset};
pub use profile::{FORK_EVENTS, NetworkMode, Profile};
pub use tailscale::TailscaleConfig;

pub(crate) use channel::GuestDocument;

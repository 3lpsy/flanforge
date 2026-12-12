mod control;
mod input;
mod marker;
mod paths;
mod reachability;
mod runner;
mod runner_log;
mod script;
mod session;
mod ssh;
mod tailscale;

pub use control::GuestControl;
pub use marker::{REGENERATION_SENTINEL, retention_marker_script};
pub use paths::{temporary_guest_paths, temporary_guest_patterns};
pub use runner::RunnerSpawn;
pub use runner_log::RunnerLog;
#[cfg(feature = "test-support")]
pub use script::runner_script_with_token_template;
pub use script::shell_quote;
pub use session::GuestSession;
pub(crate) use session::GuestTrust;
pub use ssh::SshChannel;
#[cfg(feature = "test-support")]
pub use ssh::ssh_process_for_test;

#[cfg(test)]
mod tests;

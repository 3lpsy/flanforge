//! Browser logging owns console output, the existing tracing error channel and the application panic hook.
mod console;
#[cfg(any(target_arch = "wasm32", test))]
mod errors;
#[cfg(target_arch = "wasm32")]
mod web;

pub use console::{ensure_panic_hook, init};
pub use tracing::{debug, error, info, trace, warn};

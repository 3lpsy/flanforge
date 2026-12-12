//! Two-phase tracing setup for the daemon.
//!
//! [`init`] installs stdout logging before configuration is available.
//! [`configure`] then applies the configured level and optionally attaches an
//! append-only plain-text file sink to the same subscriber.

mod file;
mod hub;
mod json;
mod level;
mod setup;
mod tee;

pub use hub::{LogHub, LogLine, log_hub};
pub use setup::{configure, init, set_json_format};

#[cfg(test)]
mod tests;

mod git_ref;
mod glob;
mod libvirt_uri;
mod text;
mod time;

pub use git_ref::{is_safe_git_ref, is_safe_git_ref_pattern};
pub use glob::is_glob_match;
pub use libvirt_uri::is_supported_libvirt_uri;
pub use text::bounded_text;
pub use time::{TimeError, try_unix_time, unix_time};

#[cfg(test)]
mod tests;

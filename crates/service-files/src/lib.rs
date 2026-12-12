mod install;
mod write;

pub use install::install_current_binary;
pub use write::atomic_write;

#[cfg(test)]
mod tests;

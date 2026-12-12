mod finish;
mod get;
mod profile_create;
mod profile_delete;
mod update;

pub(crate) use finish::{fault_from_edit, finish_edit, open_document};
pub use get::handle as get;
pub use profile_create::handle as profile_create;
pub use profile_delete::handle as profile_delete;
pub(crate) use profile_delete::remove as profile_remove_current;
pub(crate) use update::apply as update_current;
pub use update::handle as update;

#[cfg(test)]
mod tests;

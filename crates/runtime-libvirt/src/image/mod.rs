mod contract;
mod import_intent;
mod inspect;
mod publication;
mod staging;
mod verify;

pub(crate) use contract::GuestContract;
pub(crate) use import_intent::{ImportIntent, ImportJournal};
pub(crate) use inspect::inspect_qcow2;
#[cfg(test)]
pub(crate) use publication::publish_with_post_commit_failure;
pub(crate) use publication::{load_published, publication_path, publish, publish_replace};
pub(crate) use staging::{
    StagedImage, ensure_private_directory as ensure_staging_directory, stage,
};
pub(crate) use verify::{VerifiedImage, verify_image};

#[cfg(test)]
mod tests;

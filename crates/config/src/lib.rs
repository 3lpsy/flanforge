mod ambient;
mod decode;
mod deferred;
mod document;
mod edit;
mod edit_value;
mod error;
mod expand;
mod lock;
mod managed;
mod overlay;
mod overrides;
mod profile;
mod retired;
mod starter;
mod storage;

pub use ambient::ensure_no_ambient_service_overrides;
pub use document::{ConfigDocument, load_config, load_config_with_overrides};
pub use edit::{ConfigEditError, EditableDocument};
pub use edit_value::EditValue;
pub use error::ConfigLoadError;
pub use lock::ConfigWriteLock;
pub use managed::{
    Change, FieldChange, LiveFile, ManagedConfig, ManagedConfigError, ManagedMode, Plan,
    apply_managed, managed_config_path, plan_managed,
};
pub use overlay::{FieldKind, view_fields};
pub use overrides::ConfigOverrides;
pub use profile::{insert_profile, is_profile_declared, remove_profile_table};
pub use retired::retired_profile_field;
pub use starter::{LIBVIRT_STARTER_CONFIG, STARTER_CONFIG};
pub use storage::write_config_text;

#[cfg(test)]
pub(crate) use ambient::ensure_service_overrides_are_durable;
#[cfg(test)]
pub(crate) use decode::{
    canonicalize_runtime, decode_config, decode_config_with_overrides, is_legacy_runtime_document,
    resolve_home,
};
#[cfg(test)]
pub(crate) use expand::{expand_string, expand_value};
#[cfg(test)]
pub(crate) use storage::MAX_CONFIG_BYTES;

#[cfg(test)]
mod tests;

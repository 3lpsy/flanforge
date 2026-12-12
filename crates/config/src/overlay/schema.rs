#[cfg(test)]
use std::collections::BTreeSet;

use super::fields::{
    FIXED_FIELDS, LIBVIRT_BACKEND_FIELDS, PROFILE_FIELDS, PROFILE_HOT_FIELDS, TART_BACKEND_FIELDS,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldKind {
    Backend,
    Bool,
    Integer,
    Float,
    OptionalInteger,
    String,
    OptionalString,
    StringArray,
}

impl FieldKind {
    /// The name the web UI's schema view carries for this kind.
    #[must_use]
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Backend => "backend",
            Self::Bool => "bool",
            Self::Integer => "integer",
            Self::Float => "float",
            Self::OptionalInteger => "optional_integer",
            Self::String => "string",
            Self::OptionalString => "optional_string",
            Self::StringArray => "string_array",
        }
    }
}

pub(crate) fn field_kind(segments: &[&str]) -> Option<FieldKind> {
    if segments.len() == 4
        && segments[0] == "profiles"
        && !segments[1].is_empty()
        && segments[2] == "hot"
    {
        return PROFILE_HOT_FIELDS
            .iter()
            .find_map(|(field, kind)| (*field == segments[3]).then_some(*kind));
    }
    if segments.len() == 3 && segments[0] == "profiles" && !segments[1].is_empty() {
        return PROFILE_FIELDS
            .iter()
            .find_map(|(field, kind)| (*field == segments[2]).then_some(*kind));
    }
    let key = segments.join(".");
    FIXED_FIELDS
        .iter()
        .find_map(|(field, kind)| (*field == key).then_some(*kind))
}

/// Every supported key for the schema-driven web UI view: the fixed keys
/// narrowed to the active backend, then `profiles.*` patterns standing for
/// each profile and its optional hot table.
#[must_use]
pub fn view_fields(backend_kind: &str) -> Vec<(String, FieldKind)> {
    let backend_keys = if backend_kind == "libvirt" {
        LIBVIRT_BACKEND_FIELDS
    } else {
        TART_BACKEND_FIELDS
    };
    FIXED_FIELDS
        .iter()
        .filter(|(field, _)| {
            field
                .strip_prefix("runtime.backend.")
                .is_none_or(|key| backend_keys.contains(&key))
        })
        .map(|(field, kind)| ((*field).to_owned(), *kind))
        .chain(
            PROFILE_FIELDS
                .iter()
                .filter(|(field, _)| backend_kind == "libvirt" || *field != "nested_virtualization")
                .map(|(field, kind)| (format!("profiles.*.{field}"), *kind)),
        )
        .chain(
            PROFILE_HOT_FIELDS
                .iter()
                .map(|(field, kind)| (format!("profiles.*.hot.{field}"), *kind)),
        )
        .collect()
}

#[cfg(test)]
pub(crate) fn supported_field_patterns() -> BTreeSet<String> {
    FIXED_FIELDS
        .iter()
        .map(|(field, _)| (*field).to_owned())
        .chain(
            PROFILE_FIELDS
                .iter()
                .map(|(field, _)| format!("profiles.*.{field}")),
        )
        .chain(
            PROFILE_HOT_FIELDS
                .iter()
                .map(|(field, _)| format!("profiles.*.hot.{field}")),
        )
        .collect()
}

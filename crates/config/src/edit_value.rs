use toml_edit::{Item, TableLike};

use crate::{edit::ConfigEditError, overlay::FieldKind};

/// One typed change; the transport converts its JSON into this shape and the
/// overlay schema's `FieldKind` decides whether it fits the key.
#[derive(Clone, Debug, PartialEq)]
pub enum EditValue {
    Bool(bool),
    Integer(i64),
    String(String),
    Array(Vec<String>),
    /// Removes an optional key from the document.
    Clear,
}

pub(crate) fn ensure_shape(
    key: &str,
    kind: FieldKind,
    value: &EditValue,
) -> Result<(), ConfigEditError> {
    let is_valid = matches!(
        (kind, value),
        (FieldKind::Bool, EditValue::Bool(_))
            | (
                FieldKind::Integer | FieldKind::OptionalInteger,
                EditValue::Integer(_)
            )
            | (
                FieldKind::String | FieldKind::OptionalString | FieldKind::Backend,
                EditValue::String(_)
            )
            | (FieldKind::StringArray, EditValue::Array(_))
            | (
                FieldKind::OptionalInteger | FieldKind::OptionalString,
                EditValue::Clear
            )
    );
    if is_valid {
        Ok(())
    } else {
        Err(ConfigEditError::WrongShape {
            key: key.to_owned(),
        })
    }
}

pub(crate) fn apply_change(
    table: &mut dyn TableLike,
    segments: &[&str],
    value: &EditValue,
) -> Result<(), ()> {
    let (head, rest) = segments.split_first().ok_or(())?;
    if rest.is_empty() {
        if matches!(value, EditValue::Clear) {
            table.remove(head);
            return Ok(());
        }
        set_leaf(table, head, to_toml_value(value)?);
        return Ok(());
    }
    if table.get(head).is_none() {
        // An absent intermediate table is created implicit, so `[guest.ssh]`
        // renders as a dotted header rather than an inline blob.
        let mut created = toml_edit::Table::new();
        created.set_implicit(true);
        table.insert(head, Item::Table(created));
    }
    let child = table
        .get_mut(head)
        .and_then(Item::as_table_like_mut)
        .ok_or(())?;
    apply_change(child, rest, value)
}

/// Replaces in place, keeping the decoration the operator wrote around the
/// value; the same discipline `flanforged profile set` applies.
fn set_leaf(table: &mut dyn TableLike, key: &str, mut value: toml_edit::Value) {
    if let Some(existing) = table.get(key).and_then(Item::as_value) {
        *value.decor_mut() = existing.decor().clone();
    }
    if let Some(existing) = table.get_mut(key) {
        *existing = Item::Value(value);
    } else {
        table.insert(key, Item::Value(value));
    }
}

fn to_toml_value(value: &EditValue) -> Result<toml_edit::Value, ()> {
    Ok(match value {
        EditValue::Bool(value) => (*value).into(),
        EditValue::Integer(value) => (*value).into(),
        EditValue::String(value) => value.as_str().into(),
        EditValue::Array(values) => {
            let mut array = toml_edit::Array::new();
            for value in values {
                array.push(value.as_str());
            }
            toml_edit::Value::Array(array)
        }
        EditValue::Clear => return Err(()),
    })
}

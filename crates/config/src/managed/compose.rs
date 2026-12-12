use flanforge_config_model::ConfigOwned;
use toml_edit::{Array, DocumentMut, Item, Table, TableLike};

use super::{ManagedConfig, ManagedConfigError, change::Change, plan::Plan};
use crate::ConfigDocument;

/// The live document with the plan applied, ownership record included.
pub(super) fn compose(
    document: &ConfigDocument,
    managed: &ManagedConfig,
    plan: &Plan,
) -> Result<DocumentMut, ManagedConfigError> {
    let mut formatted = document.formatted().clone();
    for change in plan.changes() {
        apply_change(&mut formatted, managed, change)?;
    }
    write_ownership(&mut formatted, plan.owned_after());
    Ok(formatted)
}

fn apply_change(
    document: &mut DocumentMut,
    managed: &ManagedConfig,
    change: &Change,
) -> Result<(), ManagedConfigError> {
    let shape = |key: &str| ManagedConfigError::Shape {
        key: key.to_owned(),
    };
    match change {
        Change::Setting { key, .. } => {
            let value = managed.setting_value(key).ok_or_else(|| shape(key))?;
            let segments: Vec<&str> = key.split('.').collect();
            set_leaf(document.as_table_mut(), &segments, value).map_err(|()| shape(key))
        }
        Change::CreateProfile { name }
        | Change::AdoptProfile { name, .. }
        | Change::UpdateProfile { name, .. } => {
            let item = managed.profile_item(name).ok_or_else(|| shape(name))?;
            replace_profile(document, name, item).map_err(|()| shape("profiles"))
        }
        Change::RemoveProfile { name } => {
            crate::remove_profile_table(document, name);
            Ok(())
        }
        Change::ReleaseSetting { .. }
        | Change::RestoreProfile { .. }
        | Change::RetireProfile { .. } => Ok(()),
    }
}

/// Keeps the decoration the live file had around the value.
fn set_leaf(
    table: &mut dyn TableLike,
    segments: &[&str],
    mut value: toml_edit::Value,
) -> Result<(), ()> {
    let (head, rest) = segments.split_first().ok_or(())?;
    if rest.is_empty() {
        if let Some(existing) = table.get(head).and_then(Item::as_value) {
            *value.decor_mut() = existing.decor().clone();
        }
        put(table, head, Item::Value(value));
        return Ok(());
    }
    if table.get(head).is_none() {
        let mut created = Table::new();
        created.set_implicit(true);
        table.insert(head, Item::Table(created));
    }
    let child = table
        .get_mut(head)
        .and_then(Item::as_table_like_mut)
        .ok_or(())?;
    set_leaf(child, rest, value)
}

/// Swaps the managed table in whole, comments included: where the old one
/// stood, or after everything else for a new profile.
fn replace_profile(document: &mut DocumentMut, name: &str, mut item: Item) -> Result<(), ()> {
    let position = document
        .get("profiles")
        .and_then(Item::as_table_like)
        .and_then(|profiles| profiles.get(name))
        .and_then(Item::as_table)
        .and_then(Table::position)
        .unwrap_or_else(|| next_position(document));
    if document.get("profiles").is_none() {
        let mut profiles = Table::new();
        profiles.set_implicit(true);
        document.insert("profiles", Item::Table(profiles));
    }
    let profiles = document.get_mut("profiles").ok_or(())?;
    if profiles.is_inline_table() {
        item = match item {
            Item::Table(table) => table.into_inline_table().into(),
            other => other,
        };
    }
    place(&mut item, position);
    put(profiles.as_table_like_mut().ok_or(())?, name, item);
    Ok(())
}

/// Assigns in place when the key exists, so its own comments stay.
fn put(table: &mut dyn TableLike, key: &str, item: Item) {
    if let Some(existing) = table.get_mut(key) {
        *existing = item;
    } else {
        table.insert(key, item);
    }
}

/// A copied table keeps its source file's positions; these replace them, and
/// equal positions keep a subtable after its parent.
fn place(item: &mut Item, position: usize) {
    if let Some(table) = item.as_table_mut() {
        table.set_position(position);
        for (_, child) in table.iter_mut() {
            place(child, position);
        }
    }
}

fn next_position(document: &DocumentMut) -> usize {
    fn highest(item: &Item) -> usize {
        item.as_table().map_or(0, |table| {
            table
                .iter()
                .map(|(_, child)| highest(child))
                .fold(table.position().unwrap_or(0), usize::max)
        })
    }
    highest(document.as_item()) + 1
}

fn write_ownership(document: &mut DocumentMut, owned: &ConfigOwned) {
    if owned.is_empty() {
        document.remove("config_owned");
        return;
    }
    // One entry per line, so a diff of the live file reads item by item.
    let array = |items: Vec<String>| {
        let mut array: Array = items.into_iter().collect();
        if !array.is_empty() {
            for value in array.iter_mut() {
                value.decor_mut().set_prefix("\n    ");
            }
            array.set_trailing_comma(true);
            array.set_trailing("\n");
        }
        toml_edit::value(array)
    };
    let mut table = Table::new();
    table.decor_mut().set_prefix(
        "\n# Written by flanforged from the managed config: what it owns here. Do not edit.\n",
    );
    table.insert(
        "profiles",
        array(owned.profiles.iter().map(ToString::to_string).collect()),
    );
    table.insert("settings", array(owned.settings.iter().cloned().collect()));
    table.insert(
        "retiring",
        array(owned.retiring.iter().map(ToString::to_string).collect()),
    );
    let position = document
        .get("config_owned")
        .and_then(Item::as_table)
        .and_then(Table::position)
        .unwrap_or_else(|| next_position(document));
    table.set_position(position);
    put(document.as_table_mut(), "config_owned", Item::Table(table));
}

use std::collections::{BTreeMap, BTreeSet};

use flanforge_config_model::ConfigOwned;
use flanforge_identifiers::ProfileName;

use super::{
    ManagedConfig, ManagedConfigError,
    change::{Change, FieldChange},
};

/// What reconciling would do: the changes to log and the ownership the live
/// file records afterwards. Nothing outside the managed config's own items,
/// past or present, ever appears here.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    changes: Vec<Change>,
    owned_before: ConfigOwned,
    owned_after: ConfigOwned,
    refusal: Option<String>,
}

impl Plan {
    #[must_use]
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// Why `managed` mode would refuse this plan, as computed in plan mode.
    #[must_use]
    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    pub(super) fn refuse(&mut self, reason: String) {
        self.refusal = Some(reason);
    }

    #[must_use]
    pub fn owned_after(&self) -> &ConfigOwned {
        &self.owned_after
    }

    /// True when the live file must be rewritten, ownership changes included.
    #[must_use]
    pub fn is_write_needed(&self) -> bool {
        !self.changes.is_empty() || self.owned_before != self.owned_after
    }
}

/// Plans against the live file's raw table. `drained` names retiring profiles
/// the manager has confirmed have no running allocation.
///
/// # Errors
/// Returns an error for a malformed ownership table or an invalid profile name.
pub(super) fn plan(
    live: &toml::Table,
    managed: &ManagedConfig,
    drained: &BTreeSet<ProfileName>,
) -> Result<Plan, ManagedConfigError> {
    let owned_before = match live.get("config_owned") {
        Some(value) => value
            .clone()
            .try_into::<ConfigOwned>()
            .map_err(|_| ManagedConfigError::Ownership)?,
        None => ConfigOwned::default(),
    };
    let mut changes = Vec::new();
    let mut owned_after = ConfigOwned::default();

    for (key, to) in managed.settings() {
        let from = lookup(live, &key);
        if !from.is_some_and(|from| is_same(from, &to)) {
            changes.push(Change::Setting {
                key: key.clone(),
                from: from.cloned(),
                to,
            });
        }
        owned_after.settings.insert(key);
    }
    for key in owned_before.settings.difference(&owned_after.settings) {
        changes.push(Change::ReleaseSetting { key: key.clone() });
    }

    let empty = toml::Table::new();
    let declared = managed.profile_names();
    let live_profiles = live
        .get("profiles")
        .and_then(toml::Value::as_table)
        .unwrap_or(&empty);
    for name in &declared {
        let profile = ProfileName::new(name.as_str())
            .map_err(|_| ManagedConfigError::ProfileName { name: name.clone() })?;
        let wanted = managed.profile(name).unwrap_or(&empty);
        match live_profiles.get(name).and_then(toml::Value::as_table) {
            None => changes.push(Change::CreateProfile { name: name.clone() }),
            Some(current) => {
                let fields = field_changes(current, wanted);
                if !owned_before.profiles.contains(&profile) {
                    changes.push(Change::AdoptProfile {
                        name: name.clone(),
                        fields,
                    });
                } else if !fields.is_empty() {
                    changes.push(Change::UpdateProfile {
                        name: name.clone(),
                        fields,
                    });
                }
            }
        }
        if owned_before.retiring.contains(&profile) {
            changes.push(Change::RestoreProfile { name: name.clone() });
        }
        owned_after.profiles.insert(profile);
    }
    // Only profiles the managed config owned can leave; a web UI profile is
    // never in `owned_before`, so it is never retired or removed here.
    for profile in &owned_before.profiles {
        if declared.iter().any(|name| name == profile.as_str())
            || !live_profiles.contains_key(profile.as_str())
        {
            continue;
        }
        let name = profile.to_string();
        if !owned_before.retiring.contains(profile) {
            changes.push(Change::RetireProfile { name });
        } else if drained.contains(profile) {
            changes.push(Change::RemoveProfile { name });
            continue;
        }
        owned_after.profiles.insert(profile.clone());
        owned_after.retiring.insert(profile.clone());
    }
    Ok(Plan {
        changes,
        owned_before,
        owned_after,
        refusal: None,
    })
}

/// Field by field, a nested table such as `hot` as dotted keys.
fn field_changes(current: &toml::Table, wanted: &toml::Table) -> Vec<FieldChange> {
    let (mut before, mut after) = (BTreeMap::new(), BTreeMap::new());
    flatten(current, &mut Vec::new(), &mut before);
    flatten(wanted, &mut Vec::new(), &mut after);
    let keys: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter_map(|key| {
            let (from, to) = (before.get(key), after.get(key));
            let is_equal = match (from, to) {
                (Some(from), Some(to)) => is_same(from, to),
                (None, None) => true,
                _ => false,
            };
            (!is_equal).then(|| FieldChange {
                field: key.clone(),
                from: from.cloned(),
                to: to.cloned(),
            })
        })
        .collect()
}

/// A profile's leaf keys in dotted form.
fn flatten(table: &toml::Table, path: &mut Vec<String>, into: &mut BTreeMap<String, toml::Value>) {
    for (key, value) in table {
        path.push(key.clone());
        match value {
            toml::Value::Table(child) => flatten(child, path, into),
            leaf => {
                into.insert(path.join("."), leaf.clone());
            }
        }
        path.pop();
    }
}

pub(super) fn lookup<'a>(table: &'a toml::Table, key: &str) -> Option<&'a toml::Value> {
    let mut segments = key.split('.');
    let mut value = table.get(segments.next()?)?;
    for segment in segments {
        value = value.as_table()?.get(segment)?;
    }
    Some(value)
}

/// Every array in the schema is a set (allowlists, scopes), so order is noise.
fn is_same(left: &toml::Value, right: &toml::Value) -> bool {
    match (left, right) {
        (toml::Value::Array(left), toml::Value::Array(right)) => {
            let sorted = |items: &[toml::Value]| {
                let mut items: Vec<String> = items.iter().map(ToString::to_string).collect();
                items.sort();
                items
            };
            sorted(left) == sorted(right)
        }
        _ => left == right,
    }
}

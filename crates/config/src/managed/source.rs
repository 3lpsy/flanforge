use std::path::{Path, PathBuf};

use super::{
    ManagedConfigError,
    fragments::Fragments,
    plan::lookup,
    read::{digest, read_files},
};

/// How the managed config applies: `plan` logs what `managed` would change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedMode {
    Plan,
    Managed,
}

/// The managed config: a file, or every `*.toml` in a directory merged, with
/// `[managed]` taken out. The daemon reads it and never writes it.
#[derive(Clone, Debug)]
pub struct ManagedConfig {
    mode: ManagedMode,
    table: toml::Table,
    fragments: Fragments,
    digest: String,
}

impl ManagedConfig {
    /// Reads twice and refuses a source that changed in between, so a
    /// `ConfigMap` swap mid-read is retried rather than half applied.
    ///
    /// # Errors
    /// Returns an error for an unreadable, oversized, malformed or changing source.
    pub async fn read(path: &Path) -> Result<Self, ManagedConfigError> {
        let first = read_files(path).await?;
        let second = read_files(path).await?;
        if digest(&first) != digest(&second) {
            return Err(ManagedConfigError::Changing);
        }
        Self::parse(&first)
    }

    /// Merges named fragments; a key or a whole profile defined twice is refused.
    ///
    /// # Errors
    /// Returns an error for malformed TOML, duplicates, a reserved table or a missing mode.
    pub fn parse(files: &[(String, String)]) -> Result<Self, ManagedConfigError> {
        if files.is_empty() {
            return Err(ManagedConfigError::Empty);
        }
        let mut table = toml::Table::new();
        for (name, text) in files {
            let fragment =
                toml::from_str::<toml::Table>(text).map_err(|error| ManagedConfigError::Toml {
                    file: name.clone(),
                    reason: error.message().to_owned(),
                })?;
            merge(&mut table, fragment, &mut Vec::new())?;
        }
        if table.contains_key("config_owned") {
            return Err(ManagedConfigError::Reserved {
                key: "config_owned".to_owned(),
            });
        }
        let mode = take_mode(&mut table)?;
        ensure_finite(&table, &mut Vec::new())?;
        let fragments = Fragments::parse(files)?;
        // A quoted key holding a dot cannot be addressed as a setting, so it is refused.
        if let Some(key) = fragments
            .setting_keys()
            .into_iter()
            .find(|key| lookup(&table, key).is_none())
        {
            return Err(ManagedConfigError::Reserved { key });
        }
        Ok(Self {
            mode,
            table,
            fragments,
            digest: digest(files),
        })
    }

    #[must_use]
    pub fn mode(&self) -> ManagedMode {
        self.mode
    }

    /// A SHA-256 over every fragment's name and content.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// Every setting outside `profiles`, as dotted keys in written order.
    #[must_use]
    pub fn settings(&self) -> Vec<(String, toml::Value)> {
        self.fragments
            .setting_keys()
            .into_iter()
            .filter_map(|key| {
                let value = lookup(&self.table, &key)?.clone();
                Some((key, value))
            })
            .collect()
    }

    /// Declared profile names in written order.
    #[must_use]
    pub fn profile_names(&self) -> Vec<String> {
        self.fragments.profile_names()
    }

    #[must_use]
    pub fn profile(&self, name: &str) -> Option<&toml::Table> {
        self.table
            .get("profiles")
            .and_then(|profiles| profiles.get(name))
            .and_then(toml::Value::as_table)
    }

    /// The profile as written, comments included, for the live file.
    pub(super) fn profile_item(&self, name: &str) -> Option<toml_edit::Item> {
        self.fragments.profile(name)
    }

    pub(super) fn setting_value(&self, key: &str) -> Option<toml_edit::Value> {
        self.fragments.setting(key)
    }
}

/// The explicit path, or `managed.d` beside the live file when that exists.
#[must_use]
pub fn managed_config_path(config_path: &Path, explicit: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(path) = explicit.filter(|path| !path.as_os_str().is_empty()) {
        return Some(path);
    }
    let conventional = config_path.parent()?.join("managed.d");
    conventional.is_dir().then_some(conventional)
}

fn take_mode(table: &mut toml::Table) -> Result<ManagedMode, ManagedConfigError> {
    let Some(toml::Value::Table(mut managed)) = table.remove("managed") else {
        return Err(ManagedConfigError::Mode);
    };
    let mode = match managed
        .remove("mode")
        .as_ref()
        .and_then(toml::Value::as_str)
    {
        Some("plan") => ManagedMode::Plan,
        Some("managed") => ManagedMode::Managed,
        _ => return Err(ManagedConfigError::Mode),
    };
    if let Some(key) = managed.keys().next() {
        return Err(ManagedConfigError::Reserved {
            key: format!("managed.{key}"),
        });
    }
    Ok(mode)
}

/// NaN never equals itself, so a plan holding one would rewrite the file forever.
fn ensure_finite(table: &toml::Table, path: &mut Vec<String>) -> Result<(), ManagedConfigError> {
    for (key, value) in table {
        path.push(key.clone());
        match value {
            toml::Value::Table(child) => ensure_finite(child, path)?,
            toml::Value::Float(number) if !number.is_finite() => {
                return Err(ManagedConfigError::NotFinite {
                    key: path.join("."),
                });
            }
            _ => {}
        }
        path.pop();
    }
    Ok(())
}

/// Tables merge key by key, except a profile, which is one owned unit.
fn merge(
    into: &mut toml::Table,
    from: toml::Table,
    path: &mut Vec<String>,
) -> Result<(), ManagedConfigError> {
    for (key, value) in from {
        path.push(key.clone());
        let is_profile = path.len() == 2 && path[0] == "profiles";
        match (into.get_mut(&key), value) {
            (None, value) => {
                into.insert(key, value);
            }
            (Some(toml::Value::Table(existing)), toml::Value::Table(value)) if !is_profile => {
                merge(existing, value, path)?;
            }
            (Some(_), _) => {
                return Err(ManagedConfigError::Duplicate {
                    key: path.join("."),
                });
            }
        }
        path.pop();
    }
    Ok(())
}

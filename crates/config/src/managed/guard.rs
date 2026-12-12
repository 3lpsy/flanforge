use flanforge_config_model::ConfigOwned;

use super::plan::lookup;
use crate::ConfigLoadError;

/// Refuses an editor's write that changes anything the managed config owns,
/// or the ownership record itself. Every editor (web UI, API, CLI) saves
/// through here; only the reconcile writes past it.
pub(crate) fn ensure_owned_unchanged(
    old: &toml::Value,
    new: &toml::Value,
) -> Result<(), ConfigLoadError> {
    let refuse = |item: String| Err(ConfigLoadError::ConfigOwned { item });
    let before = old.get("config_owned");
    if before != new.get("config_owned") {
        return refuse("the [config_owned] table".to_owned());
    }
    let Some(before) = before else {
        return Ok(());
    };
    // Fail closed: an unreadable record cannot say what an edit may touch.
    let Ok(owned) = before.clone().try_into::<ConfigOwned>() else {
        return refuse("the malformed [config_owned] table".to_owned());
    };
    let (Some(old), Some(new)) = (old.as_table(), new.as_table()) else {
        return Ok(());
    };
    for name in owned.profiles.iter().chain(&owned.retiring) {
        let key = format!("profiles.{name}");
        if lookup(old, &key) != lookup(new, &key) {
            return refuse(format!("profile {name}"));
        }
    }
    for key in &owned.settings {
        if lookup(old, key) != lookup(new, key) {
            return refuse(format!("setting {key}"));
        }
    }
    Ok(())
}

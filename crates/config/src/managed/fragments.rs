use toml_edit::{DocumentMut, Item, TableLike};

use super::ManagedConfigError;

/// The managed files as written, so owned items reach the live file in the
/// managed config's own order, with its comments and layout.
#[derive(Clone, Debug, Default)]
pub(super) struct Fragments {
    documents: Vec<DocumentMut>,
}

impl Fragments {
    pub(super) fn parse(files: &[(String, String)]) -> Result<Self, ManagedConfigError> {
        let mut documents = Vec::with_capacity(files.len());
        for (name, text) in files {
            let mut document =
                text.parse::<DocumentMut>()
                    .map_err(|error| ManagedConfigError::Toml {
                        file: name.clone(),
                        reason: error.message().to_owned(),
                    })?;
            document.remove("managed");
            documents.push(document);
        }
        Ok(Self { documents })
    }

    /// Every setting's dotted key, file by file in written order.
    pub(super) fn setting_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        for document in &self.documents {
            collect_keys(document.as_table(), &mut Vec::new(), &mut keys);
        }
        keys
    }

    /// Profile names in written order.
    pub(super) fn profile_names(&self) -> Vec<String> {
        self.documents
            .iter()
            .filter_map(|document| document.get("profiles").and_then(Item::as_table_like))
            .flat_map(|profiles| profiles.iter().map(|(name, _)| name.to_owned()))
            .collect()
    }

    pub(super) fn profile(&self, name: &str) -> Option<Item> {
        self.documents.iter().find_map(|document| {
            document
                .get("profiles")
                .and_then(Item::as_table_like)
                .and_then(|profiles| profiles.get(name))
                .cloned()
        })
    }

    pub(super) fn setting(&self, key: &str) -> Option<toml_edit::Value> {
        self.documents.iter().find_map(|document| {
            let mut item = document.as_item();
            for segment in key.split('.') {
                item = item.as_table_like()?.get(segment)?;
            }
            let mut value = item.as_value()?.clone();
            value.decor_mut().clear();
            Some(value)
        })
    }
}

fn collect_keys(table: &dyn TableLike, path: &mut Vec<String>, keys: &mut Vec<String>) {
    for (key, item) in table.iter() {
        if path.is_empty() && key == "profiles" {
            continue;
        }
        path.push(key.to_owned());
        if let Some(child) = item.as_table_like() {
            collect_keys(child, path, keys);
        } else {
            keys.push(path.join("."));
        }
        path.pop();
    }
}

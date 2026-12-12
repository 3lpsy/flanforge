//! Tracked TOML keeps every `rum` table off, at any depth and in any TOML spelling.
// Paths compare case-sensitively, as git pathspecs do.
#![allow(clippy::case_sensitive_file_extension_comparisons)]
use serde_json::Value;

const VALUES: &[&str] = &["organization", "client_token", "site"];

/// Every tracked TOML file but Cargo manifests, templates such as `x.toml.example` included.
pub fn is_scanned_toml(path: &str) -> bool {
    (path.ends_with(".toml") || path.contains(".toml.")) && !path.ends_with("Cargo.toml")
}

/// Dotted paths of `rum` tables that turn RUM on or carry a value; an unparsable file is refused.
pub fn offending_tables(text: &str) -> Result<Vec<String>, String> {
    let document: Value =
        toml_edit::de::from_str(text).map_err(|error| format!("invalid TOML: {error}"))?;
    let mut found = Vec::new();
    visit(&document, &mut Vec::new(), &mut found);
    Ok(found)
}

fn visit(node: &Value, path: &mut Vec<String>, found: &mut Vec<String>) {
    if let Value::Array(items) = node {
        for item in items {
            visit(item, path, found);
        }
    }
    let Value::Object(table) = node else { return };
    for (key, value) in table {
        path.push(key.clone());
        if key == "rum" && value.is_object() && is_on_or_valued(value) {
            found.push(path.join("."));
        }
        visit(value, path, found);
        path.pop();
    }
}

/// Anything but an explicit `false` turns RUM on; any truthy value is a carried setting.
fn is_on_or_valued(table: &Value) -> bool {
    table
        .get("enabled")
        .is_some_and(|v| v != &Value::Bool(false))
        || VALUES
            .iter()
            .any(|key| table.get(*key).is_some_and(is_truthy))
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n.abs() > 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
    }
}

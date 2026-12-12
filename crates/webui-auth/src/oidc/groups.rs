use serde_json::{Map, Value};

const MAX_GROUPS: usize = 256;
const MAX_GROUP_BYTES: usize = 256;

/// The group or role names a verified id token carries under `claim`: a
/// string, an array of strings, or an object keyed by name (Zitadel's role claim).
pub(super) fn claimed_groups(claims: &Map<String, Value>, claim: &str) -> Vec<String> {
    let names: Vec<&str> = match claims.get(claim) {
        Some(Value::String(name)) => vec![name.as_str()],
        Some(Value::Array(values)) => values.iter().filter_map(Value::as_str).collect(),
        Some(Value::Object(roles)) => roles.keys().map(String::as_str).collect(),
        _ => Vec::new(),
    };
    names
        .into_iter()
        .filter(|name| {
            !name.is_empty() && name.len() <= MAX_GROUP_BYTES && !name.chars().any(char::is_control)
        })
        .take(MAX_GROUPS)
        .map(str::to_owned)
        .collect()
}

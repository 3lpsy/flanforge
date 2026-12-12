/// Returns whether a Git ref is safe for policy comparison and command data.
#[must_use]
pub fn is_safe_git_ref(value: &str) -> bool {
    is_safe_ref_shape(value, false)
}

/// Returns whether a ref allowlist pattern is safe.
///
/// Identical to `is_safe_git_ref` but for `*` and `?`. The `refs/` prefix is
/// still required, so a pattern names a namespace rather than authorising every
/// ref by accident; write `refs/*` when that is genuinely the intent.
#[must_use]
pub fn is_safe_git_ref_pattern(value: &str) -> bool {
    is_safe_ref_shape(value, true)
}

fn is_safe_ref_shape(value: &str, wildcards: bool) -> bool {
    if !value.starts_with("refs/")
        || value.len() > 256
        || value.ends_with(['/', '.'])
        || value.contains("//")
        || value.contains("..")
        || value.contains("@{")
        || !value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'/' | b'-' | b'_' | b'.')
                || (wildcards && matches!(byte, b'*' | b'?'))
        })
    {
        return false;
    }
    value.split('/').skip(1).all(|segment| {
        !segment.is_empty()
            && !segment.starts_with('.')
            && !segment.to_ascii_lowercase().ends_with(".lock")
    })
}

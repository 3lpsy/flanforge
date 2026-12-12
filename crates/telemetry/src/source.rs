/// Explicit metadata wins; the shared build revision is a neutral fallback, never runtime policy.
#[must_use]
pub fn source_revision(explicit: Option<&str>) -> Option<&str> {
    select_revision(explicit, option_env!("FORGE_CI_SOURCE_REVISION"))
}

fn select_revision<'a>(explicit: Option<&'a str>, fallback: Option<&'a str>) -> Option<&'a str> {
    explicit
        .or(fallback)
        .filter(|value| value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests;

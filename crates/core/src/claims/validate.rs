//! Field checks for the signed Forgejo claims, named by `ForgejoClaims` validators.

use flanforge_utils::is_safe_git_ref;
use validator::ValidationError;

pub(super) fn validate_text(value: &str) -> Result<(), ValidationError> {
    if value.bytes().all(|byte| !byte.is_ascii_control()) {
        Ok(())
    } else {
        Err(ValidationError::new("text"))
    }
}

pub(super) fn validate_token(value: &str) -> Result<(), ValidationError> {
    if value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        Ok(())
    } else {
        Err(ValidationError::new("token"))
    }
}

pub(super) fn validate_name(value: &str) -> Result<(), ValidationError> {
    if value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        Ok(())
    } else {
        Err(ValidationError::new("name"))
    }
}

pub(super) fn validate_git_ref(value: &str) -> Result<(), ValidationError> {
    if is_safe_git_ref(value) {
        Ok(())
    } else {
        Err(ValidationError::new("git_ref"))
    }
}

pub(super) fn validate_boolean(value: &str) -> Result<(), ValidationError> {
    if matches!(value, "true" | "false") {
        Ok(())
    } else {
        Err(ValidationError::new("boolean"))
    }
}

pub(super) fn validate_repository(value: &str) -> Result<(), ValidationError> {
    flanforge_identifiers::RepositoryName::new(value)
        .map(|_| ())
        .map_err(|_| ValidationError::new("repository"))
}

pub(super) fn validate_positive_decimal(value: &str) -> Result<(), ValidationError> {
    if !value.is_empty()
        && value.len() <= 20
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value.parse::<u64>().is_ok_and(|number| number > 0)
    {
        Ok(())
    } else {
        Err(ValidationError::new("positive_decimal"))
    }
}

pub(super) fn validate_sha(value: &str) -> Result<(), ValidationError> {
    if matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(ValidationError::new("sha"))
    }
}

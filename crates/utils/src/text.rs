/// Bounds a string by UTF-8 bytes without splitting a character.
#[must_use]
pub fn bounded_text(value: impl Into<String>, max_bytes: usize) -> String {
    let mut value = value.into();
    if value.len() <= max_bytes {
        return value;
    }
    let mut boundary = max_bytes;
    while !value.is_char_boundary(boundary) {
        boundary = boundary.saturating_sub(1);
    }
    value.truncate(boundary);
    value
}

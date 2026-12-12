use super::{READ_BYTES, TAIL_BYTES, summarize};

const TOKEN: &str = "09d130cf90f9d757d83e5cc5a5338c470f04b71c";

#[test]
fn the_tail_is_one_bounded_line_without_the_token() {
    let raw = format!("starting\r\n\n\ttoken {TOKEN}\nerror: \u{1b}no route\n");
    assert_eq!(
        summarize(raw.as_bytes(), TOKEN).as_deref(),
        Some("starting | token [redacted] | error:  no route")
    );

    // The bound falls inside a character, which the tail must not split.
    let long = "€".repeat(TAIL_BYTES);
    let tail = summarize(long.as_bytes(), TOKEN).unwrap_or_default();
    assert_eq!(tail, "€".repeat(TAIL_BYTES / 3));

    assert_eq!(summarize(b" \n\n", TOKEN), None);
}

/// `tail -c` can cut the token in half, and half a token is not redacted.
#[test]
fn a_read_that_filled_its_bound_drops_its_cut_first_line() {
    let half = TOKEN.get(20..).unwrap_or_default();
    let padding = " ".repeat(READ_BYTES - half.len() - 6);
    let raw = format!("{half}\n{padding}\nlast");
    assert_eq!(raw.len(), READ_BYTES);
    assert_eq!(summarize(raw.as_bytes(), TOKEN).as_deref(), Some("last"));
}

use flanforge_webui_component_table::{Sort, is_row_match};
use flanforge_wire::{WarmImageRetiredView, WarmImageView};

pub(super) fn filtered(
    all: &[WarmImageView],
    query: &str,
    (key, ascending): Sort,
) -> Vec<WarmImageView> {
    let mut rows: Vec<_> = all
        .iter()
        .filter(|row| is_row_match(query, &[&row.profile, &row.warm_template, &row.state]))
        .cloned()
        .collect();
    rows.sort_by(|left, right| {
        let ordering = match key {
            "template" => left.warm_template.cmp(&right.warm_template),
            "generation" => left.generation.cmp(&right.generation),
            "state" => left.state.cmp(&right.state),
            "produced" => left.produced_at_unix.cmp(&right.produced_at_unix),
            _ => left.profile.cmp(&right.profile),
        };
        if ascending {
            ordering
        } else {
            ordering.reverse()
        }
    });
    rows
}

pub(super) fn outcome(retired: &[WarmImageRetiredView]) -> (String, bool) {
    if retired.is_empty() {
        return ("No warm generations were available to reap.".into(), true);
    }
    let deleted = retired.iter().filter(|row| row.is_deleted).count();
    let kept = retired.len() - deleted;
    (format!("Deleted {deleted}; kept {kept}."), kept > 0)
}

#[cfg(test)]
mod tests;

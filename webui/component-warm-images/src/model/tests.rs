use super::outcome;
use flanforge_wire::WarmImageRetiredView;

#[test]
fn skipped_generations_never_report_as_deleted() {
    let mut entries = vec![WarmImageRetiredView {
        profile: "worker".into(),
        generation: 1,
        age_seconds: 60,
        is_deleted: false,
        reason: "generation is in use".into(),
    }];
    assert_eq!(outcome(&entries), ("Deleted 0; kept 1.".into(), true));
    entries.push(WarmImageRetiredView {
        generation: 2,
        is_deleted: true,
        ..entries[0].clone()
    });
    assert_eq!(outcome(&entries), ("Deleted 1; kept 1.".into(), true));
    assert_eq!(
        outcome(&[]),
        ("No warm generations were available to reap.".into(), true)
    );
}

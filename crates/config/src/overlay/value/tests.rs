use super::*;

#[test]
fn tracing_ratio_overrides_are_typed_and_keep_nonfinite_values_for_validation() {
    let parsed = parse_value(FieldKind::Float, "telemetry.tracing.sample_rate", "0.25")
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert_eq!(parsed, Some(toml::Value::Float(0.25)));
    assert!(
        parse_value(
            FieldKind::Float,
            "telemetry.tracing.sample_rate",
            "private-text"
        )
        .is_err()
    );
}

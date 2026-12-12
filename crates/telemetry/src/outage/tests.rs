use std::time::Duration;

use opentelemetry_sdk::error::OTelSdkError;

use super::Outage;

#[test]
fn an_outage_is_a_few_lines_that_say_where_why_and_how_much() {
    let mut outage = Outage::default();
    let ((), logged) = flanforge_test_support::capture_logs(|| {
        // Nothing was lost, so there is nothing to recover from.
        outage.exported("collector.example");
        let refused = OTelSdkError::InternalFailure("the collector answered 503".to_owned());
        for _ in 0..9 {
            outage.failed("collector.example", &refused, 32);
        }
        outage.failed(
            "collector.example",
            &OTelSdkError::Timeout(Duration::from_secs(2)),
            4,
        );
        assert_eq!(outage.failed_batches(), 10);
        outage.exported("collector.example");
        outage.exported("collector.example");
    });
    let lines: Vec<&str> = logged.lines().collect();
    // Batches 1, 2, 4 and 8 of ten are said, then the recovery, once.
    assert_eq!(lines.len(), 5, "{logged}");
    for (line, failed) in lines[..4].iter().zip([1, 2, 4, 8]) {
        assert!(
            line.contains("WARN") && line.contains("Telemetry export failed"),
            "{line}"
        );
        assert!(line.contains(&format!("failed_batches={failed}")), "{line}");
        assert!(
            line.contains("endpoint_host=\"collector.example\""),
            "{line}"
        );
    }
    assert!(
        lines[0].contains("reason=the collector answered 503"),
        "{}",
        lines[0]
    );
    assert!(lines[0].contains("dropped_spans=32"), "{}", lines[0]);
    assert!(lines[4].contains("INFO") && lines[4].contains("Telemetry export recovered"));
    assert!(lines[4].contains("failed_batches=10") && lines[4].contains("dropped_spans=292"));
    assert_eq!(outage.failed_batches(), 0);
}

use std::future::Future;

use flanforge_core::{RetentionOutcome, RetentionResult};

/// A capture whose outcome says it failed, for the span; the outcome itself is recorded as is.
struct CaptureFailed(RetentionOutcome);

impl std::fmt::Display for CaptureFailed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the warm capture failed")
    }
}

/// One `warm.capture` span around a backend's retention, failed when its outcome is.
pub async fn traced_warm_capture(
    capture: impl Future<Output = RetentionOutcome>,
) -> RetentionOutcome {
    flanforge_trace_context::operation_result(
        flanforge_trace_context::Operation::WarmCapture,
        async {
            let outcome = capture.await;
            if outcome.outcome == RetentionResult::Failed {
                Err(CaptureFailed(outcome))
            } else {
                Ok(outcome)
            }
        },
    )
    .await
    .unwrap_or_else(|CaptureFailed(outcome)| outcome)
}

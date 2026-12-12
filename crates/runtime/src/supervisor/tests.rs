use flanforge_core::{Allocation, AllocationMode, AllocationState};
use flanforge_forgejo::JobState;
use flanforge_identifiers::{RunnerLabel, VmName};

use super::SupervisionWindow;
use crate::channel::GuestExit;

fn allocation() -> Allocation {
    Allocation::new(
        flanforge_test_support::request(),
        VmName::new("ci-project-42-1").unwrap_or_else(|error| unreachable!("fixture: {error}")),
        RunnerLabel::new("macos-tart-project-allocation")
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
        AllocationMode::Cold,
        flanforge_test_support::size(),
    )
}

fn window() -> SupervisionWindow {
    SupervisionWindow::new(
        &flanforge_test_support::profile(),
        tokio::time::Instant::now() + std::time::Duration::from_secs(30),
    )
}

/// A runner that got as far as a job owns no verdict on it, so only one that
/// never reached a job can fail the allocation.
#[tokio::test]
async fn only_an_exit_before_a_job_fails_the_allocation() {
    let allocation = allocation();
    let waiting = window();
    waiting
        .ensure_exit_is_a_verdict(GuestExit::Code(0), &allocation)
        .unwrap_or_else(|error| unreachable!("successful exit: {error}"));
    for (exit, how) in [
        (GuestExit::Code(1), "exit code 1"),
        (GuestExit::Signal(15), "signal 15"),
    ] {
        let error = waiting
            .ensure_exit_is_a_verdict(exit, &allocation)
            .err()
            .unwrap_or_else(|| unreachable!("{exit:?} before a job must fail"));
        assert_eq!(
            error.to_string(),
            format!("guest runner exited before completing a job ({how})")
        );
    }

    let mut running = window();
    running.advance(JobState::Running);
    assert!(running.is_running());
    running
        .ensure_exit_is_a_verdict(GuestExit::Code(1), &allocation)
        .unwrap_or_else(|error| unreachable!("exit after a job: {error}"));
}

/// A lost observation is not an exit: the process may still be running, and
/// reporting it as one would run retention over a live job.
#[tokio::test]
async fn a_lost_observation_is_never_a_verdict() {
    let allocation = allocation();
    let mut running = window();
    running.advance(JobState::Running);
    for window in [window(), running] {
        let error = window
            .ensure_exit_is_a_verdict(GuestExit::Lost, &allocation)
            .err()
            .unwrap_or_else(|| unreachable!("a lost observation must fail supervision"));
        assert_eq!(error.to_string(), "guest runner became unobservable");
    }
}

/// A job taken and finished between two polls still reports `Running` first,
/// so its runner's non-zero exit is judged against a job that ran.
#[tokio::test]
async fn a_picked_job_that_finished_unobserved_still_counts_as_run() {
    let allocation = allocation();
    let mut waiting = window();
    assert_eq!(
        waiting.advance(JobState::Finished { picked: true }),
        [AllocationState::Ready, AllocationState::Running].as_slice()
    );
    waiting
        .ensure_exit_is_a_verdict(GuestExit::Code(1), &allocation)
        .unwrap_or_else(|error| unreachable!("exit after a job: {error}"));

    let mut ready = window();
    assert_eq!(
        ready.advance(JobState::Waiting),
        [AllocationState::Ready].as_slice()
    );
    assert_eq!(
        ready.advance(JobState::Finished { picked: true }),
        [AllocationState::Running].as_slice()
    );

    let mut unpicked = window();
    assert!(
        unpicked
            .advance(JobState::Finished { picked: false })
            .is_empty(),
        "not empty: {:?}",
        unpicked.advance(JobState::Finished { picked: false })
    );
    assert!(
        unpicked
            .ensure_exit_is_a_verdict(GuestExit::Code(1), &allocation)
            .is_err()
    );
}

/// The wait for the runner to take its job comes out of the idle budget, so a
/// job that fits its own budget is never cut short by a slow pickup.
#[tokio::test]
async fn a_slow_pickup_is_not_charged_to_the_job_budget() {
    let profile = flanforge_test_support::profile();
    let idle = std::time::Duration::from_secs(profile.idle_timeout_seconds);
    let job = std::time::Duration::from_secs(profile.job_timeout_seconds);
    let pickup = idle / 2;
    let now = tokio::time::Instant::now();
    let started = now
        .checked_sub(pickup)
        .unwrap_or_else(|| unreachable!("fixture: the clock is younger than the pickup wait"));
    let mut window = SupervisionWindow::started_at(&profile, started + idle, started);
    window.advance(JobState::Running);

    let second = std::time::Duration::from_secs(1);
    assert_eq!(window.overrun(now + job - second), None);
    assert_eq!(
        window.overrun(now + job + second),
        Some("guest job exceeded its timeout")
    );
}

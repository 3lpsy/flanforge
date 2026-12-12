use std::time::Duration;

use tokio::time::Instant;

/// Each probe is one libvirt helper process and one agent round trip — an SSH
/// handshake per probe on `qemu+ssh` — so a job that may run for hours cannot be
/// probed at the Forgejo poll cadence.
pub(super) const MIN_PROBE_INTERVAL: Duration = Duration::from_secs(1);
const MAX_PROBE_INTERVAL: Duration = Duration::from_secs(30);

/// When the next status probe of a guest job is due: doubling from one second
/// to thirty while the job runs, and at once whenever the supervisor asks.
#[derive(Clone, Debug)]
pub(super) struct ProbeSchedule {
    next_probe_at: Instant,
    interval: Duration,
}

impl ProbeSchedule {
    pub(super) fn starting_at(now: Instant) -> Self {
        Self {
            next_probe_at: now + MIN_PROBE_INTERVAL,
            interval: MIN_PROBE_INTERVAL,
        }
    }

    pub(super) fn is_due(&self, now: Instant) -> bool {
        now >= self.next_probe_at
    }

    pub(super) fn back_off(&mut self, now: Instant) {
        self.interval = (self.interval * 2).min(MAX_PROBE_INTERVAL);
        self.next_probe_at = now + self.interval;
    }

    /// The released-runner window decides the allocation on every pass, so it
    /// probes each time rather than wait out a backed-off interval.
    pub(super) fn probe_now(&mut self, now: Instant) {
        self.interval = MIN_PROBE_INTERVAL;
        self.next_probe_at = now;
    }
}

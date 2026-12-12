use std::sync::atomic::Ordering;

use super::super::AllocationManager;

impl AllocationManager {
    /// Allocations that still hold or may still claim a guest.
    #[must_use]
    pub async fn in_flight_count(&self) -> usize {
        self.inner
            .entries
            .lock()
            .await
            .values()
            .filter(|entry| !entry.allocation.state.is_terminal())
            .count()
    }

    /// Closes admission only when nothing is in flight, under the lock admission decides
    /// under, so no allocation slips in between the check and the close. Self-update uses it
    /// before draining for a restart; a refusal leaves the manager open.
    ///
    /// # Errors
    ///
    /// Returns how many allocations are still in flight.
    pub async fn ensure_closed_when_idle(&self) -> Result<(), usize> {
        let entries = self.inner.entries.lock().await;
        let in_flight = entries
            .values()
            .filter(|entry| !entry.allocation.state.is_terminal())
            .count();
        if in_flight > 0 {
            return Err(in_flight);
        }
        self.inner.is_closing.store(true, Ordering::Release);
        Ok(())
    }
}

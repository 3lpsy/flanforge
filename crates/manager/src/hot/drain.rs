use std::collections::HashMap;

use flanforge_core::{AllocationId, HotDrainReason, HotGuest, HotState};

use super::super::{AllocationManager, service::Entry};

impl AllocationManager {
    /// Stops a machine taking new claims. An idle machine nothing claims is
    /// destroyed now; any other is marked to go when its claim or operation ends.
    ///
    /// `guest` is what the caller decided from. The decision re-reads the record
    /// under the entries lock, the lock every claim is committed under, and
    /// stands only while its state and claim are unchanged, so a stale snapshot
    /// can neither overwrite a claim nor evict a claimed machine.
    pub(crate) async fn ensure_hot_drained(&self, guest: &HotGuest, reason: HotDrainReason) {
        let entries = self.inner.entries.lock().await;
        let evictable = self.hot_drain_committed(&entries, guest, reason).await;
        drop(entries);
        if let Some(draining) = evictable {
            self.ensure_hot_evicted(&draining, reason).await;
        }
    }

    /// Commits a drain decided from `read` against the current record; the
    /// caller holds the entries lock. Returns the machine when nothing claims
    /// it, for the caller to evict once the lock is released.
    pub(super) async fn hot_drain_committed(
        &self,
        entries: &HashMap<AllocationId, Entry>,
        read: &HotGuest,
        reason: HotDrainReason,
    ) -> Option<HotGuest> {
        let vm_name = &read.vm_name;
        let current = match self.inner.hot.load(vm_name).await {
            Ok(Some(current)) => current,
            Ok(None) => return None,
            Err(error) => {
                tracing::error!(%vm_name, %error, "cannot read a hot record to drain it");
                return None;
            }
        };
        if current.state != read.state || current.claimed_by != read.claimed_by {
            tracing::debug!(%vm_name, read = ?read.state, current = ?current.state, "a hot guest changed since the drain was decided; the next pass decides again");
            return None;
        }
        if current.state == HotState::Draining || current.state.is_terminal() {
            return None;
        }
        if current.state != HotState::Idle {
            // Claimed, Provisioning and Recycling are in use. Only the reason is
            // stamped: the claim's release and the operation's end read it
            // before the machine may rejoin the pool, and the claim stays intact.
            tracing::info!(%vm_name, state = ?current.state, ?reason, "a hot guest in use is marked to go when its use ends");
            self.save_drain_reason(current, reason).await;
            return None;
        }
        let mut draining = current;
        draining.ensure_state(HotState::Draining).ok()?;
        draining.drain_reason = Some(reason);
        if let Err(error) = self.inner.hot.save(&draining).await {
            tracing::error!(%vm_name, %error, "cannot record a hot drain");
            return None;
        }
        tracing::info!(%vm_name, profile = %draining.profile, ?reason, "hot guest is draining");
        let is_claimed = super::claim::live_hot_names(entries).contains(vm_name.as_str());
        (!is_claimed).then_some(draining)
    }

    /// Stamps `reason` on a record read just before, changing nothing else.
    pub(super) async fn save_drain_reason(&self, mut current: HotGuest, reason: HotDrainReason) {
        if current.drain_reason == Some(reason) {
            return;
        }
        current.drain_reason = Some(reason);
        if let Err(error) = self.inner.hot.save(&current).await {
            tracing::error!(vm_name = %current.vm_name, %error, "a hot guest was not marked to go");
        }
    }
}

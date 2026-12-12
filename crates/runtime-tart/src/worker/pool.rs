use std::collections::HashMap;

use flanforge_identifiers::VmName;
use tokio::{process::Child, sync::Mutex};

/// One machine the pool holds open, and the `tart run` child that keeps it
/// alive.
///
/// `tart run` is a child of `flanforged` with `kill_on_drop`, so the guest's
/// lifetime *is* this handle's lifetime. Moving it here is the whole of what
/// makes a Tart guest outlive the worker that built it — and it is also why a
/// daemon restart takes the pool with it, which the design accepts.
#[derive(Debug)]
struct PooledGuest {
    child: Child,
    /// False between the worker parking the child and the pool claiming it.
    /// Cleanup drops anything still false, so a machine the pool declined is
    /// never left running with nothing supervising it.
    is_claimed: bool,
}

#[derive(Debug, Default)]
pub(crate) struct HotPool {
    guests: Mutex<HashMap<String, PooledGuest>>,
}

impl PooledGuest {
    /// Whether the `tart run` child is still there. Holding the handle is what
    /// keeps the VM alive, so a child that already exited is a machine that is
    /// already gone.
    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl HotPool {
    /// Takes the guest's `tart run` child out of the worker's scope, before
    /// `run` returns and drops it. Unclaimed until the pool says otherwise.
    pub(crate) async fn park(&self, name: &VmName, child: Child) {
        self.guests.lock().await.insert(
            name.as_str().to_owned(),
            PooledGuest {
                child,
                is_claimed: false,
            },
        );
        tracing::debug!(vm_name = %name, "a finished allocation's guest is parked for the pool");
    }

    /// Marks a parked guest as the pool's. Returns false when nothing parked
    /// it, which means the machine is not this daemon's to keep.
    pub(crate) async fn claim(&self, name: &VmName) -> bool {
        match self.guests.lock().await.get_mut(name.as_str()) {
            Some(guest) => {
                guest.is_claimed = true;
                true
            }
            None => false,
        }
    }

    pub(crate) async fn is_claimed(&self, name: &VmName) -> bool {
        self.guests
            .lock()
            .await
            .get(name.as_str())
            .is_some_and(|guest| guest.is_claimed)
    }

    /// Whether the pool holds this machine *and* its process is still running.
    pub(crate) async fn is_holding(&self, name: &VmName) -> bool {
        self.guests
            .lock()
            .await
            .get_mut(name.as_str())
            .is_some_and(|guest| guest.is_claimed && guest.is_alive())
    }

    /// Drops a parked guest, which kills its VM. Returns whether one was held.
    pub(crate) async fn release(&self, name: &VmName) -> bool {
        let dropped = self.guests.lock().await.remove(name.as_str());
        if dropped.is_some() {
            tracing::debug!(vm_name = %name, "the pool released its hold on a guest");
        }
        dropped.is_some()
    }

    /// Drops a guest the pool never claimed. This is what stops a machine the
    /// pool declined from being left running with nothing supervising it.
    pub(crate) async fn release_unclaimed(&self, name: &VmName) -> bool {
        let mut guests = self.guests.lock().await;
        match guests.get(name.as_str()) {
            Some(guest) if !guest.is_claimed => {
                guests.remove(name.as_str());
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;

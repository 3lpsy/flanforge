use std::time::Duration;

use flanforge_config_model::SimulatorReset;
use flanforge_core::HotGuest;
use flanforge_identifiers::VmName;
use tokio_util::sync::CancellationToken;

use flanforge_manager::{CleanupBudget, HotReset, HotRetainRequest, WorkerError};
use flanforge_runtime::{
    GuestCapture, GuestCommand, GuestExit, GuestProgram, GuestSession, RECYCLE_CONTRACT_VERSION,
    RECYCLE_HELPER, RECYCLE_MAX_REPORT_BYTES, RecycleVerdict,
};

impl super::FlanForgeWorker {
    /// Reads a pool machine's address and joins it to the tailnet: the one
    /// readiness step a reused machine still owes before it registers. The
    /// machine keeps the key it booted with, so the same pin still applies.
    pub(super) async fn claim_hot(
        &self,
        name: &VmName,
        cancellation: &CancellationToken,
        boot_timeout: Duration,
    ) -> Result<GuestSession, WorkerError> {
        let deadline = tokio::time::Instant::now() + boot_timeout;
        // The manager just proved the machine live, so this reads an address
        // rather than waiting for a boot.
        let address = self.tart.address_of(name, boot_timeout).await?;
        let session = self.guest_session(name, &address)?;
        Self::phase(
            cancellation,
            deadline,
            "guest Tailscale bootstrap exceeded its timeout",
            self.job.ensure_tailscale_ready(&session),
        )
        .await
        .map_err(|error| WorkerError::guest_bootstrap(error.to_string()))?;
        Ok(session)
    }

    /// Takes a finished allocation's guest into the pool. The child was parked
    /// by `run`; this claims it and proves the machine came back clean.
    pub(super) async fn retain_hot(
        &self,
        request: HotRetainRequest<'_>,
    ) -> Result<(), WorkerError> {
        let name = &request.guest.vm_name;
        if !self.hot.claim(name).await {
            return Err(WorkerError::new(
                "this daemon does not hold the guest's process, so it cannot keep it",
            ));
        }
        if let Err(error) = self.reset_hot(request.guest, request.reset).await {
            // Dropping the hold kills the VM, which is the right outcome for a
            // machine that did not come back clean.
            self.hot.release(name).await;
            return Err(error);
        }
        Ok(())
    }

    /// Runs the recycle gate over a pool machine and reads its one verdict.
    ///
    /// The daemon runs one named command with a bounded timeout and reads one
    /// JSON line. Tart has no privileged channel, so this runs as the job
    /// account; the gate is written for that. It knows nothing about launchctl,
    /// simctl or dscl; the image does.
    pub(super) async fn reset_hot(
        &self,
        guest: &HotGuest,
        reset: HotReset,
    ) -> Result<(), WorkerError> {
        let budget = reset.budget;
        let address = self
            .tart
            .address_of(&guest.vm_name, budget.limit(Duration::from_secs(30)))
            .await?;
        let session = self.guest_session(&guest.vm_name, &address)?;
        let arguments = [
            "--simulator-reset".to_owned(),
            simulator_reset(reset).to_owned(),
        ];
        let command = GuestCommand::new(
            GuestProgram::Program {
                path: RECYCLE_HELPER,
                arguments: &arguments,
            },
            None,
            GuestCapture::Bounded(RECYCLE_MAX_REPORT_BYTES),
        )?;
        let output =
            tokio::time::timeout(budget.timeout(), self.job.channel().run(&session, &command))
                .await
                .map_err(|_| WorkerError::new("the recycle gate exceeded its timeout"))?
                .map_err(|error| {
                    WorkerError::new(format!("the recycle gate could not run: {error}"))
                })?;
        let GuestExit::Code(code) = output.exit() else {
            return Err(WorkerError::new(
                "the recycle gate was terminated by a signal",
            ));
        };
        if output.is_truncated() {
            return Err(WorkerError::new("the recycle verdict is oversized"));
        }
        let verdict = RecycleVerdict::parse(output.stdout(), RECYCLE_CONTRACT_VERSION)
            .map_err(|error| WorkerError::new(format!("{error} (gate exit {code})")))?;
        if code == 0 && verdict.is_clean() {
            let (account, uid) = verdict.account();
            tracing::info!(
                vm_name = %guest.vm_name,
                free_mb = verdict.free_mb(),
                skew_seconds = verdict.skew_seconds(),
                account,
                uid,
                "the recycle gate passed"
            );
            return Ok(());
        }
        Err(WorkerError::new(verdict.cause()))
    }

    /// A bounded liveness probe: the pool still holds the process, and the
    /// host still reports the machine running.
    pub(super) async fn is_hot_alive(&self, guest: &HotGuest) -> bool {
        self.hot.is_holding(&guest.vm_name).await && self.tart.is_running(&guest.vm_name).await
    }

    /// Destroys a pool machine. Dropping the hold kills the `tart run` child;
    /// the delete then collects the stopped VM's disk.
    pub(super) async fn evict_hot(
        &self,
        guest: &HotGuest,
        budget: CleanupBudget,
    ) -> Result<(), WorkerError> {
        self.tart.ensure_owned_name(&guest.vm_name)?;
        self.hot.release(&guest.vm_name).await;
        tokio::time::timeout(
            budget.timeout(),
            self.tart.remove_named(&guest.vm_name, "running"),
        )
        .await
        .map_err(|_| WorkerError::new("hot guest eviction exceeded its timeout"))??;
        self.forget_host_key(&guest.vm_name).await;
        Ok(())
    }
}

/// The reset the gate is asked for. One argument, so the daemon's allow-list
/// stays as narrow as the readiness helper's.
const fn simulator_reset(reset: HotReset) -> &'static str {
    match reset.simulator_reset {
        SimulatorReset::None => "none",
        SimulatorReset::Apps => "apps",
        SimulatorReset::Erase => "erase",
    }
}

#[cfg(test)]
mod tests;

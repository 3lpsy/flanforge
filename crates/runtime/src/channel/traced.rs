use std::{path::Path, sync::Arc, time::Duration};

use flanforge_manager::WorkerError;
use flanforge_trace_context::{Operation, Unit, note_exit_code};

use super::{GuestChannel, GuestCommand, GuestFileTransfer, GuestOutput, GuestProcess, GuestSpawn};
use crate::guest::GuestSession;

/// Puts one client span of the guest around each command, start and file install a channel
/// carries, whichever backend bound it. Only the step's kind rides on the span; the script,
/// its arguments and any secret never do.
#[derive(Debug)]
pub(crate) struct TracedChannel(pub(crate) Arc<dyn GuestChannel>);

/// The same for a file transport.
#[derive(Debug)]
pub(crate) struct TracedTransfer(pub(crate) Arc<dyn GuestFileTransfer>);

/// Wraps a channel so each of its steps is a span.
pub(crate) fn traced(channel: Arc<dyn GuestChannel>) -> Arc<dyn GuestChannel> {
    Arc::new(TracedChannel(channel))
}

pub(crate) fn traced_transfer(transfer: Arc<dyn GuestFileTransfer>) -> Arc<dyn GuestFileTransfer> {
    Arc::new(TracedTransfer(transfer))
}

/// What a failed step's closing line says. The error can carry guest output or a message
/// forwarded from the hypervisor, so it goes to the caller, which logs it, and never on the line.
const fn step_failed(_: &WorkerError) -> &'static str {
    "the guest step failed"
}

/// Runs one command and records how it exited on the step's span.
async fn command(
    run: impl Future<Output = Result<GuestOutput, WorkerError>>,
) -> Result<GuestOutput, WorkerError> {
    let output = run.await?;
    if let Some(code) = output.exit().code() {
        note_exit_code(code);
    }
    Ok(output)
}

#[async_trait::async_trait]
impl GuestChannel for TracedChannel {
    fn privileged_channel(&self) -> Result<Arc<dyn GuestChannel>, WorkerError> {
        self.0.privileged_channel().map(traced)
    }

    async fn ensure_ready(
        &self,
        session: &GuestSession,
        timeout: Duration,
    ) -> Result<(), WorkerError> {
        Unit::new(Operation::GuestCommand)
            .with_job("ready")
            .run_reported(self.0.ensure_ready(session, timeout), step_failed)
            .await
    }

    async fn run(
        &self,
        session: &GuestSession,
        command: &GuestCommand<'_>,
    ) -> Result<GuestOutput, WorkerError> {
        Unit::new(Operation::GuestCommand)
            .with_job("run")
            .run_reported(self::command(self.0.run(session, command)), step_failed)
            .await
    }

    async fn spawn(
        &self,
        session: &GuestSession,
        spawn: &GuestSpawn<'_>,
    ) -> Result<Box<dyn GuestProcess>, WorkerError> {
        Unit::new(Operation::GuestSpawn)
            .run_reported(self.0.spawn(session, spawn), step_failed)
            .await
    }

    async fn run_privileged(
        &self,
        session: &GuestSession,
        command: &GuestCommand<'_>,
    ) -> Result<GuestOutput, WorkerError> {
        Unit::new(Operation::GuestCommand)
            .with_job("run_privileged")
            .run_reported(
                self::command(self.0.run_privileged(session, command)),
                step_failed,
            )
            .await
    }
}

#[async_trait::async_trait]
impl GuestFileTransfer for TracedTransfer {
    fn privileged_transfer(&self) -> Result<Arc<dyn GuestFileTransfer>, WorkerError> {
        self.0.privileged_transfer().map(traced_transfer)
    }

    async fn install_file(
        &self,
        session: &GuestSession,
        source: &Path,
        destination: &Path,
    ) -> Result<(), WorkerError> {
        Unit::new(Operation::GuestInstall)
            .run_reported(
                self.0.install_file(session, source, destination),
                step_failed,
            )
            .await
    }
}

mod channel;
mod guest;
mod job;
mod recycle;
mod supervisor;

pub use channel::{
    GuestCapture, GuestChannel, GuestCommand, GuestExit, GuestFileTransfer, GuestOutput,
    GuestProcess, GuestProgram, GuestSecret, GuestSpawn,
};
pub use guest::{
    GuestControl, GuestSession, REGENERATION_SENTINEL, RunnerLog, RunnerSpawn, SshChannel,
    retention_marker_script, shell_quote, temporary_guest_paths, temporary_guest_patterns,
};
pub use job::{GuestJob, RunnerDelivery, RunnerRegistration, StartedRunner};
pub use recycle::{
    RECYCLE_CONTRACT_VERSION, RECYCLE_HELPER, RECYCLE_MAX_REPORT_BYTES, RecycleGate, RecycleVerdict,
};

#[cfg(feature = "test-support")]
#[doc(hidden)]
pub use guest::{runner_script_with_token_template, ssh_process_for_test};

#[cfg(feature = "test-support")]
#[doc(hidden)]
pub use supervisor::SupervisionWindow;

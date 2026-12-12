mod bootstrap;
mod forgejo;
mod managed;
mod open;
mod reconciler;
mod report;
mod run;
mod signals;
mod surfaces;
mod tasks;

pub(crate) use run::{DaemonExit, EXIT_OK, run_daemon};
#[cfg(test)]
pub(crate) use run::{EXIT_INCOMPLETE_SHUTDOWN, stop_exit_status};

#[cfg(test)]
mod tests;

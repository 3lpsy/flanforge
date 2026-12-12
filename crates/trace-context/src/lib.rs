//! The vocabulary of traced units and the context that carries them. No provider is installed
//! here; `flanforge-telemetry` decides at runtime whether spans go anywhere.

mod carried;
mod closing;
mod identity;
mod note;
mod operation;
mod outbound;
mod parent;
mod query;
mod statements;
mod unit;

#[cfg(test)]
mod tests;

pub use carried::{Carried, in_current_context, in_current_context_blocking};
pub use closing::{set_slow_outbound_threshold, slow_outbound_threshold};
pub use identity::{TraceIdentity, current_identity};
pub use note::{
    ALLOCATION_ATTRIBUTE, ATTEMPT_ATTRIBUTE, RUN_ATTRIBUTE, is_allocation_id, is_plain_id,
    note_allocation,
};
pub use operation::{DESTINATIONS, Operation, SCOPE};
pub use outbound::{
    DESTINATION_ATTRIBUTE, EXIT_CODE_ATTRIBUTE, ITEMS_ATTRIBUTE, MAX_ITEMS, MAX_RESENDS,
    RESEND_ATTRIBUTE, STATUS_ATTRIBUTE, note_exit_code, note_items, note_peer, note_resends,
    note_status, note_upstream_code,
};
pub use parent::{parent, parse_parent};
pub use query::{DATABASE_QUERY, database_query, set_slow_query_threshold, slow_query_threshold};
pub use statements::{STATEMENTS_ATTRIBUTE, Statements, count_statements, note_statements};
pub use unit::{JOB_ATTRIBUTE, Unit, operation, operation_cancellable, operation_result};

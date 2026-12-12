use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use opentelemetry::context::FutureExt;
use opentelemetry::trace::TraceContextExt;
use opentelemetry::{Context, KeyValue};

/// What a unit of work asked of its databases: how many statements and how long they took.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Statements {
    pub count: u64,
    pub elapsed: Duration,
}

impl Statements {
    #[must_use]
    pub fn elapsed_ms(&self) -> u64 {
        u64::try_from(self.elapsed.as_millis()).unwrap_or(u64::MAX)
    }
}

/// The running totals of one `count_statements` scope, carried in the trace context.
#[derive(Debug, Default)]
struct Tally {
    count: AtomicU64,
    nanos: AtomicU64,
}

impl Tally {
    fn add(&self, statements: Statements) {
        let nanos = u64::try_from(statements.elapsed.as_nanos()).unwrap_or(u64::MAX);
        self.count.fetch_add(statements.count, Ordering::Relaxed);
        self.nanos.fetch_add(nanos, Ordering::Relaxed);
    }

    fn totals(&self) -> Statements {
        Statements {
            count: self.count.load(Ordering::Relaxed),
            elapsed: Duration::from_nanos(self.nanos.load(Ordering::Relaxed)),
        }
    }
}

#[derive(Clone)]
struct Handle(Arc<Tally>);

/// Counts one finished statement for the scope the current task runs in, if any.
pub(crate) fn count_statement(elapsed: Duration) {
    if let Some(Handle(tally)) = Context::current().get::<Handle>() {
        tally.add(Statements { count: 1, elapsed });
    }
}

/// Runs a unit and reports the statements it ran, on either database. A scope inside another
/// adds its totals to the outer one when it ends, so a request's count holds its units'.
pub async fn count_statements<F: Future>(future: F) -> (F::Output, Statements) {
    let outer = Context::current();
    let tally = Arc::new(Tally::default());
    let inner = outer.with_value(Handle(tally.clone()));
    let output = future.with_context(inner).await;
    let totals = tally.totals();
    if let Some(Handle(parent)) = outer.get::<Handle>() {
        parent.add(totals);
    }
    (output, totals)
}

/// How many statements a request or a unit ran: a count, never a statement.
pub const STATEMENTS_ATTRIBUTE: &str = "flanforge.db.statements";

pub(crate) fn set_statements(context: &Context, statements: Statements) {
    let count = i64::try_from(statements.count).unwrap_or(i64::MAX);
    context
        .span()
        .set_attribute(KeyValue::new(STATEMENTS_ATTRIBUTE, count));
}

/// Puts the count on the span of the request being answered.
pub fn note_statements(statements: Statements) {
    set_statements(&Context::current(), statements);
}

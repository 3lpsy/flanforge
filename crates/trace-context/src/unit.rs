use std::fmt::Display;
use std::future::Future;
use std::sync::Arc;

use opentelemetry::context::FutureExt;
use opentelemetry::trace::{SpanKind, TraceContextExt, Tracer};
use opentelemetry::{Context, KeyValue, global};
use tracing::Instrument;

use crate::closing::Completion;
use crate::note::{ALLOCATION_ATTRIBUTE, ATTEMPT_ATTRIBUTE, RUN_ATTRIBUTE, is_plain_id};
use crate::operation::{Operation, SCOPE};
use crate::outbound::{DESTINATION_ATTRIBUTE, Noted, NotedHandle};
use crate::statements::count_statements;

/// The background job or backend step a unit ran for, such as `tart` or `libvirt`.
pub const JOB_ATTRIBUTE: &str = "flanforge.job";

/// One traced unit of work: a span named by its `Operation`, with at most the attributes
/// below. A value that is not a plain id is left out.
#[derive(Debug, Clone)]
pub struct Unit {
    operation: Operation,
    attributes: Vec<KeyValue>,
    /// What the unit's log lines carry besides `op`.
    allocation_id: Option<String>,
}

impl Unit {
    #[must_use]
    pub fn new(operation: Operation) -> Self {
        Self {
            operation,
            attributes: Vec::new(),
            allocation_id: None,
        }
    }

    /// The allocation the unit works for. A nil id names nothing and is left out.
    #[must_use]
    pub fn with_allocation(mut self, id: uuid::Uuid) -> Self {
        if !id.is_nil() {
            let id = id.to_string();
            self.attributes
                .push(KeyValue::new(ALLOCATION_ATTRIBUTE, id.clone()));
            self.allocation_id = Some(id);
        }
        self
    }

    /// The Forgejo run and attempt an allocation serves; zero or out of range is left out.
    #[must_use]
    pub fn with_ci_run(mut self, run_id: u64, attempt: u32) -> Self {
        if let Ok(run_id) = i64::try_from(run_id)
            && run_id > 0
        {
            self.attributes.push(KeyValue::new(RUN_ATTRIBUTE, run_id));
        }
        if attempt > 0 {
            self.attributes
                .push(KeyValue::new(ATTEMPT_ATTRIBUTE, i64::from(attempt)));
        }
        self
    }

    #[must_use]
    pub fn with_job(mut self, job: &'static str) -> Self {
        if is_plain_id(job) {
            self.attributes.push(KeyValue::new(JOB_ATTRIBUTE, job));
        }
        self
    }

    /// The `tracing` span every line inside the unit inherits its fields from.
    fn local_span(&self, context: &Context) -> tracing::Span {
        let local = tracing::info_span!(
            "operation",
            op = self.operation.name(),
            trace_id = tracing::field::Empty,
            allocation_id = tracing::field::Empty,
        );
        let span = context.span();
        let ids = span.span_context();
        if ids.is_valid() {
            local.record("trace_id", ids.trace_id().to_string().as_str());
        }
        if let Some(allocation_id) = &self.allocation_id {
            local.record("allocation_id", allocation_id.as_str());
        }
        local
    }

    fn start(&self) -> Completion {
        let tracer = global::tracer(SCOPE);
        let kind = if self.operation.is_outbound() {
            SpanKind::Client
        } else {
            SpanKind::Internal
        };
        let mut attributes = self.attributes.clone();
        if let Some(destination) = self.operation.destination() {
            attributes.push(KeyValue::new(DESTINATION_ATTRIBUTE, destination));
        }
        let span = tracer
            .span_builder(self.operation.name())
            .with_kind(kind)
            .with_attributes(attributes)
            .start(&tracer);
        let mut context = Context::current_with_span(span);
        let noted = self
            .operation
            .is_outbound()
            .then(|| Arc::new(Noted::default()));
        if let Some(noted) = &noted {
            context = context.with_value(NotedHandle(Arc::clone(noted)));
        }
        let local = self.local_span(&context);
        Completion::new(self.operation, context, local, noted)
    }

    /// Runs a unit that cannot fail. The work is boxed at once: wrapped by value, a large
    /// future would be carried several times over in its caller's.
    pub fn run<F: Future>(self, future: F) -> impl Future<Output = F::Output> {
        let future = Box::pin(future);
        async move {
            let completion = self.start();
            let counted = count_statements(future).with_context(completion.context.clone());
            let (output, db) = counted.instrument(completion.local.clone()).await;
            completion.finish(None, db);
            output
        }
    }

    /// Runs a unit whose `Err` marks the span failed and is said on the unit's line. Boxed
    /// as `run` boxes.
    ///
    /// # Errors
    ///
    /// Returns the unit's own error unchanged.
    pub fn run_result<F, T, E>(self, future: F) -> impl Future<Output = Result<T, E>>
    where
        F: Future<Output = Result<T, E>>,
        E: Display,
    {
        let future = Box::pin(future);
        async move {
            let completion = self.start();
            let counted = count_statements(future).with_context(completion.context.clone());
            let (result, db) = counted.instrument(completion.local.clone()).await;
            // The alternate form keeps the causes of an error type that prints them.
            let error = result.as_ref().err().map(|error| format!("{error:#}"));
            completion.finish(error.as_deref(), db);
            result
        }
    }

    /// As `run_result`, but the closing line says only `reason(&error)`: for an error whose
    /// text can hold a path, an address or a peer's own words.
    ///
    /// # Errors
    ///
    /// Returns the unit's own error unchanged.
    pub fn run_reported<F, T, E>(
        self,
        future: F,
        reason: fn(&E) -> &'static str,
    ) -> impl Future<Output = Result<T, E>>
    where
        F: Future<Output = Result<T, E>>,
    {
        let future = Box::pin(future);
        async move {
            let completion = self.start();
            let counted = count_statements(future).with_context(completion.context.clone());
            let (result, db) = counted.instrument(completion.local.clone()).await;
            completion.finish(result.as_ref().err().map(reason), db);
            result
        }
    }

    /// As `run_result`, except that an `Err` returned once `is_cancelled()` holds ends the unit
    /// cancelled: called off is not failed.
    ///
    /// # Errors
    ///
    /// Returns the unit's own error unchanged.
    pub fn run_cancellable<F, T, E>(
        self,
        is_cancelled: impl Fn() -> bool,
        future: F,
    ) -> impl Future<Output = Result<T, E>>
    where
        F: Future<Output = Result<T, E>>,
        E: Display,
    {
        let future = Box::pin(future);
        async move {
            let completion = self.start();
            let counted = count_statements(future).with_context(completion.context.clone());
            let (result, db) = counted.instrument(completion.local.clone()).await;
            match &result {
                Err(_) if is_cancelled() => completion.finish_cancelled(db),
                Err(error) => completion.finish(Some(&format!("{error:#}")), db),
                Ok(_) => completion.finish(None, db),
            }
            result
        }
    }
}

/// A span around work that can be called off from outside: an `Err` once `is_cancelled()` holds ends
/// it cancelled, any other `Err` failed.
///
/// # Errors
///
/// Returns the unit's own error unchanged.
pub fn operation_cancellable<F, T, E>(
    name: Operation,
    is_cancelled: impl Fn() -> bool,
    future: F,
) -> impl Future<Output = Result<T, E>>
where
    F: Future<Output = Result<T, E>>,
    E: Display,
{
    Unit::new(name).run_cancellable(is_cancelled, future)
}

/// A span around a unit that cannot fail.
pub fn operation<F: Future>(name: Operation, future: F) -> impl Future<Output = F::Output> {
    Unit::new(name).run(future)
}

/// A span around a unit; `Err` marks it failed.
///
/// # Errors
///
/// Returns the unit's own error unchanged.
pub fn operation_result<F, T, E>(name: Operation, future: F) -> impl Future<Output = Result<T, E>>
where
    F: Future<Output = Result<T, E>>,
    E: Display,
{
    Unit::new(name).run_result(future)
}

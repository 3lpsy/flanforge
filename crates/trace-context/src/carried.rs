use std::future::Future;

use opentelemetry::Context;
use opentelemetry::context::FutureExt;
use tracing::Instrument;

/// The current trace context and `tracing` span, held for work that runs later or elsewhere,
/// such as a teardown a guard spawns after its task was aborted.
#[derive(Debug, Clone)]
pub struct Carried {
    context: Context,
    local: tracing::Span,
}

impl Carried {
    /// Takes the current context for `run`.
    #[must_use]
    pub fn current() -> Self {
        Self {
            context: Context::current(),
            local: tracing::Span::current(),
        }
    }

    /// Runs a future in the carried context, so its spans and log lines stay in that trace.
    pub fn run<F: Future>(
        self,
        future: F,
    ) -> tracing::instrument::Instrumented<opentelemetry::context::WithContext<F>> {
        future.with_context(self.context).instrument(self.local)
    }
}

/// Keeps the current trace context and `tracing` span on a future that is spawned or polled
/// elsewhere.
pub fn in_current_context<F: Future>(
    future: F,
) -> tracing::instrument::Instrumented<opentelemetry::context::WithContext<F>> {
    Carried::current().run(future)
}

/// Keeps the current trace context, and the log span that carries its fields, on work handed to
/// a blocking thread (`spawn_blocking`), which inherits neither.
pub fn in_current_context_blocking<F: FnOnce() -> R, R>(work: F) -> impl FnOnce() -> R {
    let context = Context::current();
    let span = tracing::Span::current();
    move || {
        let _attached = context.attach();
        let _entered = span.enter();
        work()
    }
}

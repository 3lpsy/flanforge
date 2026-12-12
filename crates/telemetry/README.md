# flanforge-telemetry

Optional export of the daemon's traces to an OTLP/HTTP collector, in the shape the sibling projects use.
With `telemetry.tracing.enabled = false` (the default) nothing here runs: no provider, no thread, no
client, and the header file is never opened. The CLI never starts it.

- `TracingRuntime::new(settings, version, revision)`: validates the settings, reads the private header
  file, starts the exporter thread and installs the global provider. `shutdown()` flushes within five
  seconds; dropping it does the same.
- `trace_request`: the axum middleware, layered once at each surface's root. One `http.request.handle`
  server span per request, continued from a valid `traceparent`, answered with the span's own
  `traceparent` header. `/healthz` is the one path left out.
- `processor`: a queue of 256 spans sent in batches of 32. A full queue drops spans and counts them
  (`TracingRuntime::statistics`); it never blocks a request.
- `executor`: one worker thread kept running between exports, so a pooled connection the collector
  closed while idle is noticed and replaced instead of failing the next batch.
- `transport`: HTTPS only, protobuf, no redirects, no proxy, two-second timeouts.
- `outage`: a collector that stops taking batches is one `Telemetry export failed` warning at the 1st,
  2nd, 4th... failed batch, with the collector's host and the reason, and one `Telemetry export
  recovered` line when it takes one again.
- `policy`: the allow-list. A span leaves only if its scope is `flanforge.explicit`, its name is
  `http.request.handle`, `database.query` or an `Operation`'s, and every attribute is one of: method,
  route template, status, `error.type`, `db.system.name`, the allocation id, the CI run id and attempt,
  the job or subcommand, the kind of destination of an outbound call, its resend count, its item count
  and the statement count. Events and links are dropped. A token, a VM name, a repository, a path or
  an argv has no attribute to travel in.

Settings are `[telemetry.tracing]` in `config.example.toml`; `docs/TRACING.md` says what a deployment
sets.

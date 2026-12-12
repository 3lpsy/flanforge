# flanforge-trace-context

Names the units of work worth a span and carries their trace context across asynchronous work. It
installs no provider, exporter, worker or network client: until `flanforge-telemetry` does, every span
here is a no-op and only the `tracing` side remains.

- `Operation`: the fixed vocabulary (`allocation.lifecycle`, `job.run`, `worker.sweep`,
  `libvirt.helper`, ...). A span's name is always one of these, never text from a request or a guest.
- `operation(name, future)` and `operation_result(name, future)`: one span around a unit. The second
  marks the span failed when the unit returns `Err`. A unit dropped before it ends is marked cancelled.
  `operation_cancellable(name, is_cancelled, future)` marks an `Err` cancelled, not failed, once
  `is_cancelled()` holds, for work an allocation's cancellation calls off.
- `Unit::new(name).with_allocation(..).with_ci_run(..).with_job(..)`: the same with the
  attributes a span may carry. Values are checked: a UUID, a positive number or a fixed name, never
  free text.
- An outbound unit (`Operation::destination`: `forgejo`, `openid`, `release`, `hypervisor`, `guest`,
  `host`) is a client span that names its destination's kind, never its host. Inside it `note_status(code)`,
  `note_resends(count)`, `note_peer(host, path)` and `note_upstream_code(code)` record what its one
  closing line says: `outbound call finished` at debug, or a warning when it failed, was answered
  outside 2xx, was dropped or took longer than `set_slow_outbound_threshold`.
- Each unit also opens a `tracing` span with `op` and, when known, `trace_id` and `allocation_id`, so
  every line logged inside carries them. Work inside the process logs one `debug` line with its
  `elapsed_ms` when it ends.
- `note_items(count)`: how many things the current unit handled, such as the machines a sweep deleted.
- `parent(headers)`: the validated W3C `traceparent` of a request, without baggage.
- `current_identity()`: the trace and span ids of the current context, for log lines.
- `database_query(elapsed)`: a `database.query` span under the current one, and a warning with no
  statement in it when the query took longer than `set_slow_query_threshold`.
- `count_statements(future)`: how many statements the unit ran and how long they took, carried in the
  trace context; a scope adds its totals to the one around it.
- `note_allocation(id)`: which allocation a request addresses, on the request's span.

Never pass a token, a script, an argv, a VM name or a repository to anything here.

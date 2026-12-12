# Server tracing

The Linux and Darwin daemons share runtime-only OpenTelemetry tracing. Products start and function with
`telemetry.tracing.enabled = false`. Enabling it requires a host-managed config change and restart.
The CLI and helper commands do not initialize the exporter. No image, template or public build enables it.

The full HTTPS OTLP/protobuf endpoint and optional JSON `headers_file` are deployment inputs. Header files
must be regular files of at most 8192 bytes; Unix world permissions are refused, while service-group access
is allowed. Duplicate, control-bearing and transport headers are rejected. Header values never enter
telemetry diagnostics. The exporter disables redirects and ambient proxies and validates TLS certificates.
The host must already have its normal authorized route to the telemetry service.

Spans cover every class of work the daemon does, each named by a fixed operation:

- Requests: `http.request.handle` for every operator, allocation, update, provisioning and web UI route,
  labelled with the matched route template or `unmatched`. Only `/healthz` is skipped. A route addressing one
  allocation adds its validated ID. A server-sent event stream's span ends when its head is sent, so a tab
  closing it hours later is no error. An incoming `traceparent` is continued only from a peer on loopback,
  the TLS front in each deployment; a runner or browser reaching the daemon directly starts a new trace.
  The front relays whatever its own client sent, so it should drop `traceparent` from callers it does
  not trust.
- Allocations: `allocation.lifecycle` (the worker's whole life), `allocation.admission`, `allocation.cancel`,
  `warm.select`, `hot.ready`, `hot.release`, `guest.prepare`, `runner.register`, `job.wait`, `job.run`,
  `warm.capture` and `allocation.cleanup`. Work an allocation's cancellation calls off ends `cancelled`,
  not failed; a capture whose outcome is failed is a failed span.
- Loops and timers: `worker.sweep` (the reaper and the operator's reap, with the planned count in
  `flanforge.items`), `worker.config_reload` (a live-file change, not the idle poll), `worker.managed_config`
  (a reload-triggered managed pass), `worker.hot_drain` (a reload's hot-pool drain),
  `worker.forgejo_readiness` and `daemon.shutdown`. Each is failed when its work failed.
- Startup and updates: `startup.recovery`, `startup.migrations`, `startup.image_import`, `update.check` and
  `update.stage`.
- Outbound calls are client spans carrying `flanforge.destination`: `forgejo` (`forgejo.request`,
  `forgejo.register`), `openid` (`oidc.discovery`, `oidc.jwks`, `oidc.token`), `release`
  (`release.fetch`), `hypervisor` (`tart.command`, `libvirt.helper`, `qemu_img.inspect`), `guest`
  (`guest.command`, `guest.spawn`, `guest.install`). Tart and libvirt helper spans name the subcommand in
  `flanforge.job`; a guest command names only its kind. `host` (`host.codesign`, `host.version_probe`) is
  the tooling an update runs to verify a staged binary.
- Database: `database.query` for each SQLite statement, and `flanforge.db.statements` on the request span.

Each operation logs one closing line on its local span, which carries `trace_id`, `op` and, where known,
`allocation_id`, so text logs join their trace too. An outbound call logs failures, cancellations and calls
slower than `logging.slow_outbound_ms`; a statement slower than `logging.slow_query_ms` logs a warning.
A failing exporter logs one warning on the 1st, 2nd, 4th, 8th... failed batch and one line when exports
recover. Each `telemetry.tracing` key may also be set as `FLANFORGE_TRACING_<KEY>`, such as
`FLANFORGE_TRACING_SAMPLE_RATE`; setting both that and the `FLANFORGE__TELEMETRY__TRACING__<KEY>` form is an
error.

Allocation UUIDs and positive numeric run/attempt identifiers may correlate the worker lifetime. No VM name,
profile/repository name, source path, raw URL, argv, token, free-form error, event or baggage is exported.
Dependency tracing never injects context into guest commands or unapproved upstreams.

The exporter admits only its explicit instrumentation scope, static operation names and safe attributes.
It keeps a 256-span queue, batches at most 32 spans, bounds each export to two seconds and shutdown to five
seconds. Numeric counters distinguish exported, failed, dropped, pending and shutdown-timeout outcomes.
Shutdown does not join an unbounded worker. One already-running OS resolver lookup may finish later;
cancelled replacement lookups cannot queue additional native resolver tasks. Sampling is a local finite
ratio and is independent of remote sampled flags.

`logging.format = "json"` preserves the existing local log fields and adds lowercase canonical `trace_id`
and `span_id` plus numeric `trace_flags` only while context is active. Text remains the default; the local
log hub and file rotation behavior stay in place. Existing log collectors choose which JSON input to ship.
This does not export arbitrary local logging fields as span attributes. Spans carry the 40-character build
revision from `FLANFORGE_SOURCE_REVISION` at compile time, or else the shared build's `FORGE_CI_SOURCE_REVISION`;
a malformed or absent value is omitted (released builds omit it, and their version identifies them).

Qualification must compile the complete daemon and WASM UI, run the existing authentication/allocation and
browser journeys, and exercise the exact packaged Linux and Darwin binaries. A synthetic allocation should
join browser resource, request, worker/dependency spans and a JSON log at the same release. Source tests do
not establish real host, TLS/ingestion, simulator or packaged-runtime proof. Disable runtime tracing and
restart the daemon to stop exports without changing product traffic.

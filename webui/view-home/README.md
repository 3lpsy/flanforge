# flanforge-webui-view-home

The dashboard at `/`. wasm only.

- Runtime health and backend, capacity against the configured ceilings,
  pending restarts, config advisories and the last reaper sweep, refetched
  from `GET /api/v1/status` every five seconds.
- The shared warm-image table, updated in place after a reap.

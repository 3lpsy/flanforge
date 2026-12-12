# flanforge-ui-fixtures

Emits deterministic `uishot` JSON fixture bundles built directly from `flanforge-wire` DTOs so local
web UI previews and screenshot captures run against the compiled WASM bundle without a live daemon.

## CLI

```text
flanforge-ui-fixtures --list              # print scenario names, one per line
flanforge-ui-fixtures --scenario <name>   # print one scenario as JSON
flanforge-ui-fixtures [--all]             # print the full schema v1 fixture bundle
```

## Scenarios

- `default`: signed-in operator with healthy libvirt runtime, active and failed allocations, hot
  guests, warm images, events, writable configuration with editable/managed/retiring profiles,
  users, and live SSE streams.
- `degraded`: signed-in operator with degraded runtime health, restart-pending banners, advisories,
  quarantined warm images, log stream gap markers, and a read-only managed configuration.
- `unavailable`: signed-in operator with unavailable runtime health and hidden host capacity.
- `public-readonly`: anonymous viewer on a public read-only deployment with admin routes returning
  401.
- `empty`: signed-in operator with no active allocations, hot guests, warm images, events, or
  configured profiles.
- `signed-out`: unauthenticated viewer (`meta.user = None`) with protected routes returning 401.
- `needs-bootstrap`: fresh private deployment with `needs_bootstrap = true` and no SSO.
- `oidc-only`: private deployment with OIDC SSO enabled and local authdb disabled.
- `no-auth`: private deployment with neither authdb nor OIDC enabled.
- `error`: signed-in operator whose data endpoints return 503 unavailable.
- `bootstrap-error`: daemon unreachable during initial `/api/v1/meta` bootstrap (503).

## Callers

- `forge-ci uishot` (`webui/shots.toml`) and local preview tooling.
- Unit tests verifying every scenario serializes cleanly from `flanforge-wire` types.

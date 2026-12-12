# flanforge-webui-routes

Axum glue for the web UI: identity middleware, the tier guards, CSRF, the
`/api/v1` route functions and the embedded `/ui` asset server. Which route
sits in which tier is assembled in `flanforge-router`.

- `attach_identity` resolves the session cookie on every `/api/v1` request,
  never on `/ui` assets. It checks every presented cookie value, and a store
  failure reads as signed out.
- `require_read` admits a signed-in caller, or anyone while
  `webui.public_read_only` is on, read per request from the reloadable config.
  `require_auth` guards the mutating tier, which also holds the sensitive
  reads (logs, configuration, accounts): signed in or 401, never a redirect.
- `ensure_csrf` over the mutating tier: the `x-flanforge-webui` header must
  be present, and an `Origin` that disagrees with `Host` is refused.
  `SameSite=Strict` cookies are the first wall.
- Route functions (`actions`, `config`, `meta`, `oidc`, `session`, `state`,
  `users`) take `flanforge-extractors` types, call `flanforge-handlers` and
  map a `WebuiFault` to one status through `fault_response`.
- SSE: `allocation_stream`, `events_stream` and `logs_stream` (mutating tier
  only). Streams hold at most a quarter of the listener's connection permits,
  and their keep-alive stays under the listener's 10 s write deadline.
- `assets_router` serves the bundle `build.rs` embeds from `webui/dist`. A
  build without a bundle still compiles and `/ui` answers 503;
  `webui.dev_dist_dir` reads from disk instead, refusing traversal first.

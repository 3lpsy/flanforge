# Browser RUM

The web UI can send real-user monitoring (RUM) to an [OpenObserve](https://openobserve.ai) organization: page views,
errors, failed or slow requests and clicks. RUM is off unless the server's configuration turns it on. No build, image
or default config carries a setting that does.

## Settings

`[webui.rum]` in the configuration file, `FLANFORGE__WEBUI__RUM__<KEY>` in the environment, or
`--set webui.rum.<key>=<value>`, like every other key ([crates/config/README.md](../crates/config/README.md)).
They are restart-only and never editable from the web UI. A malformed value is refused with the key named, and an
unknown key in the table is an error.

| Key | Default | Rule |
|---|---|---|
| `enabled` | `false` | every key below is ignored while false |
| `organization` | none, required when enabled | 1-64 of `A-Z a-z 0-9 _ -` |
| `client_token` | none, required when enabled | 1-128 of `A-Z a-z 0-9 _ -`; public, see below |
| `site` | empty: the page's own origin | a host with an optional port, no scheme or path; the SDK always posts HTTPS |
| `service` | `flanforge` | 1-64 of `a-z 0-9 . _ -`, starting alphanumeric |
| `env` | `production` | same rule as `service` |
| `session_sample_rate` | `100` | integer, 0 to 100 |

The startup log prints `rum: off` or `rum: on, site <self or host>, organization <org>`, never the token. The
settings ride on `GET /api/v1/meta` only for a signed-in caller, even when `webui.public_read_only` opens the state
views to everyone. Signing out denies new collection before the session changes. The supported SDK consent API may flush
previously captured or in-flight events; it cannot purge or recall them.

## Where events go

- **Through a relay.** Leave `site` empty. The SDK posts to `https://<page host>/rum/v1/<organization>/rum`, and a
  reverse proxy in front of the daemon forwards that path to OpenObserve, adding a real token on the way. The
  `client_token` can then be a placeholder the proxy replaces.
- **Directly.** Set `site` to OpenObserve's host. Use the RUM token of a dedicated OpenObserve user, never root's,
  which is valid for every organization, and add the app's origin to OpenObserve's `ZO_CORS_ALLOWED_ORIGINS`. The SDK
  sends the token in the `o2-api-key` query parameter, which OpenObserve does not store. With `site` set, the daemon
  adds `https://<site>` to the page's `connect-src`.

`client_token` is public: every signed-in viewer can read it. A RUM token can only write to OpenObserve's RUM ingest
routes and reads nothing.

## What leaves the page

When RUM is on it sends what identifies a bug. The exceptions are credentials, session tokens and GPS coordinates,
which `rum_redact` in `webui/rum/src/rum.js` redacts in every event before it leaves the page.

- Views, requests and error text keep their full URL with path ids and query. A value under a credential's name
  (`token`, `secret`, `password`, `auth`, `session`, `cookie`, `signature`, `sig`, `csrf`, API keys, and `code` and
  `state` in a URL) becomes `[redacted]`, as do `Authorization`, `Cookie` and `Set-Cookie` header lines, `Bearer` and
  `Basic` values, JWTs, Vault (`hvs.`) and ntfy (`tk_`) tokens, sibling apps' API keys (`lfg_`, `fgb_`) and the user
  part of a URL.
- A coordinate's value (`lat`, `lon`, `latitude`, `coordinates`, a `location` holding a pair, or a precise lat/lon
  pair in free text) becomes `[redacted]`; its key, line and event stay.
- The account's numeric id as `usr.id`, never a username or email.
- Errors with their real message and stack, and in `context`: `error_kind` (`server`, `transport`, `local`, `panic`
  or `uncaught`), `http_status`, `http_method`, `url`, `route` (the request's route template), `server_error` (the
  response body, up to 2048 characters), `error_target` and `source_file`, `source_line`, `source_column`. Rust
  `error!` events send their formatted message and fields; panics send their message and location. Console copies
  of those are dropped. An error whose `causes` hold a credential or coordinates is re-sent redacted, with its causes
  in `context.causes`. Errors group by kind and route, method and status, or by throw site, never by message.
- Requests only when they failed (status 0 or at least 400, aborts excluded) or took at least a second, so status
  polls stay out; the log and event streams only when they fail.
- Clicks, named by the nearest `data-rum-action` attribute, else by the element's text. Typed input stays masked.

Session replay and the SDK's own telemetry are off. The SDK keeps its session in `localStorage` (`_oo_s_v2`) and sets
no cookie. WebSocket traffic is never recorded.

## The SDK

`webui/rum/rum-sdk.toml` pins `@openobserve/browser-rum` 0.4.3 by the SHA-256 of its npm tarball and of the two files
the build takes from it. `just cargo-ui-build` runs `webui/rum/fetch-rum-sdk.sh`, which downloads the tarball over HTTPS
from `npm_config_registry` (no default: unset stops the build), refuses any other bytes and writes
`webui/dist/vendor/openobserve-rum.js` with its Apache-2.0 licence beside it; the daemon embeds both and serves the
bundle at `/ui/vendor/openobserve-rum.js`. The bundle is never committed.

## Context and source identity

Only opted-in same-origin HTTPS API calls propagate W3C context, without baggage or credentials.
The session owner invalidates pending metadata reads before login/logout and checks their generation after
awaiting a response. OIDC navigation blocks older metadata adoption until the new page starts.
Session replay remains zero. A compiled `FORGE_CI_SOURCE_REVISION` identifies client/server source independently;
when absent it is omitted, never inferred from the peer's revision. Released builds omit it: their
version identifies them. See [server tracing](TRACING.md).

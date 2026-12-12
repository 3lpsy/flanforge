# flanforge-webui-provider-session

The bootstrap-session context every screen reads. wasm only.

- `SessionProvider` (and `provide`) reads `use_api()`, fetches `GET /api/v1/meta` once, and keeps
  it in context; `use_session` reads it. The navbar, the auth guard and auth-aware widgets
  all decide from the same document.
- `begin_auth_change` and `begin_redirect` stop older meta responses from
  landing once a login, logout or OIDC redirect has begun. The rule itself,
  `SessionGate`, is plain Rust and tested on the host.
- Applies or clears the server's RUM settings as the identity changes; RUM
  stays off unless the server's runtime config turns it on.

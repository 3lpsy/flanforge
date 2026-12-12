# flanforge-provisioning-routes

Axum glue for the provisioning API, `/v1/provisioning`, which a declarative
client (an OpenTofu provider, a CI job) uses to set what a daemon serves over
the network, with no host shell. `flanforge-router` assembles it; the daemon
mounts it only when `server.provisioning_token_file` is set.

- `ensure_provisioning_token` guards the whole surface: exactly one
  `Authorization: Bearer` header carrying the token, compared without an early
  exit. There is no anonymous route and no session or cookie path.
- Route functions take `flanforge-extractors` bodies, call
  `flanforge-handlers::provisioning` and map a `WebuiFault` through
  `fault_response`, so a refusal reads as it does in the web UI.

| Route | Does |
| --- | --- |
| `GET /v1/provisioning/daemon` | version and backend |
| `GET`, `PATCH /v1/provisioning/settings` | the configuration view; set allowlisted keys, `null` clears |
| `GET`, `PUT`, `DELETE /v1/provisioning/profiles/{name}` | one whole profile, read resolved |
| `GET /v1/provisioning/accounts`, `PUT`, `DELETE .../{username}` | password accounts |
| `GET /v1/provisioning/registration-tokens`, `PUT`, `DELETE .../{owner}/{name}` | runner registration tokens; reads name repositories only |

Writes are idempotent: `PUT` answers 201 when it created and 200 or 204 when
it replaced. Edits land in the audit log as the `provisioning` actor, and the
managed config's ownership refuses them as it refuses the web UI's.

# flanforge-handlers

The web UI's actions as plain async functions over `WebuiServices` and the
`flanforge-wire` DTOs. No axum types appear here, so each action is testable
without HTTP and any transport can call it.

- Modules by resource: `allocations` (list, detail, history, cancel),
  `config` (read, section edit, profile create and delete, finish), `events`,
  `hot` (list, retire), `meta`, `reaper` (run), `session` (password login,
  logout, the OIDC callback), `status`, `users` (list, create, delete,
  password) and `warm_images`. `provisioning` holds the provisioning API's
  declarative reads and idempotent writes (settings without a version,
  whole-profile upsert, account upsert by name, registration tokens), audited
  as the `provisioning` actor.
- `WebuiServices` bundles what an action may touch: the user, session and
  history services, the allocation manager, the reloadable config handle, the
  event feed and sink, the OIDC relying party, the login throttle and the
  config file path. Config is read per call, so a reload applies at once.
- Authentication and the tier a route sits in are the transport's job
  (`flanforge-webui-routes`). The rules inside an action stay here: an OIDC
  identity must be in `webui.oidc.allowed_subjects` or `allowed_groups`, a
  provider-managed account takes no password, and a caller cannot delete the
  account it is signed in as.
- `WebuiFault` is every refusal. The transport maps each variant to one
  status and a safe message; internals are logged, never returned.

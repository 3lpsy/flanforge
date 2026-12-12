# flanforge-config-model

The typed configuration and every rule it must satisfy, with no IO.

- The model: server, OIDC, Forgejo, runtime backend, guest, Tailscale, web UI,
  telemetry and profiles, each table denying unknown fields.
- `Config::ensure_valid` and the per-area checks behind it, the advisories for
  risky but permitted choices, and the restart-only field comparison a reload
  consults.
- Which fields the web UI may edit and which keys a managed config owns.
- Depends only on `flanforge-identifiers`, `flanforge-utils`,
  `flanforge-paths` and parsing crates, so `flanforge-core` and
  `flanforge-cli` can use it without reaching disk. Loading, editing and
  writing the file belong to `flanforge-config`.

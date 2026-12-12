# flanforge-core

Validated domain types and policy shared by every other FlanForge crate.

- Allocations: identifier, request, monotonic state machine, sizing beneath the
  profile ceiling, and the clone source a boot recorded.
- Forgejo OIDC claims, and the check that binds a signed claim to the request
  and to a profile's workflow, event, and ref policy.
- Base fingerprints, warm-image records, and retention outcomes, each
  rejecting unsafe values at construction and at deserialization. The names
  they carry come from `flanforge-identifiers`.
- Hot-guest records and their state machine, and the lane rule that reads a
  profile's `hot.lanes` policy. The configuration model itself is
  `flanforge-config-model`.
- No IO anywhere in its dependency list: only `flanforge-utils`,
  `flanforge-identifiers`, `flanforge-config-model`, and parsing crates, so
  nothing here reaches disk, a process, or a socket.

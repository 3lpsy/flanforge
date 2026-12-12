# flanforge-identifiers

The validated names every other FlanForge crate passes around.

- `ProfileName`, `RunnerLabel`, `VmName`, `VmPrefix` and `RepositoryName`,
  each rejecting an unsafe value at construction and at deserialization, so a
  name that reaches a shell, a path or a label is already known to be safe.
- The two suffixes retention reserves on a warm image's name, `.staging` and
  `.previous`, beside `VmName::with_suffix` that derives them.
- Depends only on serde, thiserror and validator: the configuration model and
  the domain crate both sit above it.

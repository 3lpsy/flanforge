# flanforge-rum-guard

Proves that every tracked build input ships browser RUM off and that the
browser SDK stays pinned. The crate is only tests; forge-ci's
`test-rum-guard` gate runs it alone over the exported tree.

- Pins: the RUM contract files match their hashes, the SDK bundle is never
  tracked, and the local build (`webui/rum/rum-sdk.toml`) and the forge-ci
  bundle spec pin the same SDK bytes where both builds are configured.
- Line rules refuse any build input that could compile RUM in, turn it on or
  carry its values: Rust sources, build scripts, Dockerfiles, cargo config,
  manifests and shipped files, each rule scoped by path globs.
- Every tracked TOML file except Cargo manifests keeps each `rum` table off at
  any depth and in any spelling; anything but an explicit `false` is refused.
- The tree is what a commit tracks. Build outputs and local state are skipped,
  the same paths forge-ci never exports.

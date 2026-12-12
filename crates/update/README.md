# flanforge-update

Pure release checks for the daemon's self-update. It parses the pinned Ed25519 release key and
rebuilds forge-ci's `forge-ci-artifact-v1` statement to verify a release file's detached
signature. It also validates exact release versions, `.sha256` lines and HTTPS release URLs.
It names the release asset of the platform it was built for.

The daemon uses `release-public-key.pem` to verify release signatures. The release job
checks that the signing key version matches this public key. A host can override the default
with `updater.public_key` in PEM format or as a base64-encoded 32-byte key.

The crate performs no I/O. `flanforge-updater` downloads and installs a release.

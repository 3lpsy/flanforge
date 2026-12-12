# Public builds

Unsigned builds from this source with public toolchains and registries only: Rust through rustup,
crates.io, the npm registry and Docker Hub. `.github/workflows/` runs them; each works locally too.
Outputs land in `target/public/`, every file with a `.sha256` beside it.

- `tools.sh` adds the wasm32 target and installs the wasm-bindgen CLI that `Cargo.lock` pins.
- `build.sh` builds the web UI and `flanforged` with it embedded, as `flanforged-linux-x86_64`
  (links the system libvirt; needs its development package and pkg-config) or
  `flanforged-darwin-arm64` (linker-signed only, so macOS asks for its consents on every install).
- `Dockerfile` is the runtime image around a prebuilt Linux `flanforged`; `just public-image-build`
  stages `target/public/flanforged-linux-x86_64` as its context.
- `image.sh` builds an image as `<name>:candidate` and, on a `v<version>` tag in GitHub Actions,
  pushes it to `ghcr.io/<owner>/<name>`.
- `release.sh` creates the tag's GitHub release from `target/public/`, unless it already exists.
- `forgejo-runner.sh` cross-builds the Darwin/ARM64 Forgejo Runner pinned in
  `ci/forgejo-runner.env` with Go, for the Tart template build, and publishes it as
  `forgejo-runner-v<version>`.

Not built here: the Tart and libvirt VM templates (`templates/`), which need a Mac with Tart or a
KVM host, and the signed macOS daemon, which needs the maintainers' signing identity.

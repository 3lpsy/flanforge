# FlanForge task runner. The first segment of every name says what runs: cargo-* Cargo, fc-* forge-ci,
# fc-fj-* the Forgejo API, git-* git, public-* only ci/public/, libvirt-* and tart-* the template
# tooling, docker-<prefix>-* that recipe in the toolchain image.
set shell := ["bash", "-euo", "pipefail", "-c"]
set positional-arguments

# The shared recipes .forgejo/ci.toml's [justfile] selects: `just fc-justfile-render`.
import? '.forgejo/forge-ci.just'

# .cargo/config.toml sends every fetch to the dependency proxy and takes its index from this
# variable. DEPENDENCY_INDEX is forge-ci's name for the same URL. Unset, cargo fails closed.
export CARGO_REGISTRIES_CHILLED_PROXY_INDEX := env("CARGO_REGISTRIES_CHILLED_PROXY_INDEX", env("DEPENDENCY_INDEX", ""))

default:
	@just --list

[group('cargo')]
cargo-fmt:
	cargo fmt --all

[group('cargo')]
cargo-fmt-check:
	cargo fmt --all --check

[group('cargo')]
cargo-clippy *args:
	cargo clippy --locked --workspace --all-targets "$@" -- -D warnings

# What forge-ci's crates gate runs; `just fc-gate test-templates` needs ShellCheck and Packer.
[group('cargo')]
cargo-test *args:
	cargo test --locked --no-fail-fast "$@"

# Run before pushing; `just fc-gate test-clippy-wasm` covers webui/.
[group('cargo')]
cargo-check: cargo-fmt-check cargo-clippy cargo-test

# ── Web UI (cargo-ui-*) ───────────────────────────────────────────────────────
# One-time setup: rustup target add wasm32-unknown-unknown
#                 cargo install wasm-bindgen-cli --version <Cargo.lock version>

# Every wasm crate; hand-kept because default-members excludes them.
ui_packages := "-p flanforge-webui-app -p flanforge-webui-component-table -p flanforge-webui-component-warm-images -p flanforge-webui-component-widgets -p flanforge-webui-logging -p flanforge-webui-page-app -p flanforge-webui-page-not-found -p flanforge-webui-provider-api -p flanforge-webui-provider-session -p flanforge-webui-rum -p flanforge-webui-view-allocation -p flanforge-webui-view-allocations -p flanforge-webui-view-config -p flanforge-webui-view-events -p flanforge-webui-view-home -p flanforge-webui-view-hot -p flanforge-webui-view-login -p flanforge-webui-view-logs -p flanforge-webui-view-users -p flanforge-webui-view-warm"

# Fails fast when the installed wasm-bindgen CLI mismatches Cargo.lock.
_ui-check-wbg:
	#!/usr/bin/env bash
	set -euo pipefail
	want="$(awk '/^name = "wasm-bindgen"$/{f=1} f && /^version = /{gsub(/[",]/,"",$3); print $3; exit}' Cargo.lock)"
	have="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')" || true
	if [ "${have:-}" != "$want" ]; then
	  echo "error: wasm-bindgen CLI ${have:-missing} != Cargo.lock $want" >&2
	  echo "fix: cargo install wasm-bindgen-cli --version $want" >&2
	  exit 1
	fi

# Build the Dioxus UI into webui/dist/ (wasm + bindgen + static files).
[group('cargo')]
cargo-ui-build: _ui-check-wbg
	FORGE_CI_SOURCE_REVISION="$(git rev-parse HEAD 2>/dev/null || true)" cargo build --locked -p flanforge-webui-app --profile wasm-release --target wasm32-unknown-unknown
	mkdir -p webui/dist
	wasm-bindgen --target web --no-typescript --out-dir webui/dist --out-name flanforge-webui \
		"${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/wasm-release/flanforge-webui.wasm"
	cp webui/app/index.html webui/app/assets/bootstrap.js webui/app/assets/style.css \
		webui/app/assets/favicon.svg webui/dist/
	# The pinned RUM SDK, checked and never committed; npm_config_registry names the proxy.
	RUM_SDK_CACHE="${CARGO_TARGET_DIR:-target}/rum-sdk" sh webui/rum/fetch-rum-sdk.sh webui/rum/rum-sdk.toml webui/dist/vendor

# Fast incremental web bundle into dist-preview/ for local previews and screenshot captures.
[group('cargo')]
cargo-ui-build-preview: _ui-check-wbg
	FORGE_CI_SOURCE_REVISION="$(git rev-parse HEAD 2>/dev/null || true)" cargo build --locked -p flanforge-webui-app --profile wasm-preview --target wasm32-unknown-unknown
	mkdir -p dist-preview
	wasm-bindgen --target web --no-typescript --out-dir dist-preview --out-name flanforge-webui \
		"${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/wasm-preview/flanforge-webui.wasm"
	cp webui/app/index.html webui/app/assets/bootstrap.js webui/app/assets/style.css \
		webui/app/assets/favicon.svg dist-preview/

# Type-check the wasm crates (web-sys and dioxus move fast).
[group('cargo')]
cargo-ui-check:
	cargo check --locked {{ui_packages}} --target wasm32-unknown-unknown

[group('cargo')]
cargo-ui-clippy:
	#!/usr/bin/env bash
	set -euo pipefail
	# Guard the hand-kept package list against a crate added to webui/ later.
	for member in webui/*/Cargo.toml; do
	  name="$(grep -m1 '^name = ' "$member" | sed -E 's/.*"([^"]+)".*/\1/')"
	  if ! grep -q -- "-p $name" <<< "{{ui_packages}}"; then
	    echo "error: $name is missing from ui_packages in the justfile" >&2
	    exit 1
	  fi
	done
	cargo clippy --locked {{ui_packages}} -p flanforge-apiclient -p flanforge-wire --target wasm32-unknown-unknown -- -D warnings

# UI iteration never re-embeds or relinks the daemon: webui/dist is read from
# disk via webui.dev_dist_dir.
[group('cargo')]
cargo-ui-dev config="config.toml": cargo-ui-build
	cargo run -p flanforge -- --config {{config}} --set webui.dev_dist_dir=$(pwd)/webui/dist daemon run

# Build the retained Tart template. Apple Silicon only; see templates/tart/.env.example.
[group('tart')]
tart-template-build *args:
	#!/usr/bin/env bash
	set -euo pipefail
	exec ./templates/tart/build.sh "$@"

# Clone the Tart template, check it as the runner account, then delete it.
[group('tart')]
tart-template-test *args:
	#!/usr/bin/env bash
	set -euo pipefail
	exec ./templates/tart/test.sh "$@"

# Run the job-time path in a clone: boot the simulator and one xcodebuild test.
[group('tart')]
tart-template-smoke *args:
	#!/usr/bin/env bash
	set -euo pipefail
	exec ./templates/tart/smoke.sh "$@"

# Build or validate the Linux libvirt base; see templates/libvirt/README.md.
[group('libvirt')]
libvirt-template-build *args:
	#!/usr/bin/env bash
	set -euo pipefail
	exec ./templates/libvirt/build.sh "$@"

# Validate the libvirt Packer template without requiring KVM or starting QEMU.
[group('libvirt')]
libvirt-template-validate:
	./templates/libvirt/build.sh --validate-only

# Preflight, or explicitly execute, the disposable libvirt clone test.
[group('libvirt')]
libvirt-template-test *args:
	#!/usr/bin/env bash
	set -euo pipefail
	exec ./templates/libvirt/test.sh "$@"

# Execute and retain a confirmed disposable clone for interactive inspection.
[group('libvirt')]
libvirt-template-shell *args:
	#!/usr/bin/env bash
	set -euo pipefail
	exec ./templates/libvirt/test.sh --execute --keep "$@"

# Exercise libvirt test cleanup against the fake virsh implementation.
[group('libvirt')]
libvirt-template-unit-test:
	./templates/libvirt/tests/test-runtime.sh

# Shared implementation behind cargo-version-bump-*. part is major, minor, or patch.
_version-bump part:
	#!/usr/bin/env bash
	set -euo pipefail
	part='{{part}}'
	cur="$(sed -n '/^\[workspace.package\]/,/^\[/p' Cargo.toml | grep -m1 '^version' | sed -E 's/.*"([^"]+)".*/\1/')"
	if [[ ! "${cur}" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]]; then
	  echo "error: [workspace.package] version '${cur}' is not a plain X.Y.Z" >&2
	  exit 1
	fi
	major="${BASH_REMATCH[1]}"; minor="${BASH_REMATCH[2]}"; patch="${BASH_REMATCH[3]}"
	case "${part}" in
	  major) major=$((major + 1)); minor=0; patch=0 ;;
	  minor) minor=$((minor + 1)); patch=0 ;;
	  patch) patch=$((patch + 1)) ;;
	  *) echo "error: unknown bump part '${part}'" >&2; exit 1 ;;
	esac
	new="${major}.${minor}.${patch}"
	awk -v new="${new}" '
	  /^\[/ { in_workspace_package = ($0 == "[workspace.package]") }
	  in_workspace_package && /^version[[:space:]]*=/ && !done {
	    sub(/"[^"]*"/, "\"" new "\""); done = 1
	  }
	  { print }
	' Cargo.toml > Cargo.toml.tmp
	mv Cargo.toml.tmp Cargo.toml
	# Rewrite the members' locked versions directly. CI builds with --locked, and
	# resolving the graph here would need a registry that has every locked crate.
	# Names come from each member manifest: a member's directory (crates/core)
	# need not match its package name (flanforge-core).
	member_paths="$(sed -n '/^\[workspace\]/,/^\]/p' Cargo.toml | sed -n 's|^ *"\([^"]*\)".*|\1|p')"
	[ -n "${member_paths}" ] || { echo "error: no workspace members found in Cargo.toml" >&2; exit 1; }
	members="$(for path in ${member_paths}; do sed -n 's/^name = "\(.*\)"$/\1/p' "${path}/Cargo.toml" | head -n1; done)"
	[ -n "${members}" ] || { echo "error: no member package names resolved" >&2; exit 1; }
	awk -v members="${members}" -v new="${new}" '
	  BEGIN { count = split(members, list, "\n"); for (i = 1; i <= count; i++) wanted[list[i]] = 1 }
	  /^name = "/ {
	    name = $0; sub(/^name = "/, "", name); sub(/"$/, "", name); member = (name in wanted)
	  }
	  member && /^version = "/ { sub(/"[^"]*"/, "\"" new "\""); member = 0 }
	  { print }
	' Cargo.lock > Cargo.lock.tmp
	mv Cargo.lock.tmp Cargo.lock
	for name in ${members}; do
	  locked="$(awk -v name="${name}" '$0 == "name = \"" name "\"" { getline; print; exit }' Cargo.lock)"
	  if [ "${locked}" != "version = \"${new}\"" ]; then
	    echo "error: Cargo.lock records ${locked:-nothing} for ${name} after the bump" >&2
	    exit 1
	  fi
	done
	echo "[workspace.package] version: ${cur} -> ${new} (Cargo.lock refreshed)"
	echo "Next: commit both in a pull request to master; merging master into release publishes it."

# Bump [workspace.package], then refresh Cargo.lock before a release.
[group('cargo')]
cargo-version-bump-bugfix: (_version-bump "patch")

[group('cargo')]
cargo-version-bump-minor: (_version-bump "minor")

[group('cargo')]
cargo-version-bump-major: (_version-bump "major")

# The wasm32 target and the wasm-bindgen CLI public-build needs.
[group('public')]
public-tools:
    bash ci/public/tools.sh

# Unsigned flanforged for this host from public toolchains and registries only (ci/public/README.md).
[group('public')]
public-build:
    bash ci/public/build.sh

# The runtime image around the Linux daemon public-build left in target/public/.
[group('public')]
public-image-build:
    rm -rf target/image && mkdir -p target/image
    install -m 0755 target/public/flanforged-linux-x86_64 target/image/flanforged
    CONTAINER_ENGINE="${CONTAINER_ENGINE:-$(command -v podman >/dev/null 2>&1 && echo podman || echo docker)}" \
      bash ci/public/image.sh build flanforged ci/public/Dockerfile target/image

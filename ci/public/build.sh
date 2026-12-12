#!/usr/bin/env bash
# Build flanforged for this host with the web UI embedded, from crates.io and the public npm registry,
# into target/public/flanforged-<os>-<arch> and its .sha256. Linux links the system libvirt.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
# The tracked Cargo config replaces crates.io with a named proxy registry; public builds point it at crates.io.
export CARGO_REGISTRIES_CHILLED_PROXY_INDEX=sparse+https://index.crates.io/
unset npm_config_registry NPM_REGISTRY
case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) asset=flanforged-linux-x86_64 ;;
    Darwin-arm64) asset=flanforged-darwin-arm64 ;;
    *) echo "build: no public build for $(uname -s) $(uname -m)" >&2; exit 2 ;;
esac
want="$(awk '/^name = "wasm-bindgen"$/{f=1} f && /^version = /{gsub(/[",]/,"",$3); print $3; exit}' Cargo.lock)"
have="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')" || true
[[ "${have:-}" == "$want" ]] || { echo "build: wasm-bindgen CLI ${have:-missing} != Cargo.lock $want; run ci/public/tools.sh" >&2; exit 1; }
target="${CARGO_TARGET_DIR:-target}"

# The daemon embeds webui/dist at compile time, so the UI comes first.
cargo build --locked -p flanforge-webui-app --profile wasm-release --target wasm32-unknown-unknown
mkdir -p webui/dist
wasm-bindgen --target web --no-typescript --out-dir webui/dist --out-name flanforge-webui \
    "$target/wasm32-unknown-unknown/wasm-release/flanforge-webui.wasm"
cp webui/app/index.html webui/app/assets/bootstrap.js webui/app/assets/style.css webui/app/assets/favicon.svg webui/dist/
npm_config_registry=https://registry.npmjs.org/ RUM_SDK_CACHE="$target/rum-sdk" \
    sh webui/rum/fetch-rum-sdk.sh webui/rum/rum-sdk.toml webui/dist/vendor

cargo build --locked --release -p flanforge
mkdir -p target/public
install -m 0755 "$target/release/flanforged" "target/public/$asset"
if command -v sha256sum >/dev/null; then
    (cd target/public && sha256sum "$asset" > "$asset.sha256")
else
    (cd target/public && shasum -a 256 "$asset" > "$asset.sha256")
fi
echo "build: target/public/$asset"

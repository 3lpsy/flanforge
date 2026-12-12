#!/usr/bin/env bash
# Install what build.sh needs beyond Rust itself: the wasm32 target and the wasm-bindgen CLI the lockfile pins.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
# The tracked Cargo config replaces crates.io with a named proxy registry; public builds point it at crates.io.
export CARGO_REGISTRIES_CHILLED_PROXY_INDEX=sparse+https://index.crates.io/
command -v rustup >/dev/null || { echo 'tools: install Rust with rustup (https://rustup.rs) first' >&2; exit 1; }
rustup target add wasm32-unknown-unknown
want="$(awk '/^name = "wasm-bindgen"$/{f=1} f && /^version = /{gsub(/[",]/,"",$3); print $3; exit}' Cargo.lock)"
have="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')" || true
if [[ "${have:-}" != "$want" ]]; then
    cargo install wasm-bindgen-cli --version "$want" --locked
fi

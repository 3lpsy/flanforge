#!/bin/bash
# Native iOS build dependencies shared by Halogen and LiftFG.
set -euo pipefail

eval "$(/opt/homebrew/bin/brew shellenv)"
export HOMEBREW_NO_AUTO_UPDATE=1

# node: JavaScript Forgejo actions (including checkout).
# xcodegen + typeshare: both native SwiftUI project pipelines.
# coreutils: gtimeout, which bounds the guest recycle helper's every step.
brew install node xcodegen typeshare coreutils

# The CI tools are upstream release archives, each checked against the digest
# tools.sha256 pins for its exact name; a version nobody pinned fails the build.
tool_checksums="${FLANFORGE_TOOL_CHECKSUMS_FILE:-/tmp/flanforge-tool-checksums.sha256}"
[[ "${tool_checksums}" =~ ^/tmp/flanforge-[A-Za-z0-9._-]{1,96}$ ]] \
  && [ -f "${tool_checksums}" ] \
  && [ ! -L "${tool_checksums}" ] \
  || { echo "invalid tool checksum file" >&2; exit 1; }
pinned_digest() {
  local digest
  digest="$(awk -v name="$1" '$2 == name { print $1 }' "${tool_checksums}")"
  [[ "${digest}" =~ ^[a-f0-9]{64}$ ]] \
    || { echo "tools.sha256 pins no digest for $1" >&2; exit 1; }
  printf '%s\n' "${digest}"
}
# rustup-init's upstream name carries no version, so its pin line names one.
rustup_digest="$(pinned_digest "rustup-init-${RUSTUP_VERSION}-aarch64-apple-darwin")"
rustup_url="https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/aarch64-apple-darwin/rustup-init"
pinned_tools=""
for url in \
  "https://github.com/casey/just/releases/download/${JUST_VERSION}/just-${JUST_VERSION}-aarch64-apple-darwin.tar.gz" \
  "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-${NEXTEST_VERSION}/cargo-nextest-${NEXTEST_VERSION}-universal-apple-darwin.tar.gz" \
  "https://github.com/mozilla/sccache/releases/download/v${SCCACHE_VERSION}/sccache-v${SCCACHE_VERSION}-aarch64-apple-darwin.tar.gz"; do
  pinned_tools+="$(pinned_digest "${url##*/}") ${url}"$'\n'
done
rm -f "${tool_checksums}"

runner_home=/Users/runner
sudo -H -u runner env \
  HOME="${runner_home}" \
  RUST_TOOLCHAIN="${RUST_TOOLCHAIN}" \
  SCCACHE_VERSION="${SCCACHE_VERSION}" \
  RUSTUP_DIGEST="${rustup_digest}" \
  RUSTUP_URL="${rustup_url}" \
  PINNED_TOOLS="${pinned_tools}" \
  /bin/bash <<'RUNNER_TOOLCHAIN'
set -euo pipefail
work="$(mktemp -d /tmp/flanforge-tools.XXXXXX)"
trap 'rm -rf "${work}"' EXIT

echo "==> rustup ${RUST_TOOLCHAIN} for runner"
curl --proto '=https' --tlsv1.2 -fsSL -o "${work}/rustup-init" "${RUSTUP_URL}"
printf '%s  %s\n' "${RUSTUP_DIGEST}" "${work}/rustup-init" | shasum -a 256 -c - >/dev/null
chmod 0755 "${work}/rustup-init"
"${work}/rustup-init" -y --no-modify-path --profile minimal --default-toolchain "${RUST_TOOLCHAIN}"
# shellcheck disable=SC1091
source "${HOME}/.cargo/env"
rustup component add rustfmt clippy
rustup target add aarch64-apple-ios aarch64-apple-ios-sim

echo "==> pinned CI tools"
while read -r digest url; do
  [ -n "${url:-}" ] || continue
  archive="${work}/${url##*/}"
  curl --proto '=https' --tlsv1.2 -fsSL -o "${archive}" "${url}"
  printf '%s  %s\n' "${digest}" "${archive}" | shasum -a 256 -c - >/dev/null
  tar -xzf "${archive}" -C "${work}"
done <<< "${PINNED_TOOLS}"
install -m 0755 "${work}/just" "${work}/cargo-nextest" \
  "${work}/sccache-v${SCCACHE_VERSION}-aarch64-apple-darwin/sccache" "${HOME}/.cargo/bin/"

touch "${HOME}/.zshenv"
grep -Fqx 'eval "$(/opt/homebrew/bin/brew shellenv)"' "${HOME}/.zshenv" \
  || echo 'eval "$(/opt/homebrew/bin/brew shellenv)"' >> "${HOME}/.zshenv"
grep -Fqx 'source "$HOME/.cargo/env"' "${HOME}/.zshenv" \
  || echo 'source "$HOME/.cargo/env"' >> "${HOME}/.zshenv"
grep -Fqx 'export PATH="$HOME/bin:$PATH"' "${HOME}/.zshenv" \
  || echo 'export PATH="$HOME/bin:$PATH"' >> "${HOME}/.zshenv"
RUNNER_TOOLCHAIN

sudo chown runner:staff "${runner_home}/.zshenv"

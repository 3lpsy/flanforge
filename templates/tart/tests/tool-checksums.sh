#!/usr/bin/env bash
# The default tool versions must each have a pinned digest, or a build with the
# defaults fails at the toolchain step.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
checksums="${template_dir}/tools.sha256"

die() { echo "Tart tool checksum test: $1" >&2; exit 1; }

# The default build.sh applies when the operator sets nothing.
default() {
  sed -n "s/^${1}=\"\\\${${2}:-\\([0-9.]*\\)}\"\$/\\1/p" "${template_dir}/build.sh"
}

while IFS= read -r line; do
  case "${line}" in
    "#"*|"") continue ;;
  esac
  [[ "${line}" =~ ^[a-f0-9]{64}\ \ ([A-Za-z0-9._-]+\.tar\.gz|rustup-init-[0-9.]+-aarch64-apple-darwin)$ ]] \
    || die "malformed line: ${line}"
done < "${checksums}"

rustup="$(default rustup_version RUSTUP_VERSION)"
just="$(default just_version JUST_VERSION)"
nextest="$(default nextest_version NEXTEST_VERSION)"
sccache="$(default sccache_version SCCACHE_VERSION)"
[ -n "${rustup}" ] && [ -n "${just}" ] && [ -n "${nextest}" ] && [ -n "${sccache}" ] \
  || die "build.sh no longer declares every tool default"
for name in "rustup-init-${rustup}-aarch64-apple-darwin" \
  "just-${just}-aarch64-apple-darwin.tar.gz" \
  "cargo-nextest-${nextest}-universal-apple-darwin.tar.gz" \
  "sccache-v${sccache}-aarch64-apple-darwin.tar.gz"; do
  [ "$(awk -v name="${name}" '$2 == name' "${checksums}" | wc -l)" -eq 1 ] \
    || die "tools.sha256 does not pin exactly one ${name}"
done
for setting in "RUSTUP_VERSION=\"${rustup}\"" "JUST_VERSION=\"${just}\"" \
  "NEXTEST_VERSION=\"${nextest}\"" "SCCACHE_VERSION=\"${sccache}\""; do
  grep -Fqx "${setting}" "${template_dir}/.env.example" \
    || die ".env.example does not show the default ${setting}"
done

echo "Tart tool checksum tests passed"

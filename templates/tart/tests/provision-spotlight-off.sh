#!/usr/bin/env bash
# Exercise the Tart Spotlight provisioner against a fake mdutil: indexing is turned off on
# every volume, and a volume that still indexes fails the build.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-tart-spotlight.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-tart-spotlight."* ]]; then
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

provisioner="${template_dir}/scripts/provision-spotlight-off.sh"
fake_bin="${test_root}/bin"
mkdir -p "${fake_bin}"

die() { echo "Tart Spotlight provisioner test: $1" >&2; exit 1; }

# sudo logs the change and reports FAKE_STATE for every volume on a status read.
cat > "${fake_bin}/sudo" <<'SUDO'
#!/usr/bin/env bash
set -Eeuo pipefail
[ "$1" = mdutil ] || { echo "unexpected sudo command: $1" >&2; exit 2; }
case "$3" in
  -i) echo "$*" >> "${FAKE_LOG}" ;;
  -s) printf '/:\n\tIndexing disabled.\n/System/Volumes/Data:\n\tIndexing %s.\n' "${FAKE_STATE}" ;;
  *) exit 2 ;;
esac
SUDO
chmod 0755 "${fake_bin}/sudo"

run_case() {
  : > "${test_root}/log"
  env PATH="${fake_bin}:${PATH}" FAKE_LOG="${test_root}/log" FAKE_STATE="$1" bash "${provisioner}"
}

run_case disabled >/dev/null || die "a guest with indexing off was refused"
[ "$(cat "${test_root}/log")" = 'mdutil -a -i off' ] || die "indexing was not turned off on every volume"
if run_case enabled >/dev/null 2>&1; then
  die "a volume that still indexes was accepted"
fi

echo "Tart Spotlight provisioner fake tests passed"

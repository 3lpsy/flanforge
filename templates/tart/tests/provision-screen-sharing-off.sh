#!/usr/bin/env bash
# Exercise the Tart Screen Sharing provisioner against fake macOS tools. Whether a
# booted clone refuses VNC and Remote Management is proven by test.sh.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-tart-vnc.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-tart-vnc."* ]]; then
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

provisioner="${template_dir}/scripts/provision-screen-sharing-off.sh"
fake_bin="${test_root}/bin"
mkdir -p "${fake_bin}"

die() { echo "Tart Screen Sharing provisioner test: $1" >&2; exit 1; }

# sudo logs what it was asked to run; bootout fails like a job that is not loaded,
# and lsof reports a listener only on the ports FAKE_LISTENING names.
cat > "${fake_bin}/sudo" <<'SUDO'
#!/usr/bin/env bash
set -Eeuo pipefail
case "$1" in
  launchctl)
    echo "$*" >> "${FAKE_LOG}"
    [ "$2" != bootout ] ;;
  lsof)
    for port in ${FAKE_LISTENING}; do
      [ "$3" = "-iTCP:${port}" ] && exit 0
    done
    exit 1 ;;
  "${FLANFORGE_ARD_KICKSTART}")
    shift
    echo "kickstart $*" >> "${FAKE_LOG}" ;;
  *) echo "unexpected sudo command: $1" >&2; exit 2 ;;
esac
SUDO
chmod 0755 "${fake_bin}/sudo"
printf '#!/bin/sh\n' > "${fake_bin}/kickstart"
chmod 0755 "${fake_bin}/kickstart"

run_case() {
  case_root="${test_root}/${1}"
  mkdir -p "${case_root}"
  : > "${case_root}/log"
  env PATH="${fake_bin}:${PATH}" \
    FAKE_LOG="${case_root}/log" \
    FAKE_LISTENING="${3}" \
    FLANFORGE_ARD_KICKSTART="${2}" \
    bash "${provisioner}"
}

# 1. Remote Management is deactivated and Screen Sharing disabled, then nothing listens.
run_case off "${fake_bin}/kickstart" "" >/dev/null || die "a guest with nothing listening was refused"
expected="$(printf '%s\n' \
  'kickstart -deactivate -configure -access -off' \
  'launchctl disable system/com.apple.screensharing' \
  'launchctl bootout system/com.apple.screensharing')"
[ "$(cat "${test_root}/off/log")" = "${expected}" ] || die "the services were not turned off in order"

# 2. A base without the Remote Management agent still has Screen Sharing disabled.
run_case no-ard "${test_root}/absent" "" >/dev/null || die "a base without Remote Management was refused"
grep -Fxq 'launchctl disable system/com.apple.screensharing' "${test_root}/no-ard/log" \
  || die "Screen Sharing was left enabled without Remote Management"

# 3. A port that still listens fails the build rather than ship a reachable desktop.
for port in 5900 3283; do
  if run_case "listening-${port}" "${fake_bin}/kickstart" "${port}" >/dev/null 2>&1; then
    die "a guest still listening on ${port} was accepted"
  fi
done

echo "Tart Screen Sharing provisioner fake tests passed"

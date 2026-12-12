#!/usr/bin/env bash
# Exercise the Tart host-key boot job provisioner against fake macOS tools.
# Whether a booted clone presents its own key is proven by test.sh.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-tart-host-key-job.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-tart-host-key-job."* ]]; then
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

provisioner="${template_dir}/scripts/provision-host-key.sh"
helper="${template_dir}/guest/flanforge-host-key"
job="${template_dir}/guest/org.fgsec.flanforge-host-key.plist"
fake_bin="${test_root}/bin"
mkdir -p "${fake_bin}"

die() { echo "Tart host-key boot job provisioner test: $1" >&2; exit 1; }

# sudo installs unprivileged in the case root; plutil accepts what FAKE_PLIST_VALID says.
printf '%s\n' \
  '#!/usr/bin/env bash' \
  'set -Eeuo pipefail' \
  'case "$1" in' \
  '  install)' \
  '    arguments=()' \
  '    shift' \
  '    while [ "$#" -gt 0 ]; do' \
  '      case "$1" in -o|-g) shift 2 ;; *) arguments+=("$1"); shift ;; esac' \
  '    done' \
  '    exec /usr/bin/install "${arguments[@]}" ;;' \
  '  rm) exec "$@" ;;' \
  '  *) echo "unexpected sudo command: $1" >&2; exit 2 ;;' \
  'esac' > "${fake_bin}/sudo"
printf '%s\n' '#!/usr/bin/env bash' '[ "${FAKE_PLIST_VALID}" = true ]' > "${fake_bin}/plutil"
chmod 0755 "${fake_bin}/sudo" "${fake_bin}/plutil"

run_case() {
  case_root="${test_root}/${1}"
  mkdir -p "${case_root}/tmp" "${case_root}/LaunchDaemons"
  cp "${helper}" "${case_root}/tmp/flanforge-host-key"
  cp "${job}" "${case_root}/tmp/org.fgsec.flanforge-host-key.plist"
  [ "${3:-}" != broken ] || printf '%s\n' 'if then' >> "${case_root}/tmp/flanforge-host-key"
  [ "${3:-}" != unstaged ] || rm "${case_root}/tmp/flanforge-host-key"
  env PATH="${fake_bin}:${PATH}" \
    FAKE_PLIST_VALID="${2}" \
    FLANFORGE_STAGED_HOST_KEY="${case_root}/tmp/flanforge-host-key" \
    FLANFORGE_STAGED_HOST_KEY_JOB="${case_root}/tmp/org.fgsec.flanforge-host-key.plist" \
    FLANFORGE_LIBEXEC_DIR="${case_root}/libexec" \
    FLANFORGE_LAUNCH_DAEMONS_DIR="${case_root}/LaunchDaemons" \
    bash "${provisioner}"
}

mode_of() { stat -c '%a' "$1" 2>/dev/null || stat -f '%Lp' "$1"; }

# 1. The helper and its job land where launchd reads them, closed to writers,
#    and the staged copies go.
run_case installed true >/dev/null || die "a valid boot job was refused"
installed="${test_root}/installed"
cmp -s "${helper}" "${installed}/libexec/flanforge-host-key" || die "the helper was not installed"
cmp -s "${job}" "${installed}/LaunchDaemons/org.fgsec.flanforge-host-key.plist" \
  || die "the boot job was not installed"
[ "$(mode_of "${installed}/libexec/flanforge-host-key")" = 755 ] || die "the helper is writable"
[ "$(mode_of "${installed}/LaunchDaemons/org.fgsec.flanforge-host-key.plist")" = 644 ] \
  || die "the boot job is writable"
[ -z "$(ls -A "${installed}/tmp")" ] || die "a staged copy was kept"

# 2. The job runs the helper at the path the provisioner installs it to, at boot.
grep -Fq '<string>/usr/local/libexec/flanforge-host-key</string>' "${job}" \
  || die "the boot job does not run the installed helper"
grep -Fq '<key>RunAtLoad</key>' "${job}" || die "the boot job does not run at boot"

# 3. An unparsable job, a helper with a syntax error or a missing helper fails the build.
if run_case invalid false >/dev/null 2>&1; then die "an invalid property list was accepted"; fi
if run_case broken true broken >/dev/null 2>&1; then die "a broken helper was accepted"; fi
if run_case unstaged true unstaged >/dev/null 2>&1; then die "a missing helper was accepted"; fi

echo "Tart host-key boot job provisioner fake tests passed"

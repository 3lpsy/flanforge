#!/usr/bin/env bash
# Exercise the Tart SSH hardening provisioner against fake macOS tools. Whether
# the guest's sshd refuses passwords is proven by test.sh.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-tart-ssh.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-tart-ssh."* ]]; then
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

provisioner="${template_dir}/scripts/provision-ssh-keys-only.sh"
fake_bin="${test_root}/bin"
mkdir -p "${fake_bin}"

die() { echo "Tart SSH hardening provisioner test: $1" >&2; exit 1; }

# sudo installs unprivileged in the case root; sshd -T reports the drop-in only
# when FAKE_SSHD_INCLUDES says the base config includes it.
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
  '  test|rm) exec "$@" ;;' \
  '  /usr/sbin/sshd)' \
  '    if [ "${FAKE_SSHD_INCLUDES}" = true ]; then' \
  '      tr "[:upper:]" "[:lower:]" < "${FLANFORGE_SSHD_DROP_IN}"' \
  '    else' \
  '      printf "passwordauthentication yes\nkbdinteractiveauthentication yes\n"' \
  '    fi' \
  '    printf "pubkeyauthentication yes\n" ;;' \
  '  *) echo "unexpected sudo command: $1" >&2; exit 2 ;;' \
  'esac' > "${fake_bin}/sudo"
chmod 0755 "${fake_bin}/sudo"

run_case() {
  case_root="${test_root}/${1}"
  mkdir -p "${case_root}/tmp" "${case_root}/Users/runner/.ssh"
  [ "${3:-key}" = none ] || printf '%s\n' 'ssh-ed25519 AAAA daemon' \
    > "${case_root}/Users/runner/.ssh/authorized_keys"
  env PATH="${fake_bin}:${PATH}" \
    TMPDIR="${case_root}/tmp" \
    FAKE_SSHD_INCLUDES="${2}" \
    FLANFORGE_SSHD_DROP_IN="${case_root}/sshd_config.d/000-flanforge-keys-only.conf" \
    FLANFORGE_AUTHORIZED_KEYS_DIR="${case_root}/keys" \
    FLANFORGE_USERS_ROOT="${case_root}/Users" \
    bash "${provisioner}"
}

# 1. An sshd that reads the drop-in passes, and only the staging copy is removed.
#    The daemon's key now sits where only root writes, and the home copy is gone.
run_case included true >/dev/null || die "an sshd that reads the drop-in was refused"
cmp -s <(printf '%s\n' 'PasswordAuthentication no' 'KbdInteractiveAuthentication no' \
  "AuthorizedKeysFile ${test_root}/included/keys/%u" 'PermitUserRC no' \
  'PermitUserEnvironment no') \
  "${test_root}/included/sshd_config.d/000-flanforge-keys-only.conf" \
  || die "the drop-in does not refuse passwords and read only root-owned keys"
[ -z "$(ls -A "${test_root}/included/tmp")" ] || die "the staging copy was kept"
grep -Fqx 'ssh-ed25519 AAAA daemon' "${test_root}/included/keys/runner" \
  || die "the runner key was not moved"
[ ! -e "${test_root}/included/Users/runner/.ssh/authorized_keys" ] \
  || die "the runner-owned authorized_keys was kept"

# 2. An sshd that ignores the drop-in fails the build rather than keep passwords.
if run_case ignored false >/dev/null 2>&1; then
  die "an sshd that still accepts passwords was accepted"
fi

# 3. A guest whose runner has no key would lock the daemon out, so it fails the build.
if run_case keyless true none >/dev/null 2>&1; then
  die "a runner without a key was accepted"
fi

echo "Tart SSH hardening provisioner fake tests passed"

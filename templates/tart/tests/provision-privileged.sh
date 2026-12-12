#!/usr/bin/env bash
# Exercise the Tart privileged-account provisioner's decisions against fake
# macOS tools. Whether macOS honours the account is proven by test.sh.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-tart-privileged.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-tart-privileged."* ]]; then
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

provisioner="${template_dir}/scripts/provision-privileged.sh"
fake_bin="${test_root}/bin"
command_log="${test_root}/commands"
mkdir -p "${fake_bin}"

die() { echo "Tart privileged provisioner test: $1" >&2; exit 1; }

# sudo records everything and runs file verbs unprivileged in the case root;
# account verbs are no-ops, and the nested sudo proof answers FAKE_SUDO_PROOF.
printf '%s\n' \
  '#!/usr/bin/env bash' \
  'set -Eeuo pipefail' \
  'printf "sudo %s\n" "$*" >> "${FAKE_COMMAND_LOG}"' \
  'if [ "${1:-}" = -H ] && [ "${2:-}" = -u ]; then' \
  '  exit "${FAKE_SUDO_PROOF:-0}"' \
  'fi' \
  'case "$1" in' \
  '  sysadminctl|createhomedir|/usr/sbin/createhomedir|dseditgroup|visudo) exit 0 ;;' \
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

printf '%s\n' \
  '#!/usr/bin/env bash' \
  'printf "id %s\n" "$*" >> "${FAKE_COMMAND_LOG}"' \
  'case "$1" in' \
  '  -u) [ "${FAKE_ACCOUNT_EXISTS:-false}" = true ] && printf "502\n" ;;' \
  '  -Gn) printf "%s\n" "${FAKE_GROUPS:-staff everyone}" ;;' \
  '  *) exit 2 ;;' \
  'esac' > "${fake_bin}/id"

printf '%s\n' \
  '#!/usr/bin/env bash' \
  'case "$3" in' \
  '  /Users/prunner) printf "NFSHomeDirectory: %s\n" "${FAKE_HOME}" ;;' \
  '  /Groups/com.apple.access_ssh) [ "${FAKE_SSH_GROUP:-false}" = true ] ;;' \
  '  *) exit 2 ;;' \
  'esac' > "${fake_bin}/dscl"

printf '%s\n' '#!/usr/bin/env bash' 'grep -q "^ssh-ed25519 " "$3"' > "${fake_bin}/ssh-keygen"
printf '%s\n' '#!/usr/bin/env bash' 'printf "00000000-0000-0000-0000-000000000000\n"' \
  > "${fake_bin}/uuidgen"
chmod 0755 "${fake_bin}"/*

run_case() {
  case_root="${test_root}/${1}"
  mkdir -p "${case_root}"
  printf '%s\n' "${public_key_line}" > "${case_root}/privileged.pub"
  : > "${command_log}"
  env PATH="${fake_bin}:${PATH}" \
    FAKE_COMMAND_LOG="${command_log}" \
    FAKE_ACCOUNT_EXISTS="${FAKE_ACCOUNT_EXISTS:-false}" \
    FAKE_GROUPS="${FAKE_GROUPS:-staff everyone}" \
    FAKE_SSH_GROUP="${FAKE_SSH_GROUP:-false}" \
    FAKE_SUDO_PROOF="${FAKE_SUDO_PROOF:-0}" \
    FAKE_HOME="${case_root}/home" \
    PRIVILEGED_ACCOUNT_ENABLED="${2}" \
    FLANFORGE_PRIVILEGED_HOME="${case_root}/home" \
    FLANFORGE_PRIVILEGED_PUBLIC_KEY_FILE="${case_root}/privileged.pub" \
    FLANFORGE_PRIVILEGED_SUDOERS_FILE="${case_root}/sudoers" \
    bash "${provisioner}"
}

public_key_line='ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFlanForgeFixtureKeyOnly flanforge'

# 1. Disabled with no account bakes nothing and consumes the uploaded key.
run_case disabled false >/dev/null || die "the disabled case was refused"
[ ! -e "${test_root}/disabled/sudoers" ] || die "a disabled build wrote a sudoers rule"
[ ! -e "${test_root}/disabled/privileged.pub" ] || die "a disabled build kept the key"

# 2. Disabled while the account exists refuses: the image would lie.
if FAKE_ACCOUNT_EXISTS=true run_case disabled-stale false >/dev/null 2>&1; then
  die "a stale privileged account was accepted while disabled"
fi

# 3. The default: a non-admin account, one authorized key, passwordless sudo.
run_case default true >/dev/null || die "the default case was refused"
grep -Fqx 'prunner ALL=(ALL) NOPASSWD: ALL' "${test_root}/default/sudoers" \
  || die "the sudoers rule is not passwordless"
grep -q 'sudo visudo -cf' "${command_log}" || die "the sudoers rule was installed unvalidated"
grep -q 'sudo sysadminctl -addUser prunner' "${command_log}" || die "the account was not created"
! grep -q -- '-admin' "${command_log}" || die "the account was created as an administrator"
cmp -s <(printf '%s\n' "${public_key_line}") \
  "${test_root}/default/home/.ssh/authorized_keys" || die "the key was not authorized"
[ "$(stat -c '%a' "${test_root}/default/home/.ssh/authorized_keys" 2>/dev/null \
  || stat -f '%Lp' "${test_root}/default/home/.ssh/authorized_keys")" = 600 ] \
  || die "authorized_keys is not mode 0600"
[ ! -e "${test_root}/default/privileged.pub" ] || die "the uploaded key was kept"
! grep -q 'dseditgroup' "${command_log}" || die "an unrestricted image gained an SSH group"
grep -q 'sudo -H -u prunner sudo -n true' "${command_log}" || die "the grant was not proven"

# 4. An image that restricts Remote Login admits the account through its group.
FAKE_SSH_GROUP=true run_case ssh-group true >/dev/null || die "the SSH group case was refused"
grep -q 'sudo dseditgroup -o edit -a prunner -t user com.apple.access_ssh' "${command_log}" \
  || die "the account was left out of the SSH access group"

# 5. A malformed key is refused before any account exists.
public_key_line=$'ssh-ed25519 AAAA one\nssh-ed25519 AAAA two'
if run_case two-keys true >/dev/null 2>&1; then
  die "a two-line key file was accepted"
fi
! grep -q 'sysadminctl' "${command_log}" || die "an account was created for a malformed key"
public_key_line='ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFlanForgeFixtureKeyOnly flanforge'

# 6. An administrator or a sudo that still asks for a password fails the build.
if FAKE_GROUPS='staff admin' run_case admin true >/dev/null 2>&1; then
  die "an administrator privileged account was accepted"
fi
if FAKE_SUDO_PROOF=1 run_case no-grant true >/dev/null 2>&1; then
  die "a privileged account without passwordless sudo was accepted"
fi

echo "Tart privileged-account provisioner fake tests passed"

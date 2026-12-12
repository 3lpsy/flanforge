#!/bin/bash
# Create the privileged automation account the daemon drives for root-needing
# guest work, the tailnet join included. Disabled builds bake none.
set -Eeuo pipefail

trap 'echo "privileged-account provisioning failed at ${BASH_SOURCE[0]}:${LINENO}" >&2' ERR
# Each blocking macOS tool is named before it runs, so a hang or a dropped
# guest leaves its step as the last line of the build log.
step() { echo "==> privileged account: $*"; }

enabled="${PRIVILEGED_ACCOUNT_ENABLED:-true}"
account=prunner
account_home="${FLANFORGE_PRIVILEGED_HOME:-/Users/prunner}"
public_key="${FLANFORGE_PRIVILEGED_PUBLIC_KEY_FILE:-/tmp/flanforge-privileged.pub}"
sudoers="${FLANFORGE_PRIVILEGED_SUDOERS_FILE:-/etc/sudoers.d/50-flanforge-prunner}"

cleanup() { sudo rm -f "${public_key}"; }
trap cleanup EXIT

[[ "${enabled}" =~ ^(true|false)$ ]] \
  || { echo "PRIVILEGED_ACCOUNT_ENABLED must be true or false" >&2; exit 1; }

if [ "${enabled}" = false ]; then
  ! id -u "${account}" >/dev/null 2>&1 \
    || { echo "privileged account exists but is disabled" >&2; exit 1; }
  [ ! -e "${sudoers}" ] || { echo "stale privileged sudoers rule" >&2; exit 1; }
  echo "==> privileged account omitted"
  exit 0
fi

[ -f "${public_key}" ] && [ ! -L "${public_key}" ] \
  || { echo "missing uploaded privileged SSH public key" >&2; exit 1; }
[ "$(awk 'NF { count += 1 } END { print count + 0 }' "${public_key}")" -eq 1 ] \
  || { echo "privileged SSH public key must contain exactly one non-empty line" >&2; exit 1; }
ssh-keygen -l -f "${public_key}" >/dev/null 2>&1 \
  || { echo "privileged SSH public key is invalid" >&2; exit 1; }

if ! id -u "${account}" >/dev/null 2>&1; then
  if [ -e "${account_home}" ] || [ -L "${account_home}" ]; then
    sudo rm -rf "${account_home}"
  fi
  # No known password is kept: the SSH key is the only login and sudo asks for
  # none. The account is deliberately not an administrator.
  generated_password="$(uuidgen)$(uuidgen)"
  step "sysadminctl -addUser ${account}"
  sudo sysadminctl -addUser "${account}" \
    -fullName "FlanForge Privileged" \
    -home "${account_home}" \
    -shell /bin/zsh \
    -password "${generated_password}" < /dev/null
  unset generated_password
  step "createhomedir ${account}"
  sudo /usr/sbin/createhomedir -c -u "${account}" < /dev/null >/dev/null
fi

home="$(dscl . -read "/Users/${account}" NFSHomeDirectory | awk '{ print $2 }')"
[ "${home}" = "${account_home}" ] \
  || { echo "${account} home must be ${account_home}" >&2; exit 1; }
sudo install -d -m 0700 -o "${account}" -g staff "${account_home}" "${account_home}/.ssh"
sudo install -m 0600 -o "${account}" -g staff "${public_key}" \
  "${account_home}/.ssh/authorized_keys"

# Join the SSH access group only where the base image already restricts
# Remote Login that way, as the runner account does.
if dscl . -read /Groups/com.apple.access_ssh >/dev/null 2>&1; then
  step "dseditgroup com.apple.access_ssh"
  sudo dseditgroup -o edit -a "${account}" -t user com.apple.access_ssh < /dev/null
fi

if id -Gn "${account}" | tr ' ' '\n' | grep -Fxq admin; then
  echo "${account} must not be an administrator" >&2
  exit 1
fi

sudoers_staging="$(mktemp "${TMPDIR:-/tmp}/flanforge-prunner-sudoers.XXXXXX")"
printf '%s ALL=(ALL) NOPASSWD: ALL\n' "${account}" > "${sudoers_staging}"
step "visudo and the sudoers rule"
sudo visudo -cf "${sudoers_staging}" >/dev/null
sudo install -m 0440 -o root -g wheel "${sudoers_staging}" "${sudoers}"
rm -f "${sudoers_staging}"

# Prove the grant the daemon relies on before the image is retained.
step "passwordless sudo proof"
sudo -H -u "${account}" sudo -n true < /dev/null \
  || { echo "passwordless sudo does not work for ${account}" >&2; exit 1; }
echo "==> privileged account ${account} baked with passwordless sudo"

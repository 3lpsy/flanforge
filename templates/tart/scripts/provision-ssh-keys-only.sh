#!/bin/bash
# Refuse password and keyboard-interactive SSH, and read login keys only from
# files root owns. Automatic login keeps the admin password recoverable from
# /etc/kcpassword, and a job owns its home. Runs last: Packer logs in by password.
set -Eeuo pipefail

trap 'echo "SSH hardening failed at ${BASH_SOURCE[0]}:${LINENO}" >&2' ERR

drop_in="${FLANFORGE_SSHD_DROP_IN:-/etc/ssh/sshd_config.d/000-flanforge-keys-only.conf}"
keys_dir="${FLANFORGE_AUTHORIZED_KEYS_DIR:-/private/etc/ssh/flanforge-authorized-keys}"
users_root="${FLANFORGE_USERS_ROOT:-/Users}"

staging="$(mktemp "${TMPDIR:-/tmp}/flanforge-sshd.XXXXXX")"
cleanup() { rm -f "${staging}"; }
trap cleanup EXIT

# A job could add a forced command to its own authorized_keys, so each account's
# key moves to a root-owned file and the home copy goes.
sudo install -d -m 0755 -o root -g wheel "${keys_dir}"
for account in runner prunner; do
  home_keys="${users_root}/${account}/.ssh/authorized_keys"
  sudo test -f "${home_keys}" || continue
  sudo install -m 0644 -o root -g wheel "${home_keys}" "${keys_dir}/${account}"
  sudo rm -f "${home_keys}"
done
sudo test -s "${keys_dir}/runner" \
  || { echo "the runner account has no SSH key to move" >&2; exit 1; }

# sshd keeps the first value it reads, and this name sorts before the base's own.
printf '%s\n' 'PasswordAuthentication no' 'KbdInteractiveAuthentication no' \
  "AuthorizedKeysFile ${keys_dir}/%u" 'PermitUserRC no' 'PermitUserEnvironment no' \
  > "${staging}"
sudo install -d -m 0755 -o root -g wheel "$(dirname "${drop_in}")"
sudo install -m 0644 -o root -g wheel "${staging}" "${drop_in}"

# Prove sshd reads it: a base whose sshd_config lacks the include keeps passwords.
effective="$(sudo /usr/sbin/sshd -T)" \
  || { echo "sshd could not report its effective configuration" >&2; exit 1; }
for setting in 'passwordauthentication no' 'kbdinteractiveauthentication no' \
  "authorizedkeysfile ${keys_dir}/%u" 'permituserrc no' 'permituserenvironment no'; do
  printf '%s\n' "${effective}" | grep -Fxiq "${setting}" \
    || { echo "sshd does not apply '${setting}'" >&2; exit 1; }
done
echo "==> SSH accepts public keys only, from root-owned files"

#!/usr/bin/env bash
# Exercise the Tart guest's host-key boot job against fake macOS tools under a
# fixture root. Whether sshd then presents the key is proven by test.sh.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-tart-host-key.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-tart-host-key."* ]]; then
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

helper="${template_dir}/guest/flanforge-host-key"
image_key="image-private-key"

die() { echo "Tart host-key boot job test: $1" >&2; exit 1; }

mode_of() { stat -c '%a' "$1" 2>/dev/null || stat -f '%Lp' "$1"; }

# mount_virtiofs "mounts" FAKE_SHARE by copying it in, and only under the
# daemon's tag; ssh-keygen derives a public line from the key's second line.
install_tools() {
  local root="$1"
  mkdir -p "${root}/sbin" "${root}/usr/bin" "${root}/etc/ssh"
  printf '%s\n' \
    '#!/usr/bin/env bash' \
    'printf "%s\n" "$1" >> "${FAKE_LOG}"' \
    '[ -n "${FAKE_SHARE}" ] && [ "$1" = flanforge-host-key ] || exit 1' \
    'cp -R "${FAKE_SHARE}/." "$2/"' > "${root}/sbin/mount_virtiofs"
  printf '%s\n' \
    '#!/usr/bin/env bash' \
    'printf "umount %s\n" "$1" >> "${FAKE_LOG}"' \
    'find "$1" -mindepth 1 -delete' > "${root}/sbin/umount"
  printf '%s\n' \
    '#!/usr/bin/env bash' \
    '[ "$1" = -y ] && [ "$2" = -f ] || exit 2' \
    'head -n 1 "$3" | grep -q "^-----BEGIN OPENSSH PRIVATE KEY-----$" || exit 1' \
    'printf "%s\n" "$(sed -n 2p "$3")"' > "${root}/usr/bin/ssh-keygen"
  chmod 0755 "${root}/sbin/mount_virtiofs" "${root}/sbin/umount" "${root}/usr/bin/ssh-keygen"
  printf '%s\n' "${image_key}" > "${root}/etc/ssh/ssh_host_ed25519_key"
  printf '%s\n' "ssh-ed25519 IMAGE" > "${root}/etc/ssh/ssh_host_ed25519_key.pub"
}

# Writes a share holding a private key whose derived public line is $2.
make_share() {
  mkdir -p "$1"
  printf '%s\n' '-----BEGIN OPENSSH PRIVATE KEY-----' "$2" '-----END OPENSSH PRIVATE KEY-----' \
    > "$1/ssh_host_ed25519_key"
}

run_case() {
  case_root="${test_root}/${1}"
  install_tools "${case_root}"
  set +e
  env FAKE_LOG="${case_root}/log" FAKE_SHARE="${2}" \
    bash "${helper}" --fixture-root "${case_root}" 2>"${case_root}/stderr"
  status=$?
  set -e
}

expect_image_key() {
  [ "$(cat "${case_root}/etc/ssh/ssh_host_ed25519_key")" = "${image_key}" ] \
    || die "$1: the image's key was replaced"
  [ -z "$(find "${case_root}/etc/ssh" -name '.ssh_host_ed25519_key.*')" ] \
    || die "$1: a staged key was left in /etc/ssh"
}

# 1. A shared key replaces the image's, private to root, with its public half
#    derived in the guest, and the share is unmounted again.
make_share "${test_root}/share-valid" "ssh-ed25519 AAAAMACHINE"
run_case valid "${test_root}/share-valid"
[ "${status}" -eq 0 ] || die "a valid key was refused: $(cat "${case_root}/stderr")"
cmp -s "${test_root}/share-valid/ssh_host_ed25519_key" "${case_root}/etc/ssh/ssh_host_ed25519_key" \
  || die "the shared key was not installed"
[ "$(cat "${case_root}/etc/ssh/ssh_host_ed25519_key.pub")" = "ssh-ed25519 AAAAMACHINE" ] \
  || die "the public half was not derived from the installed key"
[ "$(mode_of "${case_root}/etc/ssh/ssh_host_ed25519_key")" = 600 ] || die "the key is readable"
[ "$(mode_of "${case_root}/var/run/flanforge-host-key")" = 700 ] || die "the mountpoint is open"
grep -Fxq "umount ${case_root}/var/run/flanforge-host-key" "${case_root}/log" \
  || die "the share stayed mounted"
[ -z "$(find "${case_root}/etc/ssh" -name '.ssh_host_ed25519_key.*')" ] \
  || die "a staged key was left in /etc/ssh"

# 2. With no share, as in a Packer build or a plain clone, the image's key stays
#    and the helper gives up after its bounded attempts.
run_case unshared ""
[ "${status}" -eq 0 ] || die "a boot without a share failed"
expect_image_key "no share"
[ "$(grep -c '^flanforge-host-key$' "${case_root}/log")" -eq 30 ] \
  || die "the mount was not retried a bounded number of times"

# 3. A share with no key, or a link where the key should be, changes nothing.
mkdir -p "${test_root}/share-empty"
run_case empty "${test_root}/share-empty"
[ "${status}" -eq 0 ] || die "an empty share failed"
expect_image_key "an empty share"
mkdir -p "${test_root}/share-link"
ln -s /etc/hostname "${test_root}/share-link/ssh_host_ed25519_key"
run_case link "${test_root}/share-link"
[ "${status}" -eq 0 ] || die "a linked key failed"
expect_image_key "a linked key"

# 4. A key ssh-keygen cannot read, or one that is not Ed25519, fails the job and
#    leaves the image's key; the daemon then refuses the machine.
mkdir -p "${test_root}/share-garbage"
printf '%s\n' 'not a key' > "${test_root}/share-garbage/ssh_host_ed25519_key"
run_case garbage "${test_root}/share-garbage"
[ "${status}" -eq 1 ] || die "an unreadable key exited ${status}"
expect_image_key "an unreadable key"
make_share "${test_root}/share-rsa" "ssh-rsa AAAAMACHINE"
run_case rsa "${test_root}/share-rsa"
[ "${status}" -eq 1 ] || die "a non-Ed25519 key exited ${status}"
expect_image_key "a non-Ed25519 key"

# 5. Only the fixture flag is accepted, and only with an absolute root.
set +e
bash "${helper}" --anything >/dev/null 2>&1
[ "$?" -eq 64 ] || die "an unknown argument was accepted"
bash "${helper}" --fixture-root relative >/dev/null 2>&1
[ "$?" -eq 64 ] || die "a relative fixture root was accepted"
set -e

echo "Tart host-key boot job fake tests passed"

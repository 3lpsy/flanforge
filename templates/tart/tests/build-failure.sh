#!/usr/bin/env bash
# Drive build.sh against fake tart and packer to prove a failed build never
# waits on the Tart plugin's unbounded cleanup and never leaves its VM running,
# and that the base image is pinned unless the operator floats it.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
project_root="$(cd "${template_dir}/../.." && pwd)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-tart-build.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-tart-build."* ]]; then
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

die() { echo "Tart build failure test: $1" >&2; exit 1; }

# A private copy of the tree, so a developer's templates/tart/.env never leaks in.
tree="${test_root}/tree"
mkdir -p "${tree}/templates/tart" "${tree}/ci"
cp "${template_dir}/build.sh" "${tree}/templates/tart/"
cp -R "${project_root}/templates/shared" "${tree}/templates/"
cp "${project_root}/ci/forgejo-runner.env" "${tree}/ci/"

fake_bin="${test_root}/bin"
vm_root="${test_root}/vms"
log="${test_root}/calls"
mkdir -p "${fake_bin}" "${vm_root}" "${test_root}/home" "${test_root}/tart"

# A VM exists while its marker file does; packer's build creates it.
printf '%s\n' \
  '#!/usr/bin/env bash' \
  'printf "tart %s\n" "$*" >> "${FAKE_LOG}"' \
  'vm="${FAKE_VM_ROOT}/${!#}"' \
  'case "$1" in' \
  '  get) [ -e "${vm}" ] ;;' \
  '  pull) exit 0 ;;' \
  '  stop) exit 0 ;;' \
  '  delete) rm -f "${vm}" ;;' \
  '  *) exit 2 ;;' \
  'esac' > "${fake_bin}/tart"
printf '%s\n' \
  '#!/usr/bin/env bash' \
  'printf "packer %s\n" "$*" >> "${FAKE_LOG}"' \
  '[ "$1" = build ] || exit 0' \
  '[ "${FAKE_CREATES_VM}" = false ] || : > "${FAKE_VM_ROOT}/flanforge-test"' \
  'exit "${FAKE_BUILD_STATUS}"' > "${fake_bin}/packer"
printf '%s\n' '#!/usr/bin/env bash' 'echo "${!#}: Mach-O 64-bit executable arm64"' \
  > "${fake_bin}/file"
printf '%s\n' '#!/usr/bin/env bash' 'grep -q "^ssh-ed25519 " "${!#}" && echo "256 SHA256:fixture (ED25519)"' \
  > "${fake_bin}/ssh-keygen"
chmod 0755 "${fake_bin}"/*

printf 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFlanForgeFixtureKeyOnly flanforge\n' \
  > "${test_root}/guest.pub"
printf 'not a real runner\n' > "${test_root}/forgejo-runner"

run_build() {
  : > "${log}"
  env -i PATH="${fake_bin}:/usr/bin:/bin" HOME="${test_root}/home" \
    FAKE_LOG="${log}" FAKE_VM_ROOT="${vm_root}" \
    FAKE_BUILD_STATUS="${FAKE_BUILD_STATUS:-1}" \
    FAKE_CREATES_VM="${FAKE_CREATES_VM:-true}" \
    ${TART_BASE_IMAGE:+"TART_BASE_IMAGE=${TART_BASE_IMAGE}"} \
    TART_HOME="${test_root}/tart" \
    TART_VM_NAME=flanforge-test \
    FLANFORGE_GUEST_SSH_PUBLIC_KEY_FILE="${test_root}/guest.pub" \
    FLANFORGE_ADMIN_PASSWORD=fixture-password-0123 \
    bash "${tree}/templates/tart/build.sh" --skip-smoke "${test_root}/forgejo-runner" \
    > "${test_root}/output" 2>&1
}

# 1. A failed build skips the plugin's cleanup, then is stopped within a bound
#    and deleted.
if run_build; then
  die "a failed packer build reported success"
fi
grep -q '^packer build .*-on-error=abort' "${log}" \
  || die "packer build does not skip the plugin's unbounded cleanup"
grep -q '^packer build .*-timestamp-ui' "${log}" || die "the build log carries no timestamps"
grep -qx 'tart stop --timeout 30 flanforge-test' "${log}" \
  || die "the failed build's VM was not stopped within a bound"
grep -qx 'tart delete flanforge-test' "${log}" || die "the failed build's VM was kept"
[ ! -e "${vm_root}/flanforge-test" ] || die "the failed build's VM survived"

# 2. A failure before the VM exists touches nothing in Tart.
if FAKE_CREATES_VM=false run_build; then
  die "a build that never created its VM reported success"
fi
! grep -Eq '^tart (stop|delete)' "${log}" || die "a VM that never existed was stopped or deleted"

# 3. A successful build is left to Packer, which stops it on its own.
FAKE_BUILD_STATUS=0 run_build || die "a successful build failed: $(cat "${test_root}/output")"
! grep -Eq '^tart (stop|delete)' "${log}" || die "a successful build's VM was stopped or deleted"
grep -qx 'tart pull ghcr.io/cirruslabs/macos-tahoe-xcode:27.2' "${log}" \
  || die "the default base image is not the pinned version tag"
! grep -q 'floats' "${test_root}/output" || die "the pinned default drew the floating-tag warning"

# 4. A floating base image still builds, with a warning. Step 3 left its VM,
#    which build.sh rightly refuses to overwrite, so it goes first.
rm -f "${vm_root}/flanforge-test"
TART_BASE_IMAGE=ghcr.io/cirruslabs/macos-tahoe-xcode:latest FAKE_BUILD_STATUS=0 run_build \
  || die "a floating base image was refused: $(cat "${test_root}/output")"
grep -q "warning: TART_BASE_IMAGE .* floats" "${test_root}/output" \
  || die "a floating base image drew no warning"

echo "Tart build failure handling fake tests passed"

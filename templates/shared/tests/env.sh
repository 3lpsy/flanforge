#!/usr/bin/env bash
# Exercise template-local settings: each template reads only its own .env, never the repository root's.
set -Eeuo pipefail

shared_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
project_root="$(cd "${shared_dir}/../.." && pwd)"
# shellcheck source=../env.sh
source "${shared_dir}/env.sh"

die() {
  echo "error: $*" >&2
  exit 1
}

test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-env-tests.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-env-tests."* ]]; then
    chmod -R u+w "${test_root}" 2>/dev/null || true
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

tart_dir="${test_root}/templates/tart"
libvirt_dir="${test_root}/templates/libvirt"
mkdir -p "${tart_dir}" "${libvirt_dir}"
printf '%s\n' 'TEMPLATE_SCOPE=root' 'ROOT_ONLY=loaded' > "${test_root}/.env"
printf '%s\n' 'TEMPLATE_SCOPE=tart' > "${tart_dir}/.env"
printf '%s\n' 'TEMPLATE_SCOPE=libvirt' > "${libvirt_dir}/.env"
chmod 0400 "${test_root}/.env" "${tart_dir}/.env" "${libvirt_dir}/.env"

tart_before="$(cksum "${tart_dir}/.env")"
tart_result="$(
  unset TEMPLATE_SCOPE ROOT_ONLY
  load_template_environment "${tart_dir}" >/dev/null
  printf '%s:%s:%s\n' "${TEMPLATE_SCOPE}" "${ROOT_ONLY:-unset}" \
    "$(env | awk -F= '$1 == "TEMPLATE_SCOPE" { print $2 }')"
)"
[ "${tart_result}" = tart:unset:tart ] || die "Tart-local settings were not loaded alone"
[ "$(cksum "${tart_dir}/.env")" = "${tart_before}" ] \
  || die "Tart loading modified its template environment file"

libvirt_result="$(
  unset TEMPLATE_SCOPE ROOT_ONLY
  load_template_environment "${libvirt_dir}" >/dev/null
  printf '%s:%s\n' "${TEMPLATE_SCOPE}" "${ROOT_ONLY:-unset}"
)"
[ "${libvirt_result}" = libvirt:unset ] || die "libvirt settings were not isolated"

# Without its own .env a template loads nothing, even beside a repository-root .env.
find "${tart_dir}" -name .env -delete
absent_result="$(
  unset TEMPLATE_SCOPE ROOT_ONLY
  load_template_environment "${tart_dir}"
  printf '%s:%s\n' "${TEMPLATE_SCOPE:-unset}" "${ROOT_ONLY:-unset}"
)"
[ "${absent_result}" = unset:unset ] || die "Tart loaded settings from outside its template directory"

(
  set +a
  load_template_environment "${libvirt_dir}" >/dev/null
  case "$-" in
    *a*) die "environment loading enabled allexport in its caller" ;;
  esac
)
(
  set -a
  load_template_environment "${libvirt_dir}" >/dev/null
  case "$-" in
    *a*) ;;
    *) die "environment loading disabled caller allexport" ;;
  esac
)

invalid_dir="${test_root}/templates/invalid"
mkdir -p "${invalid_dir}/.env"
if (load_template_environment "${invalid_dir}") >/dev/null 2>&1; then
  die "a non-file template environment was accepted"
fi

if grep -Eq '^[[:space:]]*set[[:space:]]+dotenv-load' "${project_root}/justfile"; then
  die "Just still loads a repository-wide environment file"
fi

echo "template environment loading tests passed"

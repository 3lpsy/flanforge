#!/usr/bin/env bash
# Exercise the runner shell provisioner against a fixture root. Whether zsh in
# the guest reads the moved file is proven by provision-verify.sh and test.sh.
# shellcheck disable=SC2016 # The expected lines are zsh source, not this shell's.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-tart-runner-shell.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-tart-runner-shell."* ]]; then
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

provisioner="${template_dir}/scripts/provision-runner-shell.sh"
fake_bin="${test_root}/bin"
mkdir -p "${fake_bin}"

die() { echo "Tart runner shell provisioner test: $1" >&2; exit 1; }

# sudo runs its command unprivileged; install drops the owner and group it cannot set.
printf '%s\n' \
  '#!/usr/bin/env bash' \
  'set -Eeuo pipefail' \
  'if [ "$1" = install ]; then' \
  '  arguments=()' \
  '  shift' \
  '  while [ "$#" -gt 0 ]; do' \
  '    case "$1" in -o|-g) shift 2 ;; *) arguments+=("$1"); shift ;; esac' \
  '  done' \
  '  exec /usr/bin/install "${arguments[@]}"' \
  'fi' \
  'exec "$@"' > "${fake_bin}/sudo"
chmod 0755 "${fake_bin}/sudo"

# A guest as the earlier provisioners leave it: routing first, then the toolchain lines.
prepare_case() {
  case_root="${test_root}/${1}"
  mkdir -p "${case_root}/tmp" "${case_root}/private/etc" \
    "${case_root}/Users/runner/.config/flanforge" "${case_root}/opt/homebrew/bin"
  printf '%s\n' '#!/usr/bin/env bash' \
    '[ "$*" = "shellenv zsh" ] || exit 2' \
    'printf "export HOMEBREW_PREFIX=\"/opt/homebrew\";\n"' > "${case_root}/opt/homebrew/bin/brew"
  chmod 0755 "${case_root}/opt/homebrew/bin/brew"
  printf '%s\n' '# the base image' > "${case_root}/private/etc/zshenv"
  printf '%s\n' 'export CHILLED_PROXY_URL=https://deps.example' \
    > "${case_root}/Users/runner/.config/flanforge/dependency-routing.zsh"
  printf '%s\n' \
    'source "$HOME/.config/flanforge/dependency-routing.zsh"' \
    'eval "$(/opt/homebrew/bin/brew shellenv)"' \
    'source "$HOME/.cargo/env"' \
    'export PATH="$HOME/bin:$PATH"' > "${case_root}/Users/runner/.zshenv"
}

run_case() {
  env PATH="${fake_bin}:${PATH}" TMPDIR="${test_root}/${1}/tmp" \
    FLANFORGE_GUEST_ROOT="${test_root}/${1}" bash "${provisioner}"
}

# 1. Sourced files and brew's environment are inlined, and only runner's shell is redirected.
prepare_case moved
run_case moved >/dev/null || die "a provisioned guest was refused"
moved="${test_root}/moved/private/etc/flanforge/zsh/runner/.zshenv"
cmp -s <(printf '%s\n' \
  'export CHILLED_PROXY_URL=https://deps.example' \
  'export HOMEBREW_PREFIX="/opt/homebrew";' \
  'export PATH="$HOME/.cargo/bin:$PATH"' \
  'export PATH="$HOME/bin:$PATH"') "${moved}" \
  || die "the moved .zshenv is not the provisioned one with its sources inlined"
cmp -s <(printf '%s\n' '# the base image' \
  'if [[ ${USERNAME} == runner ]]; then ZDOTDIR=/private/etc/flanforge/zsh/runner; fi') \
  "${test_root}/moved/private/etc/zshenv" \
  || die "/etc/zshenv does not keep its base lines and redirect runner alone"
[ ! -e "${test_root}/moved/Users/runner/.zshenv" ] || die "the runner-owned .zshenv was kept"
[ ! -e "${test_root}/moved/Users/runner/.config/flanforge/dependency-routing.zsh" ] \
  || die "the runner-owned routing file was kept"
[ -z "$(ls -A "${test_root}/moved/tmp")" ] || die "a staging copy was kept"

# 2. A custom line that sources a file the job account can edit fails the build.
prepare_case custom
printf '%s\n' '  . "$HOME/.custom-env"' >> "${test_root}/custom/Users/runner/.zshenv"
if run_case custom >/dev/null 2>&1; then
  die "a .zshenv that sources a runner-owned file was accepted"
fi
[ -e "${test_root}/custom/Users/runner/.zshenv" ] || die "a refused build still moved the file"

echo "Tart runner shell provisioner fake tests passed"

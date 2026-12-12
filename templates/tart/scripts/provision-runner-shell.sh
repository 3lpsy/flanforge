#!/bin/bash
# Move the job account's zsh startup into root-owned files. The daemon runs the
# recycle gate over SSH as that account, so a job must not decide what that
# shell runs before the gate does.
# shellcheck disable=SC2016 # The startup lines are written for zsh to expand.
set -Eeuo pipefail

trap 'echo "runner shell provisioning failed at ${BASH_SOURCE[0]}:${LINENO}" >&2' ERR

# Every path is under this prefix, which is empty in a guest; only the fixture test sets it.
guest_root="${FLANFORGE_GUEST_ROOT:-}"
[[ -z "${guest_root}" || ( "${guest_root}" = /* && "${guest_root}" != *..* ) ]] \
  || { echo "invalid guest root" >&2; exit 1; }
runner_home="${guest_root}/Users/runner"
zdotdir=/private/etc/flanforge/zsh/runner
system_zshenv="${guest_root}/private/etc/zshenv"
route_file="${runner_home}/.config/flanforge/dependency-routing.zsh"
source_routes='source "$HOME/.config/flanforge/dependency-routing.zsh"'
source_cargo='source "$HOME/.cargo/env"'
brew_shellenv='eval "$(/opt/homebrew/bin/brew shellenv)"'
# zsh reads /etc/zshenv before choosing ZDOTDIR, and sets USERNAME from the real uid.
select_zdotdir="if [[ \${USERNAME} == runner ]]; then ZDOTDIR=${zdotdir}; fi"

staging="$(mktemp "${TMPDIR:-/tmp}/flanforge-zshenv.XXXXXX")"
cleanup() { rm -f "${staging}" "${staging}.system"; }
trap cleanup EXIT

sudo test -f "${runner_home}/.zshenv" \
  || { echo "the runner account has no .zshenv to move" >&2; exit 1; }
# What the provisioners source or evaluate is inlined: routing and cargo read files
# the job account can edit, and brew reads HOMEBREW_ values from its home.
while IFS= read -r line || [ -n "${line}" ]; do
  case "${line}" in
    "${source_routes}") sudo cat "${route_file}" | tee -a "${staging}" >/dev/null ;;
    "${source_cargo}") printf '%s\n' 'export PATH="$HOME/.cargo/bin:$PATH"' >> "${staging}" ;;
    "${brew_shellenv}") "${guest_root}/opt/homebrew/bin/brew" shellenv zsh >> "${staging}" ;;
    *)
      if [[ "${line}" =~ ^[[:space:]]*(source|\.|eval)[[:space:]] ]]; then
        echo "runner .zshenv sources or evaluates what the job account can edit: ${line}" >&2
        exit 1
      fi
      printf '%s\n' "${line}" >> "${staging}"
      ;;
  esac
done < <(sudo cat "${runner_home}/.zshenv")

for directory in /private/etc/flanforge /private/etc/flanforge/zsh "${zdotdir}"; do
  sudo install -d -m 0755 -o root -g wheel "${guest_root}${directory}"
done
sudo install -m 0644 -o root -g wheel "${staging}" "${guest_root}${zdotdir}/.zshenv"
if ! sudo grep -Fqx "${select_zdotdir}" "${system_zshenv}" 2>/dev/null; then
  { sudo cat "${system_zshenv}" 2>/dev/null || true; printf '%s\n' "${select_zdotdir}"; } \
    > "${staging}.system"
  sudo install -m 0644 -o root -g wheel "${staging}.system" "${system_zshenv}"
fi
sudo rm -f "${runner_home}/.zshenv" "${route_file}"
echo "==> runner zsh startup is root-owned at ${zdotdir}"

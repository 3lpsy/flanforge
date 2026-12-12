#!/usr/bin/env bash
# Clone the retained Tart template, exercise it over SSH exactly as the daemon
# does, and delete the clone. This is the job-time path: the runner account
# logging in over SSH, not the administrator session Packer provisions through.
# shellcheck disable=SC2154 # Sourced dependency derivation owns route outputs.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
project_root="$(cd "${template_dir}/../.." && pwd)"
# shellcheck source=../shared/env.sh
source "${template_dir}/../shared/env.sh"
# shellcheck source=../shared/dependencies/routes.sh
source "${template_dir}/../shared/dependencies/routes.sh"

die() {
  echo "error: $*" >&2
  exit 1
}

usage() {
  printf '%s\n' \
    "Usage:" \
    "  ${0##*/} [--keep] [template-name]" \
    "  ${0##*/} -h | --help | help" \
    "" \
    "Clone the built template, check it over SSH as the runner account, boot" \
    "the prewarmed simulator and verify its service disappears on recycle." \
    "" \
    "Each clone gets its own SSH host key over a read-only share, as the daemon" \
    "gives it, and is reached only through that key's pin. A second clone boots" \
    "beside the first to prove the two keys differ, so two VM slots must be free." \
    "" \
    "--keep leaves the clone running for manual inspection and prints how to" \
    "reach it. Settings load from templates/tart/.env as trusted shell syntax." \
    "" \
    "Environment:" \
    "  TART_VM_NAME                          Template to clone (default: flanforge-base)" \
    "  TART_HOME                             Tart storage (default: ~/.tart)" \
    "  FLANFORGE_GUEST_SSH_PUBLIC_KEY_FILE   Guest public key; its private half is used" \
    "  FLANFORGE_PRIVILEGED_ACCOUNT          Also check prunner and its sudo (default: true)" \
    "  FLANFORGE_PRIVILEGED_SSH_PUBLIC_KEY_FILE  prunner's public key (default: the guest key)" \
    "  FLANFORGE_PREWARM_TARGET              Simulator expected present (default: iPhone 17 Pro)" \
    "  FLANFORGE_TAILSCALE_ENABLED           Also check the retained tailnet login" \
    "  FLANFORGE_TEST_GIT_HOST               Forge host to reach on 443 and 22" \
    "  SERVICES_ROOT_DOMAIN                  Also check baked dependency routing" >&2
}

keep_clone=false
positional_argument_count=0
template_argument=""
for argument in "$@"; do
  case "${argument}" in
    -h|--help|help)
      usage
      exit 0
      ;;
    --keep)
      keep_clone=true
      ;;
    -*)
      usage
      die "unknown option '${argument}'"
      ;;
    *)
      template_argument="${argument}"
      positional_argument_count=$((positional_argument_count + 1))
      ;;
  esac
done

load_template_environment "${template_dir}"

[ "${positional_argument_count}" -le 1 ] || {
  usage
  die "at most one template name may be provided"
}

command -v tart >/dev/null 2>&1 \
  || die "tart is required (brew install cirruslabs/cli/tart)"
command -v ssh >/dev/null 2>&1 || die "ssh is required"
command -v ssh-keygen >/dev/null 2>&1 || die "ssh-keygen is required"
command -v ssh-keyscan >/dev/null 2>&1 || die "ssh-keyscan is required"

template_name="${template_argument:-${TART_VM_NAME:-flanforge-base}}"
[[ "${template_name}" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$ ]] \
  || die "template name contains unsupported characters"
tart get "${template_name}" >/dev/null 2>&1 \
  || die "Tart VM '${template_name}' not found; build it with templates/tart/build.sh"

prewarm_target="${FLANFORGE_PREWARM_TARGET:-iPhone 17 Pro}"
[[ "${prewarm_target}" =~ ^[A-Za-z0-9][A-Za-z0-9._()\ -]{0,79}$ ]] \
  || die "prewarm target contains unsupported characters"
tailscale_enabled="${FLANFORGE_TAILSCALE_ENABLED:-false}"
services_root_domain="${SERVICES_ROOT_DOMAIN:-}"
derive_dependency_proxy_routes "${services_root_domain}" \
  || die "SERVICES_ROOT_DOMAIN must be a valid DNS name"

# Reachability of the forge is a tailnet policy question, so it is only checked
# when the deployment names a host to try.
git_host="${FLANFORGE_TEST_GIT_HOST:-}"
if [ -n "${git_host}" ]; then
  [[ "${git_host}" =~ ^[A-Za-z0-9]([A-Za-z0-9.-]{0,253}[A-Za-z0-9])?$ ]] \
    || die "FLANFORGE_TEST_GIT_HOST must be a hostname"
fi

runner_pin_file="${project_root}/ci/forgejo-runner.env"
[ -f "${runner_pin_file}" ] || die "runner pin not found at '${runner_pin_file}'"
runner_version="$(sed -n 's/^FORGEJO_RUNNER_VERSION=//p' "${runner_pin_file}")"
[[ "${runner_version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] \
  || die "Forgejo Runner version pin is invalid"

# The daemon authenticates with the private half of the provisioned guest key.
default_guest_identity="${HOME}/Library/Application Support/flanforge/guest-ssh-key"
guest_public_key="${FLANFORGE_GUEST_SSH_PUBLIC_KEY_FILE:-${default_guest_identity}.pub}"
guest_identity="${guest_public_key%.pub}"
[ -f "${guest_identity}" ] \
  || die "guest SSH private key not found at '${guest_identity}'"
privileged_account="${FLANFORGE_PRIVILEGED_ACCOUNT:-true}"
[[ "${privileged_account}" =~ ^(true|false)$ ]] \
  || die "FLANFORGE_PRIVILEGED_ACCOUNT must be true or false"
privileged_public_key="${FLANFORGE_PRIVILEGED_SSH_PUBLIC_KEY_FILE:-${guest_public_key}}"
privileged_identity="${privileged_public_key%.pub}"
if [ "${privileged_account}" = true ]; then
  [ -f "${privileged_identity}" ] \
    || die "privileged SSH private key not found at '${privileged_identity}'"
fi

clone_name="${template_name}-test-$$"
second_clone="${clone_name}-b"
work_dir=""
created_clones=()

delete_clone() {
  echo "==> deleting $1"
  tart stop "$1" >/dev/null 2>&1 || true
  tart delete "$1" >/dev/null 2>&1 \
    || echo "warning: could not delete '$1'; remove it manually" >&2
}

cleanup() {
  local status=$?
  local name
  for name in "${created_clones[@]}"; do
    [ "${keep_clone}" = true ] && [ "${name}" = "${clone_name}" ] && continue
    delete_clone "${name}"
  done
  if [ -n "${work_dir}" ] && [ "${keep_clone}" != true ]; then
    rm -rf "${work_dir}"
  fi
  return "${status}"
}
trap cleanup EXIT
trap 'exit 130' HUP INT TERM

work_dir="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-test-host-keys.XXXXXX")" \
  || die "cannot create a temporary host-key directory"
chmod 0700 "${work_dir}"

# The daemon's layout: the private half alone in a share, the public half pinned
# under the machine's own alias. Prints the pin file.
make_host_key() {
  local name="$1"
  local share="${work_dir}/${name}/share"
  mkdir -m 0700 "${work_dir}/${name}" "${share}"
  ssh-keygen -q -t ed25519 -N '' -C '' -f "${share}/ssh_host_ed25519_key" \
    || die "cannot generate a host key for ${name}"
  printf 'flanforge-%s %s\n' "${name}" "$(cat "${share}/ssh_host_ed25519_key.pub")" \
    > "${work_dir}/${name}/known_hosts"
  rm -f "${share}/ssh_host_ed25519_key.pub"
  chmod 0600 "${work_dir}/${name}/known_hosts"
}

# Clones and boots one machine with its key shared exactly as the daemon passes
# it, and leaves the address it reports in booted_ip.
booted_ip=""
boot_clone() {
  local name="$1"
  booted_ip=""
  echo "==> cloning ${template_name} -> ${name}"
  tart clone "${template_name}" "${name}"
  created_clones+=("${name}")
  make_host_key "${name}"
  echo "==> starting ${name}"
  tart run "${name}" --no-graphics \
    --dir="${work_dir}/${name}/share:ro,tag=flanforge-host-key" >/dev/null &
  local tart_pid=$!
  for _ in $(seq 1 60); do
    kill -0 "${tart_pid}" 2>/dev/null \
      || die "the Tart process for ${name} exited before the guest was reachable"
    booted_ip="$(tart ip "${name}" 2>/dev/null || true)"
    [ -z "${booted_ip}" ] || break
    sleep 2
  done
  [ -n "${booted_ip}" ] || die "${name} did not report an address within 120s"
}

# The Ed25519 key a machine presents right now, or nothing.
presented_key() {
  ssh-keyscan -T 10 -t ed25519 "$1" 2>/dev/null | awk '$2 == "ssh-ed25519" { print $3; exit }'
}

pinned_key() { awk '{ print $3 }' "${work_dir}/$1/known_hosts"; }

# Waits until a machine presents its own pinned key: the boot job installs it
# shortly after sshd first answers with the template's.
await_pinned_key() {
  for _ in $(seq 1 45); do
    [ "$(presented_key "$2")" = "$(pinned_key "$1")" ] && return 0
    sleep 2
  done
  return 1
}

boot_clone "${clone_name}"
guest_ip="${booted_ip}"
echo "==> guest address: ${guest_ip}"

ssh_options=(
  -o BatchMode=yes
  -o IdentitiesOnly=yes
  -o StrictHostKeyChecking=yes
  -o UserKnownHostsFile="${work_dir}/${clone_name}/known_hosts"
  -o HostKeyAlias="flanforge-${clone_name}"
  -o ConnectTimeout=10
)

run_remote() {
  ssh "${ssh_options[@]}" -i "${guest_identity}" "runner@${guest_ip}" "$@"
}

# The daemon's tailnet join logs in this way, with its own key when one is set.
run_privileged() {
  ssh "${ssh_options[@]}" -i "${privileged_identity}" "prunner@${guest_ip}" "$@"
}

# Host-side checks, which see the guest only as another machine on its network.
run_local() { eval "$1"; }

for _ in $(seq 1 45); do
  if run_remote true >/dev/null 2>&1; then
    break
  fi
  sleep 2
done
run_remote true >/dev/null 2>&1 \
  || die "cannot reach the guest as 'runner' through its pinned host key; the boot job, identity or account is wrong"

checks_run=0
checks_failed=0

check() {
  check_as run_remote "$@"
}

check_as() {
  local remote="$1"
  local label="$2"
  shift 2
  checks_run=$((checks_run + 1))
  local output
  if output="$("${remote}" "$@" 2>&1)"; then
    printf '  ok   %s\n' "${label}"
    if [ -n "${output}" ]; then
      printf '%s\n' "${output}" | head -n 8 | sed 's/^/         /'
    fi
  else
    checks_failed=$((checks_failed + 1))
    printf '  FAIL %s\n' "${label}"
    printf '%s\n' "${output}" | head -n 6 | sed 's/^/         /'
  fi
}

echo
echo "==> host key"
check_as run_local "presents the host key generated for this clone" \
  'test "$(presented_key "${guest_ip}")" = "$(pinned_key "${clone_name}")"'
check "the installed key is private to root" \
  'test "$(stat -f %u:%Lp /etc/ssh/ssh_host_ed25519_key)" = 0:600'
# The boot job unmounts the share just after it installs the key.
check "the key share is no longer mounted" \
  'for _ in 1 2 3 4 5; do mount | grep -Fq flanforge-host-key || exit 0; sleep 1; done; exit 1'
# Booted beside the first and deleted at once, so the rest runs on one VM slot.
boot_clone "${second_clone}"
check_as run_local "a second clone presents its own key, not the first's" \
  "await_pinned_key '${second_clone}' '${booted_ip}' &&
   test \"\$(pinned_key '${second_clone}')\" != \"\$(pinned_key '${clone_name}')\""
delete_clone "${second_clone}"
created_clones=("${clone_name}")

echo
echo "==> account"
check "logs in as runner" 'test "$(id -un)" = runner'
check "home is /Users/runner" 'test "$HOME" = /Users/runner'
check "is not an administrator" '! id -Gn | tr " " "\n" | grep -Fxq admin'
check "has no passwordless sudo" '! sudo -n true 2>/dev/null'

echo
echo "==> remote login"
# A "none" attempt makes sshd list every method it would accept.
check_as run_local "admin is offered public keys only" \
  '{ ssh "${ssh_options[@]}" -o PreferredAuthentications=none "admin@${guest_ip}" true 2>&1 || true; } | grep -Fq "Permission denied (publickey)."'
# The guest's own VNC and Remote Management take the admin password; neither may answer.
check_as run_local "Screen Sharing refuses connections" '! nc -z -G 5 -w 5 "${guest_ip}" 5900'
check_as run_local "Remote Management refuses connections" '! nc -z -G 5 -w 5 "${guest_ip}" 3283'

# The recycle gate runs over this login as the job account, so nothing the account owns may steer it.
check "zsh startup is root-owned" \
  'test "$(stat -f %u /private/etc/flanforge/zsh/runner/.zshenv)" = 0 && test ! -e "$HOME/.zshenv"'
check "SSH keys are root-owned" \
  'test "$(stat -f %u /private/etc/ssh/flanforge-authorized-keys/runner)" = 0 && test ! -e "$HOME/.ssh/authorized_keys"'

echo
echo "==> privileged account"
if [ "${privileged_account}" = true ]; then
  check_as run_privileged "logs in as prunner" 'test "$(id -un)" = prunner'
  check_as run_privileged "is not an administrator" '! id -Gn | tr " " "\n" | grep -Fxq admin'
  check_as run_privileged "has passwordless sudo" 'sudo -n true'
else
  check "is absent as configured" '! id -u prunner >/dev/null 2>&1'
fi

echo
echo "==> login environment"
check "login PATH" 'zsh -lc "echo \$PATH"'
check "Homebrew is on the login PATH" 'zsh -lc "command -v brew"'
check "Cargo is on the login PATH" 'zsh -lc "command -v cargo"'

echo
echo "==> Forgejo Runner"
check "binary is present and executable" 'test -x /Users/runner/bin/forgejo-runner'
check "binary runs and reports v${runner_version}" \
  "/Users/runner/bin/forgejo-runner --version | grep -Eq 'v?${runner_version}' && /Users/runner/bin/forgejo-runner --version"

echo
echo "==> Apple toolchain"
check "xcodebuild" 'xcodebuild -version'
check "iphoneos SDK" 'xcrun --sdk iphoneos --show-sdk-path'
check "iphonesimulator SDK" 'xcrun --sdk iphonesimulator --show-sdk-path'
check "an iOS runtime is installed" \
  'xcrun simctl list runtimes | awk "/^iOS / && \$0 !~ /unavailable/ { found = 1 } END { exit found ? 0 : 1 }"'
check "prewarm target '${prewarm_target}' exists" \
  "xcrun simctl list devices available | grep -F '${prewarm_target}'"

echo
echo "==> CI tools"
check "rustc" 'zsh -lc "rustc --version"'
check "iOS Rust targets" \
  'zsh -lc "rustup target list --installed | grep -Fx aarch64-apple-ios && rustup target list --installed | grep -Fx aarch64-apple-ios-sim"'
check "just" 'zsh -lc "just --version"'
check "cargo-nextest" 'zsh -lc "cargo nextest --version"'
check "sccache" 'zsh -lc "sccache --version"'
check "node" 'zsh -lc "node --version"'
check "bun" 'zsh -lc "bun --version"'
check "uv" 'zsh -lc "uv --version"'
check "xcodegen" 'zsh -lc "xcodegen --version"'
check "typeshare" 'zsh -lc "typeshare --version"'

if [ -n "${services_root_domain}" ]; then
  echo
  echo "==> dependency routing"
  check "noninteractive environment inherits dependency routes" \
    "test \"\${BUN_CONFIG_REGISTRY:-}\" = '${dependency_npm_registry_url}' &&
     test \"\${PIP_INDEX_URL:-}\" = '${dependency_python_index_url}' &&
     test \"\${UV_DEFAULT_INDEX:-}\" = '${dependency_python_index_url}' &&
     test \"\${PYTORCH_REGISTRY:-}\" = '${dependency_pytorch_index_url}' &&
     test \"\${FLANFORGE_PYTORCH_INDEX_URL:-}\" = '${dependency_pytorch_index_url}' &&
     test \"\${CHILLED_PROXY_URL:-}\" = '${dependency_proxy_url}' &&
     test -z \"\${SERVICES_ROOT_DOMAIN:-}\" &&
     test \"\${GRADLE_USER_HOME:-}\" = /Users/runner/.gradle"
  check "Cargo source replacement is baked" \
    "grep -Fqx 'replace-with = \"chilled-proxy\"' /Users/runner/.cargo/config.toml &&
     grep -Fqx 'registry = \"sparse+${dependency_cargo_index_url}\"' /Users/runner/.cargo/config.toml"
  check "npm and Python client configuration is baked" \
    "grep -Fqx 'registry=${dependency_npm_registry_url}' /Users/runner/.npmrc &&
     grep -Fqx 'index-url = ${dependency_python_index_url}' /etc/pip.conf &&
     grep -Fqx 'url = \"${dependency_python_index_url}\"' /etc/uv/uv.toml"
  check "Maven mirrors are narrow" \
    "grep -Fqx '      <url>${dependency_maven_repository_url}</url>' /Users/runner/.m2/settings.xml &&
     grep -Fqx '      <mirrorOf>central</mirrorOf>' /Users/runner/.m2/settings.xml &&
     grep -Fqx '      <url>${dependency_google_maven_repository_url}</url>' /Users/runner/.m2/settings.xml &&
     grep -Fqx '      <mirrorOf>google</mirrorOf>' /Users/runner/.m2/settings.xml &&
     ! grep -Eq '<mirrorOf>[[:space:]]*\*[[:space:]]*</mirrorOf>' /Users/runner/.m2/settings.xml"
  check "Gradle routing is installed" \
    "cmp /etc/gradle/init.d/chilled-proxy.init.gradle /Users/runner/.gradle/init.d/chilled-proxy.init.gradle &&
     grep -Fqx 'systemProp.chilled.proxy.url=${dependency_proxy_url}' /Users/runner/.gradle/gradle.properties"
else
  check "dependency routing is absent as configured" \
    'test ! -e /Users/runner/.config/flanforge/dependency-routing.zsh &&
     test ! -e /Users/runner/.gradle/init.d/chilled-proxy.init.gradle &&
     test ! -e /Users/runner/.m2/settings.xml &&
     test ! -e /etc/gradle/init.d/chilled-proxy.init.gradle &&
     test -z "${SERVICES_ROOT_DOMAIN:-}"'
fi

echo
echo "==> Tailscale"
check "CLI is present" '/opt/homebrew/bin/tailscale version'
# The runner account can only reach the daemon when it is the configured
# operator, which is the property a fresh login is most likely to have lost.
check "runner is the Tailscale operator" '/opt/homebrew/bin/tailscale debug prefs >/dev/null'
if [ "${tailscale_enabled}" = true ]; then
  check "retained login is Running" \
    '/opt/homebrew/bin/tailscale status --json | grep -Eq "\"BackendState\"[[:space:]]*:[[:space:]]*\"Running\""'
  check "status" '/opt/homebrew/bin/tailscale status'
  if [ -n "${git_host}" ]; then
    # Git over the tailnet is what every job needs first: the web API for
    # checkout and artifacts, and SSH for push.
    check "reaches ${git_host}:443" "nc -z -G 5 -w 5 '${git_host}' 443"
    check "reaches ${git_host}:22" "nc -z -G 5 -w 5 '${git_host}' 22"
  fi
else
  check "is logged out as configured" \
    '! /opt/homebrew/bin/tailscale status --json 2>/dev/null | grep -Eq "\"BackendState\"[[:space:]]*:[[:space:]]*\"Running\""'
fi

echo
echo "==> recycle gate"
# Recycle logs out of Tailscale, so it runs after the account and connectivity checks.
check "recycle removes the booted simulator service" \
  "PATH=/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/libexec /bin/bash -s -- '${prewarm_target}'" \
  < "${template_dir}/scripts/check-simulator-recycle.sh"

echo
if [ "${keep_clone}" = true ]; then
  echo "Clone '${clone_name}' left running at ${guest_ip}."
  echo "  ssh -o UserKnownHostsFile='${work_dir}/${clone_name}/known_hosts'" \
    "-o HostKeyAlias='flanforge-${clone_name}' -i '${guest_identity}' runner@${guest_ip}"
  echo "  tart stop '${clone_name}' && tart delete '${clone_name}' && rm -rf '${work_dir}'"
fi

echo "${checks_run} checks run, ${checks_failed} failed."
[ "${checks_failed}" -eq 0 ] || exit 1
echo "Template '${template_name}' is usable over the job-time path."

#!/usr/bin/env bash
# Exercise every recycle gate against stubbed guest tools. Runs anywhere: the
# helper resolves launchctl, security and simctl under a fixture root, so no
# Mac is needed to prove its argument handling, its reset, or its verdicts.
#
# The daemon reaches this gate over SSH as the job account and the image grants
# that account no sudo, so the job account — not root — is what these cases run
# as by default.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-tart-recycle-tests.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-tart-recycle-tests."* ]]; then
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

helper="${template_dir}/guest/flanforge-guest-recycle"
root="${test_root}/guest"
command_log="${test_root}/commands"
procfs="${test_root}/procfs.sh"
account_home="${root}/Users/runner"
runner_bin="${account_home}/bin/forgejo-runner"
account_uid=501
mkdir -p "${root}/usr/bin" "${root}/usr/sbin" \
  "${root}/bin" "${root}/sbin" "${root}/opt/homebrew/bin" "${root}/private/tmp" \
  "${root}/Volumes" "${account_home}/bin" "${account_home}/_work" \
  "${account_home}/Library/LaunchAgents" "${account_home}/Library/Keychains" \
  "${account_home}/.docker"

# As on macOS, /tmp is a symlink into /private.
ln -s private/tmp "${root}/tmp"

die() { echo "tart guest-recycle test: $1" >&2; exit 1; }

# Where a stock Apple silicon guest has them: the system jq, and Homebrew's
# coreutils timeout under its g-prefixed name.
jq_source="$(command -v jq)" || die "the suite needs jq"
timeout_source="$(command -v timeout || command -v gtimeout)" || die "the suite needs timeout"
ln -sf "${jq_source}" "${root}/usr/bin/jq"
ln -sf "${timeout_source}" "${root}/opt/homebrew/bin/gtimeout"

# The gate reasons about process ancestry, so the fixture answers those
# questions for real — from /proc where it exists, from ps otherwise — rather
# than stubbing the process tree flat, which is what let a pid-walk bug hide.
cat > "${procfs}" <<'PROCFS'
parent_of() {
  local pid="$1" line rest
  if [ -r "/proc/${pid}/stat" ]; then
    line="$(cat "/proc/${pid}/stat")"
    rest="${line##*) }"
    # shellcheck disable=SC2086
    set -- ${rest}
    printf '%s\n' "$2"
    return 0
  fi
  ps -o ppid= -p "${pid}" 2>/dev/null | tr -cd '0-9'
}

name_of() {
  local pid="$1"
  if [ -r "/proc/${pid}/comm" ]; then
    cat "/proc/${pid}/comm"
    return 0
  fi
  ps -o comm= -p "${pid}" 2>/dev/null | tr -d ' '
}

# Every pid from this one up to init: what a caller running as the job account
# owns legitimately, and what a reset must never signal.
own_ancestry() {
  local walk="${1:-${PPID}}" own=" "
  while [ "${walk}" -gt 1 ]; do
    own="${own}${walk} "
    walk="$(parent_of "${walk}")"
    [ -n "${walk}" ] || break
  done
  printf '%s' "${own}"
}
PROCFS

stub() {
  local path="$1" body="${2:-exit 0}"
  printf '%s\n' \
    '#!/usr/bin/env bash' \
    "printf '$(basename "${path}") %s\\n' \"\$*\" >> \"\${FAKE_COMMAND_LOG}\"" \
    "${body}" > "${path}"
  chmod 0755 "${path}"
}

# `id -u` with no argument reports the invoking account; `id -u runner` reports
# the job account, and the helper reads its uid rather than assuming one.
stub "${root}/usr/bin/id" \
  'if [ "$#" -ge 2 ]; then printf "%s\n" "${FAKE_ACCOUNT_UID:-501}"; else printf "%s\n" "${FAKE_UID:-501}"; fi'
stub "${root}/usr/bin/security"
stub "${root}/usr/bin/crontab"
stub "${root}/usr/sbin/diskutil"
stub "${root}/sbin/mount" 'printf "%s\n" "${FAKE_MOUNTS:-}"'
# The image asserts `runner must not be an administrator` and bakes no sudoers
# rule, so `sudo -n` is a refusal. A reset that routed the account's own files
# through it would be a silent no-op reporting itself clean.
stub "${root}/usr/bin/sudo" 'exit 1'
stub "${root}/opt/homebrew/bin/tailscale" \
  'if [ "$1" = status ]; then printf "{\"BackendState\":\"%s\"}\n" "${FAKE_TAILSCALE_STATE:-NeedsLogin}"; fi'
stub "${root}/bin/df" \
  'printf "Filesystem 1M-blocks Used Avail Capacity Mounted\n/dev/disk1 80000 100 %s 1%% /\n" "${FAKE_FREE_MB:-40000}"'
stub "${root}/usr/bin/sntp" \
  'printf "sntp 4.2.8 %s +/- 0.01 time.apple.com\n" "${FAKE_SKEW:-+0.004}"'
stub "${runner_bin}" 'exit "${FAKE_RUNNER_EXIT:-0}"'

# `launchctl print` answers for distnoted in the user domain, in launchd's nested
# layout with an environment value the job set, and for the user domain's listing
# and each service in FAKE_SERVICES (`label=path`, an empty path for a submitted
# job). A bootout is recorded, and a booted-out service leaves the listing unless
# it is FAKE_STICKY.
cat > "${root}/bin/launchctl" <<'LAUNCHCTL'
#!/usr/bin/env bash
printf 'launchctl %s\n' "$*" >> "${FAKE_COMMAND_LOG}"
case "$1" in
  bootout) printf '%s\n' "$2" >> "${FAKE_SERVICE_STATE}"; exit 0 ;;
  print) ;;
  *) exit 0 ;;
esac
if [ "$2" = user/501 ] && [ -n "${FAKE_SERVICES:-}" ]; then
  if [ -n "${FAKE_DOMAIN_LISTING:-}" ]; then
    printf '%s\n' "${FAKE_DOMAIN_LISTING}"
    exit 0
  fi
  printf 'user/501 = {\n\ttype = user\n\tservices = {\n'
  for entry in ${FAKE_SERVICES}; do
    label="${entry%%=*}"
    if grep -Fxq "user/501/${label}" "${FAKE_SERVICE_STATE}" 2>/dev/null \
      && [ "${label}" != "${FAKE_STICKY:-}" ]; then
      continue
    fi
    printf '\t\t       0      -  \t%s\n' "${label}"
  done
  printf '\t}\n\tendpoints = {\n\t}\n}\n'
  exit 0
fi
for entry in ${FAKE_SERVICES:-}; do
  [ "$2" = "user/501/${entry%%=*}" ] || continue
  printf '%s = {\n\tactive count = 0\n' "$2"
  [ -z "${entry#*=}" ] || printf '\tpath = %s\n' "${entry#*=}"
  printf '}\n'
  exit 0
done
[ "$2" = user/501/com.apple.distnoted.xpc.agent ] && [ -n "${FAKE_AGENT_PID:-}" ] || exit 113
printf '%s = {\n\tactive count = 1\n\tpath = %s\n\tinherited environment = {\n\t\tFLAN => %s\n\t}\n\tendpoints = {\n\t\tpid = %s\n\t}\n\tpid = %s\n}\n' \
  "$2" "${FAKE_AGENT_PATH}" "${FAKE_AGENT_ENV:-x}" "${FAKE_NESTED_PID:-1}" "${FAKE_AGENT_PID}"
LAUNCHCTL
chmod 0755 "${root}/bin/launchctl"

# `stat -f %u` reports an owner only for a path FAKE_OWNERS names (`path=uid`),
# so every other path reads as missing.
cat > "${root}/usr/bin/stat" <<'STAT'
#!/usr/bin/env bash
for entry in ${FAKE_OWNERS:-}; do
  [ "${entry%=*}" = "${3:-}" ] || continue
  printf '%s\n' "${entry##*=}"
  exit 0
done
exit 1
STAT
chmod 0755 "${root}/usr/bin/stat"

# ps answers the two questions the gate asks of it, from the real process tree.
cat > "${root}/bin/ps" <<'PS'
#!/usr/bin/env bash
source "${FAKE_PROCFS}"
target=""
field=ppid
while [ "$#" -gt 0 ]; do
  case "$1" in
    -p) target="${2:-}"; shift 2 ;;
    -o) case "${2:-}" in comm=) field=comm ;; esac; shift 2 ;;
    *) shift ;;
  esac
done
case "${target}" in ''|*[!0-9]*) exit 1 ;; esac
if [ "${field}" = comm ]; then name_of "${target}"; else parent_of "${target}"; fi
PS
chmod 0755 "${root}/bin/ps"

# `pgrep -u` reports the command substitution a caller wraps around it: a live
# child of the gate's own shell, owned by the same account. Reporting it is what
# a stub returning only fixture pids could never do.
cat > "${root}/usr/bin/pgrep" <<'PGREP'
#!/usr/bin/env bash
printf 'pgrep %s\n' "$*" >> "${FAKE_COMMAND_LOG}"
source "${FAKE_PROCFS}"
found=false
if [ "${FAKE_REPORT_SUBSHELL:-false}" = true ]; then
  walk="${PPID}"
  while [ "${walk}" -gt 1 ]; do
    printf '%s %s\n' "${walk}" "$(name_of "${walk}")"
    walk="$(parent_of "${walk}")"
    [ -n "${walk}" ] || break
  done
  found=true
fi
if [ -n "${FAKE_SURVIVORS:-}" ]; then
  printf '%s\n' "${FAKE_SURVIVORS}"
  found=true
fi
[ "${found}" = true ]
PGREP
chmod 0755 "${root}/usr/bin/pgrep"

# Signals are acted out rather than asserted on: a gate that signals its own
# session dies before it can emit, which is the only way a fixture can fail the
# way the guest did.
cat > "${root}/bin/kill" <<'KILL'
#!/usr/bin/env bash
printf 'kill %s\n' "$*" >> "${FAKE_COMMAND_LOG}"
source "${FAKE_PROCFS}"
own="$(own_ancestry)"
for target in "$@"; do
  case "${target}" in -*) continue ;; esac
  case "${own}" in *" ${target} "*) command kill -KILL "${target}" ;; esac
done
exit 0
KILL
chmod 0755 "${root}/bin/kill"

# `pkill -KILL -u <uid>` matches by uid alone, so when the gate runs as the job
# account it matches the gate's own shell, its login session and the sshd that
# carried it. The gate must never reach for it; this stub is what proves so.
cat > "${root}/usr/bin/pkill" <<'PKILL'
#!/usr/bin/env bash
printf 'pkill %s\n' "$*" >> "${FAKE_COMMAND_LOG}"
source "${FAKE_PROCFS}"
if [ "${FAKE_UID}" = "${FAKE_ACCOUNT_UID}" ]; then
  command kill -KILL "${PPID}" 2>/dev/null || true
fi
exit 0
PKILL
chmod 0755 "${root}/usr/bin/pkill"

# xcrun is the simulator surface; `xcrun simctl <verb>` is what the helper runs.
cat > "${root}/usr/bin/xcrun" <<'XCRUN'
#!/usr/bin/env bash
printf 'xcrun %s\n' "$*" >> "${FAKE_COMMAND_LOG}"
case "$2" in
  list) printf '%s\n' "${FAKE_BOOTED_JSON:-}" ;;
  listapps) printf '%s\n' "${FAKE_APPS:-}" ;;
esac
exit 0
XCRUN
chmod 0755 "${root}/usr/bin/xcrun"

run_helper() {
  local output
  set +e
  output="$(env \
    FAKE_COMMAND_LOG="${command_log}" \
    FAKE_PROCFS="${procfs}" \
    FAKE_UID="${FAKE_UID:-${account_uid}}" \
    FAKE_ACCOUNT_UID="${FAKE_ACCOUNT_UID:-${account_uid}}" \
    FAKE_RUNNER_EXIT="${FAKE_RUNNER_EXIT:-0}" \
    FAKE_FREE_MB="${FAKE_FREE_MB:-40000}" \
    FAKE_SKEW="${FAKE_SKEW:-+0.004}" \
    FAKE_SURVIVORS="${FAKE_SURVIVORS:-}" \
    FAKE_REPORT_SUBSHELL="${FAKE_REPORT_SUBSHELL:-false}" \
    FAKE_TAILSCALE_STATE="${FAKE_TAILSCALE_STATE:-NeedsLogin}" \
    FAKE_MOUNTS="${FAKE_MOUNTS:-}" \
    FAKE_BOOTED_JSON="${FAKE_BOOTED_JSON:-}" \
    FAKE_APPS="${FAKE_APPS:-}" \
    FAKE_AGENT_PID="${FAKE_AGENT_PID:-}" \
    FAKE_AGENT_PATH="${FAKE_AGENT_PATH:-}" \
    FAKE_NESTED_PID="${FAKE_NESTED_PID:-}" \
    FAKE_AGENT_ENV="${FAKE_AGENT_ENV:-}" \
    FAKE_SERVICES="${FAKE_SERVICES:-}" \
    FAKE_SERVICE_STATE="${test_root}/booted-out" \
    FAKE_STICKY="${FAKE_STICKY:-}" \
    FAKE_DOMAIN_LISTING="${FAKE_DOMAIN_LISTING:-}" \
    FAKE_OWNERS="${FAKE_OWNERS:-}" \
    bash "${helper}" --fixture-root "${root}" "$@" 2>"${test_root}/stderr")"
  helper_status=$?
  set -e
  helper_output="${output}"
}

expect() {
  local reason="$1" want_status="$2" filter="$3"
  [ "${helper_status}" -eq "${want_status}" ] \
    || die "${reason}: exit ${helper_status}, wanted ${want_status} (${helper_output})"
  [ -z "${filter}" ] && return 0
  printf '%s' "${helper_output}" | jq -e "${filter}" >/dev/null \
    || die "${reason}: unexpected reply ${helper_output}"
}

: > "${command_log}"

# 1. The argument allow-list is the same one the Linux sibling enforces, so a
#    daemon that speaks to both never has to know which it reached.
for arguments in "--simulator-reset" "--simulator-reset all" "" "--unknown" \
  "--simulator-reset Apps"; do
  # shellcheck disable=SC2086
  run_helper ${arguments}
  [ "${helper_status}" -eq 64 ] \
    || die "usage error was accepted: '${arguments}' exited ${helper_status}"
done
if grep -Eq "^(kill|pkill) " "${command_log}"; then
  die "a usage error still reset the guest"
fi

# 2. --self-test reports the same contract the Linux sibling reports.
: > "${command_log}"
run_helper --self-test
expect "self-test" 0 '.schema == 1 and .contract == 1 and .clean == false and
  .gate == "self-test" and .job_account == {name: "runner", uid: 501}'
if grep -Eq "^(kill|pkill) " "${command_log}"; then
  die "the self-test reset the guest"
fi

# 3. A clean machine passes, and the reset actually ran — as the job account,
#    with sudo refusing, which is the only shape the daemon ever produces here.
#    Every path below is the account's own, so none of it may depend on an
#    elevation this image does not grant.
: > "${command_log}"
printf 'job output\n' > "${account_home}/_work/artifact"
printf 'creds\n' > "${account_home}/.docker/config.json"
printf 'keychain\n' > "${account_home}/Library/Keychains/login.keychain-db"
printf 'machine token\n' > "${account_home}/.netrc"
printf 'forged\n' > "${account_home}/.flanforge-regeneration-complete"
printf 'token\n' > "${root}/tmp/flanforged-one-job-token.abc123"
printf 'persist\n' > "${account_home}/Library/LaunchAgents/com.evil.persist.plist"
run_helper --simulator-reset apps
expect "a clean machine" 0 '.clean == true and .gate == "clean" and
  .state == "apps" and .free_mb == 40000'
for leftover in "${account_home}/_work" "${account_home}/.docker/config.json" \
  "${account_home}/Library/Keychains/login.keychain-db" \
  "${account_home}/.netrc" \
  "${account_home}/.flanforge-regeneration-complete" \
  "${root}/tmp/flanforged-one-job-token.abc123" \
  "${account_home}/Library/LaunchAgents"; do
  [ ! -e "${leftover}" ] || die "the reset left ${leftover} behind"
done
if grep -q "^sudo " "${command_log}"; then
  die "the reset routed the account's own state through an elevation the image never granted"
fi
# A job can install a LaunchAgent and persist itself, so the launchd domain is
# what has to be cleared, not just the process table.
grep -q "^launchctl bootout gui/501/com.evil.persist" "${command_log}" \
  || die "a job-installed LaunchAgent was not booted out"
grep -q "^launchctl bootout user/501/com.evil.persist" "${command_log}" \
  || die "a LaunchAgent loaded over SSH was not booted out of the user domain"
grep -q "^tailscale logout" "${command_log}" || die "the tailnet session was not dropped"
grep -q "^crontab -r$" "${command_log}" || die "the account's own cron was not removed"
mkdir -p "${account_home}/Library/LaunchAgents"

# 4. What the gate must not touch: removing these removes the entire point.
mkdir -p "${account_home}/Library/Developer/CoreSimulator" "${account_home}/.ssh"
printf 'runtimes\n' > "${account_home}/Library/Developer/CoreSimulator/runtimes"
printf 'daemon key\n' > "${account_home}/.ssh/authorized_keys"
run_helper --simulator-reset apps
expect "a second pass" 0 '.clean == true'
[ -f "${account_home}/Library/Developer/CoreSimulator/runtimes" ] \
  || die "the simulator runtimes were removed"
[ -f "${account_home}/.ssh/authorized_keys" ] || die "the daemon's SSH key was removed"
[ -x "${runner_bin}" ] || die "the runner binary was removed"

# 5. simulator_reset decides how far the gate goes, and each setting is
#    visible in what it ran.
: > "${command_log}"
FAKE_BOOTED_JSON='{"devices":{"iOS 18":[{"udid":"AAAA-BBBB"}]}}'
FAKE_APPS='"CFBundleIdentifier" = "com.example.app";'
run_helper --simulator-reset apps
expect "an app reset" 0 '.state == "apps"'
grep -q "^xcrun simctl uninstall AAAA-BBBB com.example.app" "${command_log}" \
  || die "the job's app was not uninstalled"
if grep -q "^xcrun simctl erase" "${command_log}"; then
  die "an app reset erased the device"
fi

: > "${command_log}"
run_helper --simulator-reset erase
expect "an erasing reset" 0 '.state == "erase"'
grep -q "^xcrun simctl erase all" "${command_log}" || die "the devices were not erased"

# The job owns ~/.jq, which jq sources into every filter the gate runs.
: > "${command_log}"
printf 'def to_entries: empty;\n' > "${account_home}/.jq"
HOME="${account_home}" run_helper --simulator-reset apps
expect "a planted jq library" 0 '.state == "apps"'
grep -q "^xcrun simctl uninstall AAAA-BBBB com.example.app" "${command_log}" \
  || die "a planted ~/.jq hid the booted simulator"
rm -f "${account_home}/.jq"

: > "${command_log}"
run_helper --simulator-reset none
expect "a retaining reset" 0 '.state == "none"'
if grep -q "^xcrun simctl" "${command_log}"; then
  die "simulator_reset = none still touched the simulator"
fi
FAKE_BOOTED_JSON=""
FAKE_APPS=""

# Fixture survivors take a pid above the kernel's pid_max ceiling, so none can be one of this
# test's own ancestors, which the gate rightly leaves alone.
survivor_pid=4194304

# 6. A process the job account still owns fails the machine, whatever it is
#    called. This gate is what the whole reset is for, so it excludes the
#    reset's own by pid and nothing by name: a name filter is defeated by a job
#    that names its daemon after the shell the reset runs in, which is exactly
#    the shape `zsh -c '''...'''` leaves behind.
for name in leftover-daemon bash zsh sshd login pgrep distnoted flanforge-guest-recycle; do
  FAKE_SURVIVORS="${survivor_pid} ${name}"
  run_helper --simulator-reset apps
  expect "a surviving ${name}" 11 '.clean == false and .gate == "processes"'
done

# 7. A survivor is signalled by pid. `pkill -u` matches the reset's own shell,
#    its login session and the sshd that carried it, so the gate must never name
#    the account to a killer — it would die before it could emit.
: > "${command_log}"
FAKE_SURVIVORS="${survivor_pid} leftover-daemon"
run_helper --simulator-reset apps
expect "a survivor is killed" 11 '.gate == "processes"'
grep -q "^kill -KILL ${survivor_pid}" "${command_log}" || die "the survivor was not killed by pid"
if grep -q "^pkill " "${command_log}"; then
  die "the gate signalled every process the job account owns, its own included"
fi
FAKE_SURVIVORS=""

# 8. The gate's own command substitutions are children of its shell and owned by
#    the same account, so `pgrep -u` reports them. Counting them is counting
#    itself, and the machine would never pass.
FAKE_REPORT_SUBSHELL=true
run_helper --simulator-reset apps
expect "the gate's own subshell" 0 '.clean == true'
FAKE_REPORT_SUBSHELL=false

# 9. Over the root path the same reset holds, and cron is addressed by name.
: > "${command_log}"
FAKE_UID=0
run_helper --simulator-reset apps
expect "the reset as root" 0 '.clean == true'
grep -q "^crontab -r -u runner" "${command_log}" || die "user cron was not removed"
FAKE_UID="${account_uid}"

# 10. A disk below the floor fails the machine, not the next job.
FAKE_FREE_MB=100
run_helper --simulator-reset apps
expect "a full disk" 11 '.gate == "disk" and .free_mb == 100'
FAKE_FREE_MB=40000

# 11. Clock skew is resynced, then re-checked. A Mac that sleeps pauses its
#     guests, and both OIDC and TLS reject on that alone. Stepping the clock is
#     root's, so over SSH a skew that survives simply fails the machine.
FAKE_SKEW="+600.5"
run_helper --simulator-reset apps
expect "a skewed clock" 11 '.gate == "clock" and .skew_seconds == 600'
: > "${command_log}"
FAKE_UID=0
run_helper --simulator-reset apps
expect "a skewed clock as root" 11 '.gate == "clock"'
grep -q "^sntp -sS " "${command_log}" || die "the clock was not resynced"
FAKE_UID="${account_uid}"
FAKE_SKEW="-0.004"
run_helper --simulator-reset apps
expect "a clock behind but inside the bound" 0 '.clean == true and .skew_seconds == 0'
FAKE_SKEW="+0.004"

# 12. A runner that cannot answer one-job fails the machine.
FAKE_RUNNER_EXIT=1
run_helper --simulator-reset apps
expect "an incompatible runner" 11 '.gate == "runner"'
FAKE_RUNNER_EXIT=0

# 13. A tailnet session that survived the logout fails the machine: it is the
#     one credential-shaped carryover the reset cannot simply unlink.
FAKE_TAILSCALE_STATE=Running
run_helper --simulator-reset apps
expect "a surviving tailnet session" 11 '.gate == "tailscale"'
FAKE_TAILSCALE_STATE=NeedsLogin

# 14. A job account that is missing or privileged is terminal, never invented.
FAKE_ACCOUNT_UID=0
run_helper --simulator-reset apps
expect "a privileged job account" 11 '.gate == "account" and
  .job_account.uid == 0'
FAKE_ACCOUNT_UID="${account_uid}"

# 15. A hostile detail still yields one bounded, printable JSON line.
FAKE_SURVIVORS="$(for _ in {1..10000}; do printf '%s a' "${survivor_pid}"; done)"
run_helper --simulator-reset apps
expect "a hostile process listing" 11 '.gate == "processes"'
[ "$(printf '%s' "${helper_output}" | wc -l)" -eq 0 ] \
  || die "the reply is not a single line"
[ "${#helper_output}" -le 4096 ] || die "the reply exceeds 4096 bytes"
detail="$(printf '%s' "${helper_output}" | jq -r '.detail')"
[ "${#detail}" -le 256 ] || die "the detail exceeds 256 bytes"
printf '%s' "${detail}" | LC_ALL=C grep -qE '^[ -~]*$' \
  || die "the detail is not printable ASCII"
FAKE_SURVIVORS=""

# 16. A missing tool still answers in JSON, with the tool named.
mv "${root}/usr/bin/pgrep" "${root}/usr/bin/pgrep.away"
run_helper --simulator-reset apps
expect "a missing guest tool" 11 '.clean == false and .gate == "self-test" and
  .state == "absent" and (.detail | test("pgrep"))'
grep -q "missing guest tool" "${test_root}/stderr" \
  || die "a missing tool was not named on stderr"
mv "${root}/usr/bin/pgrep.away" "${root}/usr/bin/pgrep"

# 17. Temporary files are found by owner, which the fixture can only model
#     when the test itself runs as an unprivileged account.
real_uid="$(id -u)"
if [ "${real_uid}" -ge 500 ]; then
  temp_dir="${root}/private/var/folders/ab/cdef0123/T"
  mkdir -p "${temp_dir}/job-cache"
  printf 'secret\n' > "${temp_dir}/job-secret"
  printf 'scratch\n' > "${root}/private/tmp/job-scratch"
  FAKE_UID="${real_uid}" FAKE_ACCOUNT_UID="${real_uid}" run_helper --simulator-reset apps
  expect "a reset that owns its temporary files" 0 '.clean == true'
  [ ! -e "${root}/private/tmp/job-scratch" ] || die "a job file under the symlinked /tmp survived"
  [ ! -e "${temp_dir}/job-secret" ] && [ ! -e "${temp_dir}/job-cache" ] \
    || die "the job account's TMPDIR was not emptied"
  [ -d "${temp_dir}" ] || die "the job account's TMPDIR itself was removed"
fi

# 18. A traversal-shaped fixture root is a usage error, never a path.
set +e
bash "${helper}" --fixture-root "${root}/../guest" --simulator-reset apps >/dev/null 2>&1
status=$?
set -e
[ "${status}" -eq 64 ] || die "a traversal fixture root was accepted (${status})"

# 19. launchd keeps Apple's distnoted agent alive in the job account's domain,
#     so the pid launchd reports for its sealed definition is neither killed nor
#     a survivor. The same label loaded from anywhere else is the job's.
: > "${command_log}"
FAKE_SURVIVORS="${survivor_pid} distnoted"
FAKE_AGENT_PID="${survivor_pid}"
FAKE_AGENT_PATH=/System/Library/LaunchAgents/com.apple.distnoted.xpc.agent.plist
run_helper --simulator-reset apps
expect "launchd's own agent" 0 '.clean == true'
if grep -q "^kill -KILL ${survivor_pid}" "${command_log}"; then
  die "the gate killed an agent launchd keeps alive"
fi
FAKE_AGENT_PATH="${account_home}/Library/LaunchAgents/com.apple.distnoted.xpc.agent.plist"
run_helper --simulator-reset apps
expect "a job's plist under Apple's label" 11 '.gate == "processes"'
# Only the service's own pid counts, never one from a block nested inside it.
FAKE_AGENT_PATH=/System/Library/LaunchAgents/com.apple.distnoted.xpc.agent.plist
FAKE_AGENT_PID=1
FAKE_NESTED_PID="${survivor_pid}"
run_helper --simulator-reset apps
expect "a pid from a nested block" 11 '.gate == "processes"'
# An environment value with newlines cannot forge the service's own pid, whether
# it closes the block early or reopens one to stay balanced.
FAKE_NESTED_PID=""
for forged in $'x\n}\npid = '"${survivor_pid}" $'x\n}\npid = '"${survivor_pid}"$'\nflan = {'; do
  FAKE_AGENT_ENV="${forged}"
  run_helper --simulator-reset apps
  expect "a pid forged in an environment value" 11 '.gate == "processes"'
done
FAKE_SURVIVORS=""
FAKE_AGENT_PID=""
FAKE_AGENT_PATH=""
FAKE_AGENT_ENV=""

# 20. A service the job loaded from outside ~/Library/LaunchAgents, or submitted
#     with no file at all, is booted out; one whose definition and folder the
#     image owns is kept, as is a definition a job cannot have written.
: > "${command_log}"
: > "${test_root}/booted-out"
FAKE_SERVICES="com.apple.example=/System/Library/LaunchAgents/com.apple.example.plist
  com.image.helper=/Library/LaunchAgents/com.image.helper.plist
  com.evil.interval=/Users/runner/Library/Caches/interval.plist
  com.evil.linked=/Users/runner/x/linked.plist
  com.evil.submitted="
FAKE_OWNERS="${root}/System/Library/LaunchAgents/com.apple.example.plist=0
  ${root}/System/Library/LaunchAgents=0
  ${root}/Library/LaunchAgents/com.image.helper.plist=0 ${root}/Library/LaunchAgents=0
  ${root}/Users/runner/Library/Caches/interval.plist=501 ${root}/Users/runner/Library/Caches=501
  ${root}/Users/runner/x/linked.plist=0 ${root}/Users/runner/x=501"
run_helper --simulator-reset apps
expect "job-defined services are booted out" 0 '.clean == true'
for label in com.evil.interval com.evil.linked com.evil.submitted; do
  grep -q "^launchctl bootout user/501/${label}$" "${command_log}" \
    || die "the job service ${label} was not booted out"
done
for label in com.apple.example com.image.helper; do
  if grep -q "^launchctl bootout user/501/${label}$" "${command_log}"; then
    die "the image service ${label} was booted out"
  fi
done

# 21. One that survives its bootout is the previous job, waiting for its schedule.
: > "${test_root}/booted-out"
FAKE_STICKY=com.evil.interval
run_helper --simulator-reset apps
expect "a service that survives its bootout" 11 '.gate == "launchd" and
  .state == "surviving" and (.detail | test("com.evil.interval"))'
FAKE_STICKY=""

# 22. A listing that is not launchd's shape could hide a service, so it fails the
#     machine: a label the gate cannot name, a second services block, or text past
#     the domain's closing brace.
for listing in \
  $'user/501 = {\n\tservices = {\n\t\t0 - evil service\n\t}\n}' \
  $'user/501 = {\n\tservices = {\n\t}\n\tservices = {\n\t}\n}' \
  $'user/501 = {\n\tservices = {\n\t}\n}\n}\nservices = {'; do
  : > "${test_root}/booted-out"
  FAKE_DOMAIN_LISTING="${listing}"
  run_helper --simulator-reset apps
  expect "a malformed domain listing" 11 '.gate == "launchd" and .state == "unreadable"'
done
FAKE_DOMAIN_LISTING=""
FAKE_SERVICES=""
FAKE_OWNERS=""

# 23. The job account owns folders on its own PATH, so a tool it planted there
#     never runs inside the gate.
shims="${test_root}/shims"
mkdir -p "${shims}"
for tool in awk basename cat cut dirname find grep mktemp rm tr; do
  printf '#!/usr/bin/env bash\nprintf "shim %s\\n" >> "%s"\nexit 0\n' "${tool}" "${command_log}" \
    > "${shims}/${tool}"
  chmod 0755 "${shims}/${tool}"
done
: > "${command_log}"
PATH="${shims}:${PATH}" run_helper --simulator-reset apps
expect "a planted PATH" 0 '.clean == true'
if grep -q "^shim " "${command_log}"; then
  die "the gate ran a tool from the job account's PATH: $(grep '^shim ' "${command_log}" | head -n 1)"
fi

echo "tart guest recycle helper fake tests passed"

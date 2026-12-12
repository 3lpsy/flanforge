#!/bin/bash
# Optionally move one Simulator's first-start work into the template: boot it, let its
# post-boot work settle, shut it down and preset its keyboard, so every clone starts quiet.
set -euo pipefail

case "${PREWARM_ENABLED:-true}" in
  false)
    echo "==> simulator prewarm disabled"
    exit 0
    ;;
  true) ;;
  *)
    echo "PREWARM_ENABLED must be true or false" >&2
    exit 1
    ;;
esac

prewarm_target="${PREWARM_TARGET:-iPhone 17 Pro}"
[[ "${prewarm_target}" =~ ^[A-Za-z0-9][A-Za-z0-9._()\ -]{0,79}$ ]] \
  || { echo "PREWARM_TARGET contains unsupported characters" >&2; exit 1; }

# Settled means this many windows in a row under the busy limit. Post-boot indexing runs
# above 300 % of a core; the window count bounds the wait, which then warns and moves on.
settle_window_seconds=10
settle_quiet_windows=3
settle_max_windows=60
settle_busy_cpu_seconds=2.5

as_runner() {
  sudo -H -u runner env HOME=/Users/runner "$@"
}

echo "==> resolving simulator '${prewarm_target}'"
devices_json="$(as_runner xcrun simctl list --json devices available)"
device_ids="$(jq -r --arg target "${prewarm_target}" \
    '(.devices // {})[][] | select(.isAvailable == true and .name == $target) | .udid' \
    <<< "${devices_json}")"
device_count="$(printf '%s\n' "${device_ids}" \
  | awk 'NF { count += 1 } END { print count + 0 }')"
[ "${device_count}" -eq 1 ] \
  || { echo "expected exactly one available simulator named '${prewarm_target}'" >&2; exit 1; }
[[ "${device_ids}" =~ ^[0-9A-F]{8}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{12}$ ]] \
  || { echo "simulator returned an invalid device identifier" >&2; exit 1; }
data_path="$(jq -r --arg udid "${device_ids}" \
    '(.devices // {})[][] | select(.udid == $udid) | .dataPath' <<< "${devices_json}")"
[[ "${data_path}" == /*/"${device_ids}"/data && "${data_path}" != *..* ]] \
  || { echo "simulator returned an invalid data path" >&2; exit 1; }

simulator_may_be_running=true
shutdown_simulator() {
  if [ "${simulator_may_be_running}" = true ]; then
    as_runner xcrun simctl shutdown "${device_ids}" >/dev/null 2>&1 || true
  fi
}
trap shutdown_simulator EXIT INT TERM

# CPU seconds used so far by the device's launchd_sim and every process below it; fails
# when none names the device. Root reads every account's arguments, so the UDID reaches
# awk through its environment: in awk's own arguments it would match awk itself.
device_cpu_seconds() {
  sudo ps -A -ww -o pid=,ppid=,time=,command= | DEVICE="$1" awk '
    function seconds(text,   parts, count, index_, total) {
      count = split(text, parts, ":")
      for (index_ = 1; index_ <= count; index_++) total = total * 60 + parts[index_]
      return total
    }
    {
      parent[$1] = $2
      cpu[$1] = seconds($3)
      if (index($0, "launchd_sim") && index($0, ENVIRON["DEVICE"])) root[$1] = 1
    }
    END {
      for (pid in root) found = 1
      if (!found) exit 1
      for (pid in parent) {
        ancestor = pid
        for (depth = 0; depth < 64 && !(ancestor in root) && (ancestor in parent); depth++) {
          ancestor = parent[ancestor]
        }
        if (ancestor in root) total += cpu[pid]
      }
      printf "%.2f\n", total
    }'
}

# Waits until the device has been quiet for settle_quiet_windows windows in a row.
wait_until_settled() {
  local previous current used quiet=0 window=0
  previous="$(device_cpu_seconds "${device_ids}")" || {
    echo "warning: no launchd_sim for ${device_ids}; shutting down unsettled" >&2
    sudo ps -A -ww -o pid=,user=,command= | grep -F launchd_sim | grep -v grep >&2 || true
    return 0
  }
  while [ "${quiet}" -lt "${settle_quiet_windows}" ]; do
    if [ "${window}" -ge "${settle_max_windows}" ]; then
      echo "warning: still busy after ${window} windows of ${settle_window_seconds} s; shutting down unsettled" >&2
      return 0
    fi
    sleep "${settle_window_seconds}"
    window=$((window + 1))
    current="$(device_cpu_seconds "${device_ids}")" || {
      echo "warning: launchd_sim for ${device_ids} vanished; shutting down unsettled" >&2
      return 0
    }
    used="$(awk -v from="${previous}" -v to="${current}" 'BEGIN { printf "%.2f", to - from }')"
    previous="${current}"
    # A drop means a busy process exited inside the window, which is not quiet.
    if awk -v used="${used}" -v limit="${settle_busy_cpu_seconds}" \
        'BEGIN { exit !(used >= 0 && used < limit) }'; then
      quiet=$((quiet + 1))
    else
      quiet=0
    fi
    echo "    window ${window}: ${used} CPU s"
  done
  echo "==> settled after ${window} windows of ${settle_window_seconds} s"
}

echo "==> prewarming ${prewarm_target} (${device_ids})"
as_runner xcrun simctl bootstatus "${device_ids}" -b
wait_until_settled
as_runner xcrun simctl shutdown "${device_ids}"
simulator_may_be_running=false
trap - EXIT INT TERM

# Written while the device is down, so its cfprefsd reads them at the next boot and
# cannot flush older values over them. Clones copy the device's data.
echo "==> presetting the keyboard"
as_runner /bin/bash -s -- "${data_path}" <<'RUNNER_PREFERENCES'
set -euo pipefail
preferences_dir="$1/Library/Preferences"
preferences="${preferences_dir}/com.apple.Preferences.plist"
mkdir -p "${preferences_dir}"
[ -f "${preferences}" ] || plutil -create binary1 "${preferences}"
for key in KeyboardAutocorrection KeyboardPrediction KeyboardContinuousPathEnabled; do
  plutil -replace "${key}" -bool NO "${preferences}"
done
plutil -replace DidShowContinuousPathIntroduction -bool YES "${preferences}"
# Simulator.app would otherwise attach the Mac's keyboard and hide the software one.
defaults write com.apple.iphonesimulator ConnectHardwareKeyboard -bool false
RUNNER_PREFERENCES
echo "==> ${prewarm_target} prewarm complete"

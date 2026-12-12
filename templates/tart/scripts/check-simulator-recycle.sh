#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

device_id="$(xcrun simctl list devices available --json | jq -er --arg name "${1:?missing prewarm target}" '
  [.devices[][] | select(.isAvailable and .name == $name)]
  | select(length == 1 and .[0].state == "Shutdown") | .[0].udid')"
[[ "${device_id}" =~ ^[0-9A-Fa-f]{8}(-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}$ ]] || exit 1
domain="user/$(id -u)"
label="com.apple.CoreSimulator.SimDevice.${device_id}"

ensure_absent() {
  local message
  if message="$(launchctl print "${domain}/${label}" 2>&1)"; then
    echo "service still registered: ${label}" >&2
    return 1
  fi
  case "${message}" in
    *"Could not find service \"${label}\" in domain"*) ;;
    *) printf 'lookup of %s failed: %s\n' "${label}" "${message}" >&2; return 1 ;;
  esac
  launchctl print "${domain}" >/dev/null
}

ensure_absent
gtimeout 300 xcrun simctl bootstatus "${device_id}" -b >/dev/null
launchctl print "${domain}/${label}" >/dev/null
echo "Registered before recycle: ${label}"
# The reset kills the account's other processes. Start the JSON reader only after it returns.
verdict="$(flanforge-guest-recycle --simulator-reset none)"
jq -e '.clean == true and .gate == "clean" and .job_account.name == "runner"' <<< "${verdict}" >/dev/null
ensure_absent
echo "Absent after recycle: ${label}"

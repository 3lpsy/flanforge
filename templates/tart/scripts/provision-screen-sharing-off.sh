#!/bin/bash
# Turn off the guest's own Screen Sharing and Remote Management. Both accept the
# admin password, which automatic login keeps recoverable from /etc/kcpassword, so
# root in one clone must not be able to open another clone's desktop with it.
set -Eeuo pipefail

trap 'echo "Screen Sharing hardening failed at ${BASH_SOURCE[0]}:${LINENO}" >&2' ERR

kickstart="${FLANFORGE_ARD_KICKSTART:-/System/Library/CoreServices/RemoteManagement/ARDAgent.app/Contents/Resources/kickstart}"
ports=(5900 3283)

if [ -x "${kickstart}" ]; then
  sudo "${kickstart}" -deactivate -configure -access -off >/dev/null
fi
# disable survives reboots; bootout fails when the job is not loaded, which is the goal.
sudo launchctl disable system/com.apple.screensharing
sudo launchctl bootout system/com.apple.screensharing 2>/dev/null || true

# launchd holds the VNC socket for an enabled job, so a listener means it is still on.
for port in "${ports[@]}"; do
  if sudo lsof -nP -iTCP:"${port}" -sTCP:LISTEN >/dev/null 2>&1; then
    echo "TCP ${port} still accepts connections" >&2
    exit 1
  fi
done
echo "==> Screen Sharing and Remote Management are off"

#!/bin/bash
# Install the boot job that puts the daemon's per-machine SSH host key in place,
# so no two clones of this image present the same key.
set -Eeuo pipefail

trap 'echo "host-key boot job setup failed at ${BASH_SOURCE[0]}:${LINENO}" >&2' ERR

staged_helper="${FLANFORGE_STAGED_HOST_KEY:-/tmp/flanforge-host-key}"
staged_job="${FLANFORGE_STAGED_HOST_KEY_JOB:-/tmp/org.fgsec.flanforge-host-key.plist}"
libexec_dir="${FLANFORGE_LIBEXEC_DIR:-/usr/local/libexec}"
daemons_dir="${FLANFORGE_LAUNCH_DAEMONS_DIR:-/Library/LaunchDaemons}"

for staged in "${staged_helper}" "${staged_job}"; do
  [ -f "${staged}" ] && [ ! -L "${staged}" ] \
    || { echo "${staged} was not staged" >&2; exit 1; }
done
bash -n "${staged_helper}"
plutil -lint "${staged_job}" >/dev/null \
  || { echo "the host-key boot job is not a valid property list" >&2; exit 1; }

# launchd loads a daemon only from a root-owned file no one else can write.
sudo install -d -m 0755 -o root -g wheel "${libexec_dir}"
sudo install -m 0755 -o root -g wheel "${staged_helper}" "${libexec_dir}/flanforge-host-key"
sudo install -m 0644 -o root -g wheel "${staged_job}" \
  "${daemons_dir}/org.fgsec.flanforge-host-key.plist"
sudo rm -f "${staged_helper}" "${staged_job}"
echo "==> each clone installs the SSH host key its daemon generated, at boot"

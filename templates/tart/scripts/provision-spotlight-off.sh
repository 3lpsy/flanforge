#!/bin/bash
# Turn Spotlight indexing off on every volume. Clones only build and test, and mds
# indexing each job's checkout and simulator data takes CPU from the job.
set -Eeuo pipefail

trap 'echo "Spotlight shutdown failed at ${BASH_SOURCE[0]}:${LINENO}" >&2' ERR

sudo mdutil -a -i off >/dev/null
status="$(sudo mdutil -a -s)"
if grep -q 'Indexing enabled' <<< "${status}"; then
  printf 'Spotlight still indexes a volume:\n%s\n' "${status}" >&2
  exit 1
fi
echo "==> Spotlight indexing is off"

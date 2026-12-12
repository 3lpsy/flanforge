#!/usr/bin/env bash
set -euo pipefail
check="$(cd "$(dirname "$0")/.." && pwd)/scripts/check-simulator-recycle.sh"
test_dir="$(mktemp -d)"
trap 'rm -rf -- "${test_dir}"' EXIT
export PATH="${test_dir}:${PATH}" state="${test_dir}/state" udid="A0000000-1234-4321-ABCD-000000000001"

cat > "${test_dir}/xcrun" <<'STUB'
#!/usr/bin/env bash
case "$2" in
  list) printf '{"devices":{"ios":[{"isAvailable":true,"name":"Test","state":"Shutdown","udid":"%s"}]}}\n' "${udid}" ;;
  bootstatus) [[ "$3" == "${udid}" && "$4" == -b ]] && echo booted > "${state}" ;;
  *) exit 64 ;;
esac
STUB
cat > "${test_dir}/launchctl" <<'STUB'
#!/usr/bin/env bash
phase=$(cat "${state}")
domain="user/$(id -u)"
label="com.apple.CoreSimulator.SimDevice.${udid}"
[[ "$1" == print ]] || exit 64
if [[ "$2" == "${domain}" ]]; then
  [[ "${phase}/${fault}" != recycled/domain ]]
  exit
fi
[[ "$2" == "${domain}/${label}" ]] || exit 64
case "${phase}/${fault}" in
  booted/setup) ;;
  booted/*|recycled/survived) exit 0 ;;
  recycled/denied) echo 'Operation not permitted' >&2; exit 1 ;;
  recycled/wrong) label=other ;;
esac
printf 'Could not find service "%s" in domain for user\n' "${label}" >&2
exit 113
STUB
cat > "${test_dir}/flanforge-guest-recycle" <<'STUB'
#!/usr/bin/env bash
[[ "$*" == '--simulator-reset none' && "$(cat "${state}")" == booted ]] || exit 64
echo recycled > "${state}"
printf '{"clean":%s,"gate":"clean","job_account":{"name":"runner"}}\n' "$([[ "${fault}" == dirty ]] && echo false || echo true)"
[[ "${fault}" != exit ]]
STUB
printf '#!/usr/bin/env bash\nshift\nexec "$@"\n' > "${test_dir}/gtimeout"
chmod +x "${test_dir}"/{xcrun,launchctl,flanforge-guest-recycle,gtimeout}

echo fresh > "${state}"
fault=none bash "${check}" Test
for fault in setup survived denied wrong domain dirty exit; do
  export fault
  echo fresh > "${state}"
  if bash "${check}" Test; then
    echo "accepted failed check: ${fault}" >&2
    exit 1
  fi
  if [[ "${fault}" == setup && "$(cat "${state}")" == recycled ]]; then
    echo 'recycled before confirming the service was present' >&2
    exit 1
  fi
done

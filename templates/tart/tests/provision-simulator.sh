#!/usr/bin/env bash
# Exercise the Tart simulator prewarm against fake macOS tools: the settle wait reads only
# the device's own process tree and is bounded, and the keyboard preset lands in its data.
set -Eeuo pipefail

template_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
test_root="$(mktemp -d "${TMPDIR:-/tmp}/flanforge-tart-simulator.XXXXXX")"
cleanup() {
  if [[ "${test_root}" == "${TMPDIR:-/tmp}/flanforge-tart-simulator."* ]]; then
    find "${test_root}" -depth -delete 2>/dev/null || true
  fi
}
trap cleanup EXIT

provisioner="${template_dir}/scripts/provision-simulator.sh"
fake_bin="${test_root}/bin"
mkdir -p "${fake_bin}"
device=0A1B2C3D-0000-4000-8000-00000000000A

die() { echo "Tart simulator prewarm provisioner test: $1" >&2; exit 1; }

# sudo runs runner commands as they are and marks root's ps; xcrun logs simctl calls;
# sleep returns at once.
cat > "${fake_bin}/sudo" <<'SUDO'
#!/usr/bin/env bash
set -Eeuo pipefail
if [ "$1" = -H ]; then shift 3; exec "$@"; fi
[ "$1" = ps ] || { echo "unexpected sudo command: $1" >&2; exit 2; }
shift
FAKE_AS_ROOT=true exec ps "$@"
SUDO
printf '%s\n' '#!/usr/bin/env bash' 'true' > "${fake_bin}/sleep"
cat > "${fake_bin}/xcrun" <<'XCRUN'
#!/usr/bin/env bash
set -Eeuo pipefail
[ "$1" = simctl ] || exit 2
if [ "$2" = list ]; then
  printf '{"devices":{"iOS-26-5":[{"name":"iPhone 17 Pro","isAvailable":true,"udid":"%s","dataPath":"%s"}]}}\n' \
    "${FAKE_DEVICE}" "${FAKE_DATA}"
else
  echo "simctl ${*:2}" >> "${FAKE_LOG}"
fi
XCRUN
# The awk that reads the samples records its arguments for ps to list, as a real ps does.
cat > "${fake_bin}/awk" <<AWK
#!/usr/bin/env bash
if [[ "\$*" == *launchd_sim* ]]; then
  printf 'awk %s' "\$*" | tr '\n' ' ' > "\${FAKE_AWK}.part" && mv "\${FAKE_AWK}.part" "\${FAKE_AWK}"
fi
exec "$(command -v awk)" "\$@"
AWK
# Each ps call prints the next sample's CPU seconds for the device's launchd_sim child,
# beside another device's busy tree and the reading awk, neither of which may count. Like
# macOS, only root reads another account's arguments, and without -ww lines stop at 79.
cat > "${fake_bin}/ps" <<'PS'
#!/usr/bin/env bash
set -Eeuo pipefail
[[ " $* " == *" -ww "* ]] && width=0 || width=79
[[ " $* " == *"time="* ]] && sampling=true || sampling=false
table() {
call=$(( $(cat "${FAKE_CALLS}") + 1 ))
echo "${call}" > "${FAKE_CALLS}"
cpu="$(sed -n "${call}p" "${FAKE_SAMPLES}")"
[ -n "${cpu}" ] || cpu="$(tail -n 1 "${FAKE_SAMPLES}")"
time="$(awk -v s="${cpu}" 'BEGIN { printf "%d:%05.2f", int(s / 60), s - int(s / 60) * 60 }')"
other="$(awk -v n="${call}" 'BEGIN { printf "%d:00.00", n * 5 }')"
if [ "${FAKE_BOOTED}" = true ]; then
  echo "  200     1   0:01.00 /Library/Runtimes/iOS 26.5.simruntime/sbin/launchd_sim /Users/runner/Devices/${FAKE_DEVICE}/data/var/run/launchd_bootstrap.plist"
  echo "  201   200   ${time} /Library/Runtimes/iOS 26.5.simruntime/usr/libexec/mediaanalysisd"
fi
echo "  300     1   0:01.00 /Library/Runtimes/iOS 26.5.simruntime/sbin/launchd_sim /Users/runner/Devices/OTHER/data/var/run/launchd_bootstrap.plist"
echo "  301   300   ${other} /Library/Runtimes/iOS 26.5.simruntime/usr/libexec/mds"
if [ "${sampling}" = true ]; then
  for _ in $(seq 500); do [ -f "${FAKE_AWK}" ] && break; command -p sleep 0.01; done
  [ -f "${FAKE_AWK}" ] || { echo "the sampling awk never started" >&2; exit 2; }
  echo "  400   399   0:00.00 $(cat "${FAKE_AWK}")"
  rm -f "${FAKE_AWK}"
fi
}
table | while IFS= read -r line; do
  if [ "${FAKE_AS_ROOT:-false}" != true ] && [[ "${line}" == *"/launchd_sim "* ]]; then
    line="${line%% /Library/*} (launchd_sim)"
  fi
  [ "${width}" -eq 0 ] || line="${line:0:${width}}"
  printf '%s\n' "${line}"
done
PS
# plutil records each preference as key=value; defaults logs its write.
cat > "${fake_bin}/plutil" <<'PLUTIL'
#!/usr/bin/env bash
set -Eeuo pipefail
case "$1" in
  -create) : > "$3" ;;
  -replace) echo "$2=$4" >> "$5" ;;
  *) exit 2 ;;
esac
PLUTIL
printf '%s\n' '#!/usr/bin/env bash' 'echo "defaults $*" >> "${FAKE_LOG}"' > "${fake_bin}/defaults"
chmod 0755 "${fake_bin}"/*

run_case() {
  case_root="${test_root}/${1}"
  mkdir -p "${case_root}/${device}/data"
  : > "${case_root}/log"
  echo 0 > "${case_root}/calls"
  printf '%s\n' "${@:3}" > "${case_root}/samples"
  env PATH="${fake_bin}:${PATH}" \
    FAKE_DEVICE="${device}" \
    FAKE_DATA="${case_root}/${device}/data" \
    FAKE_LOG="${case_root}/log" \
    FAKE_CALLS="${case_root}/calls" \
    FAKE_SAMPLES="${case_root}/samples" \
    FAKE_AWK="${case_root}/awk-arguments" \
    FAKE_BOOTED="${2}" \
    bash "${provisioner}" > "${case_root}/out" 2>&1
}

# 1. Busy windows reset the count; three quiet ones in a row settle the device.
run_case settles true 0 30 31 35 36 37 38.5 || die "a device that went quiet failed the build"
grep -Fxq '==> settled after 6 windows of 10 s' "${test_root}/settles/out" \
  || die "the settle did not wait for three quiet windows after the busy ones"
expected="$(printf '%s\n' \
  "simctl bootstatus ${device} -b" \
  "simctl shutdown ${device}" \
  'defaults write com.apple.iphonesimulator ConnectHardwareKeyboard -bool false')"
[ "$(cat "${test_root}/settles/log")" = "${expected}" ] \
  || die "the device was not booted, settled and shut down before the host preference"
expected="$(printf '%s\n' KeyboardAutocorrection=NO KeyboardPrediction=NO \
  KeyboardContinuousPathEnabled=NO DidShowContinuousPathIntroduction=YES)"
[ "$(cat "${test_root}/settles/${device}/data/Library/Preferences/com.apple.Preferences.plist")" = "${expected}" ] \
  || die "the keyboard preset did not land in the device's preferences"

# 2. A device that never quiets is shut down at the bound without failing the build.
read -ra busy <<< "$(seq -s " " 0 30 3000)"
run_case busy true "${busy[@]}" || die "a busy device failed the build"
grep -Fq 'still busy after 60 windows' "${test_root}/busy/out" || die "the settle wait was not bounded"
grep -Fxq "simctl shutdown ${device}" "${test_root}/busy/log" || die "a busy device was left running"

# 3. Without the device's launchd_sim the wait is skipped, never read from another device
# or from the awk that reads the samples.
run_case missing false 0 || die "a missing launchd_sim failed the build"
grep -Fq "no launchd_sim for ${device}" "${test_root}/missing/out" \
  || die "another device's tree or the sampling awk stood in for the prewarmed one"

echo "Tart simulator prewarm provisioner fake tests passed"

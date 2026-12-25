#!/bin/sh
# Install the simulator build in a fresh iPhone simulator, start it, check it
# is still running after a while and save a screenshot.
#
#   ios/simulator-smoke.sh out/ios/sim/TeXReader.app out/ios/simulator.png
set -eu
app="$1"
shot="${2:-out/ios/simulator.png}"
bundle_id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Info.plist")

runtime=$(xcrun simctl list runtimes available | grep -o 'com.apple.CoreSimulator.SimRuntime.iOS-[0-9-]*' | tail -1)
devtype=$(xcrun simctl list devicetypes | grep -o 'com.apple.CoreSimulator.SimDeviceType.iPhone-[0-9][0-9]*' | sort -t- -k2 -n | tail -1)
echo "runtime $runtime, device $devtype"
udid=$(xcrun simctl create tex-reader-smoke "$devtype" "$runtime")
trap 'xcrun simctl shutdown "$udid" >/dev/null 2>&1 || true; xcrun simctl delete "$udid" >/dev/null 2>&1 || true' EXIT

xcrun simctl boot "$udid"
xcrun simctl bootstatus "$udid" -b
xcrun simctl install "$udid" "$app"
xcrun simctl launch "$udid" "$bundle_id"
sleep 20
mkdir -p "$(dirname "$shot")"
xcrun simctl io "$udid" screenshot "$shot"

# A crashed app has no running process: launchctl shows "-" for its pid.
running=$(xcrun simctl spawn "$udid" launchctl list | grep "$bundle_id" || true)
echo "launchctl: $running"
case "$running" in
    "") echo "app is not running" >&2; exit 1 ;;
    -*) echo "app exited" >&2; exit 1 ;;
esac
echo "app is running; screenshot in $shot"

# And it drew a page: mostly light background with dark text on it.
sips -s format bmp "$shot" --out "${shot%.png}.bmp" >/dev/null
python3 "$(dirname "$0")/check-screenshot.py" "${shot%.png}.bmp"

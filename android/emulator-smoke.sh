#!/bin/bash
# Install the APK in a fresh x86_64 Android emulator (no window), start it,
# check it's still running after a while, save a screenshot and the log.
#
#   android/emulator-smoke.sh tex-reader.apk out/emulator.png
set -euo pipefail
apk="$1"
shot="${2:-out/emulator.png}"
pkg=org.example.texreader
api=34
image="system-images;android-$api;google_apis;x86_64"

sdk="$ANDROID_HOME"
# Make avdmanager and the emulator agree on where AVDs live.
export ANDROID_AVD_HOME="$HOME/.android/avd"
mkdir -p "$ANDROID_AVD_HOME"
sdkmanager="$sdk/cmdline-tools/latest/bin/sdkmanager"
avdmanager="$sdk/cmdline-tools/latest/bin/avdmanager"
# Answer the licence prompts. (Not `yes |`: with pipefail its broken pipe
# fails the script.)
printf 'y\n%.0s' $(seq 1 30) | "$sdkmanager" --install "emulator" "platform-tools" "$image" >/dev/null
echo no | "$avdmanager" create avd -n smoke -k "$image" -d pixel_6 --force
"$sdk/emulator/emulator" -list-avds

"$sdk/emulator/emulator" -accel-check || true
"$sdk/emulator/emulator" -avd smoke -no-window -no-audio -no-boot-anim -gpu swiftshader_indirect \
    -no-snapshot -camera-back none -camera-front none -memory 4096 >/tmp/emulator.log 2>&1 &
emu_pid=$!
adb="$sdk/platform-tools/adb"
fail() {
    echo "$1" >&2
    echo "--- emulator log (last 60 lines) ---" >&2
    tail -60 /tmp/emulator.log >&2 || true
    exit 1
}
"$adb" start-server >/dev/null
for i in $(seq 1 60); do
    kill -0 "$emu_pid" 2>/dev/null || fail "emulator exited"
    "$adb" devices | grep -q "emulator-.*device$" && break
    [ "$i" = 60 ] && fail "emulator never showed up in adb"
    sleep 5
done
booted=0
for _ in $(seq 1 120); do
    kill -0 "$emu_pid" 2>/dev/null || fail "emulator exited"
    if [ "$("$adb" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; then
        booted=1
        break
    fi
    sleep 5
done
[ "$booted" = 1 ] || fail "emulator didn't finish booting in 10 minutes"
echo "booted: $("$adb" shell getprop ro.build.version.release | tr -d '\r')"
"$adb" shell input keyevent 82 || true   # dismiss the lock screen
# Window animations off: on the software-GPU emulator the window manager's
# transition can stall ("never received commit callback"), leaving the
# launcher in front of a started app.
for k in window_animation_scale transition_animation_scale animator_duration_scale; do
    "$adb" shell settings put global "$k" 0 || true
done
sleep 20   # let the launcher and system UI settle after boot

"$adb" install -r "$apk"
"$adb" logcat -c
launch() {
    "$adb" shell input keyevent 82 >/dev/null 2>&1 || true
    "$adb" shell am start -W -n "$pkg/android.app.NativeActivity" \
        -a android.intent.action.MAIN -c android.intent.category.LAUNCHER || true
}
launch
# Wait until our window has focus (the emulator has no GPU, so the first
# start can be slow), then give it time to draw. On a slow boot the launcher
# can stay in front even though the app started, so restart it every 30 s.
focused=0
for i in $(seq 1 40); do
    focus=$("$adb" shell dumpsys window 2>/dev/null | grep -m1 mCurrentFocus | tr -d '\r' || true)
    case "$focus" in *"$pkg"*) focused=1; break ;; esac
    if [ $((i % 10)) = 0 ]; then
        echo "no focus after $i checks ($focus); restarting the app"
        "$adb" shell am force-stop "$pkg" || true
        "$adb" shell input keyevent 3 || true   # home
        sleep 3
        launch
    fi
    sleep 3
done
echo "focus after ${i} checks: $focus"
[ "$focused" = 1 ] || echo "warning: the app never took the window focus"
sleep 15
mkdir -p "$(dirname "$shot")"
"$adb" exec-out screencap -p > "$shot"
"$adb" logcat -d > "$(dirname "$shot")/logcat.txt" || true

echo "--- app log ---"
grep -iE "texreader|slint|rust|panic|ANR|FATAL|NativeActivity" "$(dirname "$shot")/logcat.txt" | tail -40 || true
pid=$("$adb" shell pidof "$pkg" | tr -d '\r' || true)
echo "pid: ${pid:-none}"
if [ -z "$pid" ]; then
    echo "app is not running; last log lines:" >&2
    grep -iE "texreader|rust|panic|FATAL|AndroidRuntime" "$(dirname "$shot")/logcat.txt" | tail -40 >&2 || true
    exit 1
fi
echo "app is running; screenshot in $shot"
cat > /tmp/screen-check.py <<'PY'
import sys, zlib, struct
# Count light page vs dark ink pixels in the PNG (stdlib only).
data = open(sys.argv[1], "rb").read()
pos, chunks = 8, []
w = h = 0
while pos < len(data):
    n, kind = struct.unpack(">I4s", data[pos:pos + 8])
    body = data[pos + 8:pos + 8 + n]
    if kind == b"IHDR":
        w, h, depth, ctype = struct.unpack(">IIBB", body[:10])
    elif kind == b"IDAT":
        chunks.append(body)
    pos += 12 + n
raw = zlib.decompress(b"".join(chunks))
bpp = 4 if ctype == 6 else 3
stride = w * bpp
rows, prev, i = [], bytearray(stride), 0
for _ in range(h):
    f = raw[i]; line = bytearray(raw[i + 1:i + 1 + stride]); i += 1 + stride
    for x in range(stride):
        a = line[x - bpp] if x >= bpp else 0
        b = prev[x]; c = prev[x - bpp] if x >= bpp else 0
        if f == 1: line[x] = (line[x] + a) & 255
        elif f == 2: line[x] = (line[x] + b) & 255
        elif f == 3: line[x] = (line[x] + (a + b) // 2) & 255
        elif f == 4:
            p = a + b - c; pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
            line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
    rows.append(line); prev = line
ink = paper = total = 0
for y in range(0, h, 4):
    r = rows[y]
    for x in range(0, w, 4):
        lum = (r[x * bpp] * 299 + r[x * bpp + 1] * 587 + r[x * bpp + 2] * 114) // 1000
        total += 1
        ink += lum < 90
        paper += lum > 200
print(f"{w}x{h}: {100 * paper / total:.1f}% light page, {100 * ink / total:.1f}% dark ink")
# A coarse picture of the screen in the log: each character is the average
# brightness of a cell, darker characters are darker.
ramp = "@%#*+=-:. "
cw, ch = max(1, w // 45), max(1, h // 60)
for cy in range(0, h - ch + 1, ch):
    line = ""
    for cx in range(0, w - cw + 1, cw):
        acc = n = 0
        for y in range(cy, cy + ch, 3):
            r = rows[y]
            for x in range(cx, cx + cw, 3):
                acc += (r[x * bpp] * 299 + r[x * bpp + 1] * 587 + r[x * bpp + 2] * 114) // 1000
                n += 1
        line += ramp[min(9, (acc // n) * 10 // 256)]
    print("|" + line + "|")
import os
if not os.environ.get("SCREEN_CHECK_NO_FAIL") and (paper / total < 0.5 or not 0.005 < ink / total < 0.4):
    sys.exit("screenshot doesn't look like a page of text")
PY
python3 /tmp/screen-check.py "$shot"

# ---- File menu (a soft check: prints what happened, never fails the job) ----
# Put a Markdown file in Documents, allow file access the way the Settings
# switch would, tap the folder button, then Documents, then the file.
echo "--- file menu ---"
set +e +o pipefail   # nothing below may fail the job
printf '# Emulator test file\n\nOpened from the file menu: $e^{i\\pi} + 1 = 0$.\n' > /tmp/emulator-test.md
"$adb" shell mkdir -p /sdcard/Documents
"$adb" push /tmp/emulator-test.md /sdcard/Documents/emulator-test.md >/dev/null
"$adb" shell appops set --uid "$pkg" MANAGE_EXTERNAL_STORAGE allow || true
dens=$("$adb" shell wm density | tr -d '\r' | grep -oE '[0-9]+' | tail -1)
top=$("$adb" shell dumpsys window windows | tr -d '\r' | awk -v p="$pkg" '
    index($0, "Window{") && index($0, p) { inwin = 1 }
    inwin && match($0, /(mFrame|frame)=\[[0-9]+,[0-9]+\]/) {
        s = substr($0, RSTART, RLENGTH); sub(/.*,/, "", s); sub(/\]/, "", s); if (!done) print s; done = 1 }')
top=${top:-0}
echo "density $dens, window top $top px"
px() { python3 -c "print(round($1 * $dens / 160))"; }
tap() { "$adb" shell input tap "$(px "$1")" "$(( top + $(px "$2") ))"; sleep 3; }
row_y() { echo $(( 48 + 73 + 48 * $1 + 24 )); }   # toolbar, menu header, rows of 48
logrows() { "$adb" logcat -d | grep -a "file menu" | tail -1 | sed 's/.*rows=//' | tr -d '\r'; }
index_of() { logrows | tr '|' '\n' | grep -n -x -m1 "$1" | cut -d: -f1; }
"$adb" shell dumpsys window windows | tr -d '\r' | grep -E "Window #|mFrame|frame=|mAttrs" | grep -A4 "$pkg" | head -12
# The app's window may start below the status bar: try the folder button
# at a few heights until the menu says it opened.
opened=0
for t in "$top" 63 84 105 126 147; do
    "$adb" logcat -c
    top=$t
    tap 74 24
    if "$adb" logcat -d | grep -aq "file menu"; then opened=1; break; fi
done
"$adb" exec-out screencap -p > /tmp/after-taps.png
echo "screen after the taps:"
SCREEN_CHECK_NO_FAIL=1 python3 /tmp/screen-check.py /tmp/after-taps.png
"$adb" logcat -d | grep -aiE "texreader|slint|input" | tail -15
echo "window top used: $top px (menu opened: $opened)"
"$adb" logcat -d | grep -a "file menu" | tail -1
[ "$opened" = 1 ] || echo "warning: the file menu didn't open"
if i=$(index_of Documents) && [ -n "$i" ]; then
    tap 150 "$(row_y $((i - 1)))"
    "$adb" logcat -d | grep -a "file menu" | tail -1
    if j=$(index_of emulator-test.md) && [ -n "$j" ]; then
        tap 150 "$(row_y $((j - 1)))"
        sleep 3
        "$adb" exec-out screencap -p > "$(dirname "$shot")/emulator-file.png" || true
        if "$adb" logcat -d | grep -a "opened emulator-test"; then
            echo "file menu: opened a file from Documents"
        else
            echo "warning: tapping the file didn't open it"
        fi
    else
        echo "warning: emulator-test.md not listed in Documents"
    fi
else
    echo "warning: no Documents row in the file menu"
fi
exit 0

#!/usr/bin/env bash
# Usage: android/walk/emulator.sh API COMMAND [ARGUMENT…]
#
# Runs COMMAND while an emulator of that Android (36 is Android 16) is up, and stops it afterwards.
# For CI and a Linux computer with KVM; needs ANDROID_HOME with the command line tools.
set -euo pipefail

api=$1
shift
sdk="${ANDROID_HOME:?set ANDROID_HOME}"
tools="$(ls -d "$sdk"/cmdline-tools/*/bin | sort -V | tail -1)"
export PATH="$tools:$sdk/platform-tools:$sdk/emulator:$PATH"
# Both tools look for the emulator's files here.
export ANDROID_AVD_HOME="${ANDROID_AVD_HOME:-$HOME/.android/avd}"
mkdir -p "$ANDROID_AVD_HOME"
image="system-images;android-$api;google_apis;x86_64"

set +o pipefail
yes | sdkmanager --install emulator platform-tools "$image" >/dev/null
set -o pipefail
echo no | avdmanager create avd --force --name walk --package "$image" --device pixel_6 >/dev/null
log="$(mktemp)"
emulator -avd walk -no-window -no-audio -no-boot-anim -no-snapshot -gpu swiftshader_indirect \
    -memory 4096 -cores 4 >"$log" 2>&1 &
pid=$!
trap 'adb emu kill >/dev/null 2>&1 || true; kill "$pid" 2>/dev/null || true' EXIT

for _ in $(seq 1 150); do
    if [ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; then break; fi
    kill -0 "$pid" 2>/dev/null || { tail -30 "$log" >&2; exit 1; }
    sleep 2
done
[ "$(adb shell getprop sys.boot_completed | tr -d '\r')" = 1 ] || { tail -30 "$log" >&2; echo "the emulator did not start" >&2; exit 1; }
# Nothing moves by itself, and the keyboard shows as on a phone.
for scale in window_animation_scale transition_animation_scale animator_duration_scale; do
    adb shell settings put global "$scale" 0
done
adb shell settings put global hide_error_dialogs 1
adb shell settings put secure show_ime_with_hard_keyboard 1
adb shell input keyevent 82
# It says that it has started while it still does: wait until it has little to do.
for _ in $(seq 1 30); do
    if adb shell uptime | awk -F'load average: ' '{split($2, l, ","); exit !(l[1] < 6)}'; then break; fi
    sleep 4
done
"$@"

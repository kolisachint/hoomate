#!/usr/bin/env bash
# Usage: android/walk/demo.sh APP.apk SHOTS_DIR [STEP…]
#
# Installs the app on the phone that adb reaches and walks it (walk.py) against a new demo host on
# this computer. The phone reaches the host at its own 127.0.0.1, which adb leads here.
set -euo pipefail
apk="$(realpath "$1")"
mkdir -p "$2"
shots="$(realpath "$2")"
shift 2
cd "$(dirname "$0")/../.."

home="$(mktemp -d)"
out="$(scripts/demo-host.sh "$home")"
line="$(echo "$out" | head -1)"
echo "$out" | tail -1 >"$home/pid"
# The walk takes the laptop away and brings it back.
export HOST_KILL="kill \$(cat '$home/pid')"
export HOST_START="HOOMATE_HOME='$home' '${HOOMATE_BIN:-$PWD/target/debug/hoomate}' host --demo >>'$home/host.log' 2>&1 & echo \$! >'$home/pid'"
trap 'kill "$(cat "$home/pid")" 2>/dev/null || true' EXIT
port="$(echo "$line" | sed -E 's#^hoomate://[^:/]+:([0-9]+).*#\1#')"
adb reverse "tcp:$port" "tcp:$port"
adb install -r "$apk"
python3 android/walk/walk.py "$(echo "$line" | sed -E 's#^(hoomate://)[^:/]+#\1127.0.0.1#')" "$shots" "$@"

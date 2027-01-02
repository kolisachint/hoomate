#!/usr/bin/env bash
# Usage: android/walk/live.sh APP.apk SHOTS_DIR [STEP…]
#
# Installs the app on the phone that adb reaches and walks it (live.py) against a new host on this
# computer that drives the real hoocode with OpenCode Go (muse-ember-1.1). hoocode reads the key from
# OPENCODE_API_KEY; it is never printed. Needs `hoocode` on PATH and a built hoomate.
set -euo pipefail
apk="$(realpath "$1")"
mkdir -p "$2"
shots="$(realpath "$2")"
shift 2
cd "$(dirname "$0")/../.."
: "${OPENCODE_API_KEY:?live needs the key in the environment}"
bin="$PWD/${HOOMATE_BIN:-target/debug/hoomate}"
hoocode="$(command -v hoocode)"

tmp="$(mktemp -d)"
export HOOMATE_HOME="$tmp/hoomate"
mkdir -p "$HOOMATE_HOME" "$tmp/home/.hoocode"
echo '{"providers": {"opencode-go": {"baseUrl": "https://opencode.ai/zen/go/v1"}}}' >"$tmp/home/.hoocode/models.json"
cat >"$tmp/home/.hoocode/settings.json" <<'EOF'
{"defaultProvider": "opencode-go", "defaultModel": "muse-ember-1.1", "autoNameSessions": false}
EOF
echo "{\"listen\": \"127.0.0.1:7466\", \"hoocode\": \"$hoocode\", \"name\": \"My laptop\"}" >"$HOOMATE_HOME/config.json"

HOME="$tmp/home" HOOCODE_OFFLINE=1 "$bin" host >"$tmp/host.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
for _ in $(seq 1 100); do
    if grep -q "listening on" "$tmp/host.log"; then break; fi
    sleep 0.2
done
line="$("$bin" pair 2>/dev/null)"
adb reverse tcp:7466 tcp:7466
adb install -r "$apk"
status=0
python3 android/walk/live.py "$(echo "$line" | sed -E 's#^(hoomate://)[^:/]+#\1127.0.0.1#')" "$shots" "$@" || status=$?
"$bin" tree || true
if [ "$status" != 0 ]; then tail -40 "$tmp/host.log"; fi
exit "$status"

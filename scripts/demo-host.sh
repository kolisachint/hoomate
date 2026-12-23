#!/usr/bin/env bash
# Usage: scripts/demo-host.sh [HOOMATE_HOME]      (default: a new temporary folder)
#
# Starts `hoomate host --demo` (the scripted worker, no hoocode needed) in the background with a
# few channels and asks seeded, and prints two lines: the pairing line, then the host's pid.
# The iPhone UI walk (CI apple job) and the desktop screenshots run against it. Stop it with
# `kill <pid>`. Needs a built `hoomate` (cargo build -p hoomate-cli); HOOMATE_BIN overrides it.
set -euo pipefail
cd "$(dirname "$0")/.."

bin="${HOOMATE_BIN:-target/debug/hoomate}"
export HOOMATE_HOME="${1:-$(mktemp -d)}"
log="$HOOMATE_HOME/host.log"
mkdir -p "$HOOMATE_HOME"

"$bin" host --demo >"$log" 2>&1 &
pid=$!
# Wait for the host to listen (it writes the config and the pairing token first).
for _ in $(seq 1 100); do
    if grep -q "listening on" "$log" 2>/dev/null; then break; fi
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.2
done
"$bin" tree >/dev/null || { cat "$log" >&2; kill "$pid" 2>/dev/null; exit 1; }

"$bin" channel add "Personal/Garden plan" --emoji "🌱" --group-emoji "🏡" \
    --description "Beds, seeds and the spring plan" >/dev/null
"$bin" channel add "Personal/Paperwork" --emoji "🗂️" --description "Forms, bills and renewals" \
    >/dev/null
"$bin" channel add "Code/hoomate" --emoji "🦉" --group-emoji "💻" \
    --description "This app: host, apps, releases" >/dev/null
"$bin" ask --channel "Garden plan" "Plan a small vegetable garden for the spring" >/dev/null
"$bin" ask --channel "hoomate" "Write the release notes for v0.1" >/dev/null
"$bin" ask "Find a dentist open on Saturdays" >/dev/null
# The scripted worker reaches its first question after a few paced steps.
for _ in $(seq 1 60); do
    tree="$("$bin" tree)"
    case "${tree%%$'\n'*}" in *"3 things need you"*) break ;; esac
    sleep 0.5
done

"$bin" pair 2>/dev/null
echo "$pid"

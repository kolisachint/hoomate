#!/usr/bin/env bash
# Usage: scripts/demo-host.sh [HOOMATE_HOME]      (default: a new temporary folder)
#
# Starts `hoomate host --demo` (the scripted worker, no hoocode needed) in the background with a
# few channels, asks, chats and artefacts seeded, and prints two lines: the pairing line, then the host's pid.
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
# A few artefacts of each kind, and two chats.
files="$HOOMATE_HOME/demo-files"
mkdir -p "$files"
cat >"$files/planting-calendar.md" <<'EOF'
# Planting calendar

Sow **indoors** first, then plant out after the last frost.

## March

- Tomatoes and peppers, indoors
- Peas, outdoors

## April

- [x] Order seeds
- [ ] Turn the compost
- [ ] Beans, under cover
EOF
cat >"$files/seed-costs.csv" <<'EOF'
Seed,Packets,Cost
Tomato,2,£4.20
Pea,3,£5.10
Bean,1,£2.40
EOF
cat >"$files/bed-plan.html" <<'EOF'
<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Bed plan</title>
<style>body{font:16px/1.5 system-ui;margin:2rem;max-width:36rem}td{border:1px solid #bbb;padding:.6rem 1rem}</style></head>
<body><h1>Bed plan</h1><p>Two beds, each 1 m by 2 m.</p>
<table><tr><td>Tomatoes</td><td>Basil</td></tr><tr><td>Peas</td><td>Beans</td></tr></table>
</body></html>
EOF
"$bin" add --channel "Garden plan" "$files"/planting-calendar.md "$files"/seed-costs.csv \
    "$files"/bed-plan.html >/dev/null
"$bin" chat "What grows well next to tomatoes?" >/dev/null
"$bin" chat "Make a one page list of easy dinners" >/dev/null

"$bin" ask --channel "Garden plan" "Plan a small vegetable garden for the spring" >/dev/null
"$bin" ask --channel "hoomate" "Write the release notes for v0.1" >/dev/null
"$bin" ask "Find a dentist open on Saturdays" >/dev/null
# The scripted worker reaches its first question after a few paced steps.
for _ in $(seq 1 60); do
    if "$bin" tree | head -1 | grep -q "(3 need you)"; then break; fi
    sleep 0.5
done

"$bin" pair 2>/dev/null
echo "$pid"

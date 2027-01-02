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
cat >"$files/planting-calendar.md" <<EOF
# Planting calendar

Sow **indoors** first, then plant out after the last frost.

![The beds from above](garden.png)

## March

- Tomatoes and peppers, indoors
- Peas, outdoors

## April

- [x] Order seeds
- [ ] Turn the compost
- [ ] Beans, under cover

## The rest of the year

$(for m in May June July August September October; do
    printf '### %s\n\nLook at every bed once a week. Water early in the day, and note what grew well.\n\n- Weed between the rows\n- Pick what is ripe\n- Sow the next row\n\n' "$m"
done)
EOF
cat >"$files/seed-costs.csv" <<'EOF'
Seed,Packets,Cost
Tomato,2,£4.20
Pea,3,£5.10
Bean,1,£2.40
EOF
# A page with its own style, script, picture and second page beside it.
cat >"$files/bed-plan.html" <<'EOF'
<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Bed plan</title>
<link rel="stylesheet" href="bed-plan.css"></head>
<body><h1>Bed plan</h1><p>Two beds, each 1 m by 2 m.</p>
<p id="beds">The script did not run.</p>
<p><button id="water">Water the beds</button> <button id="clear">Clear</button> <span id="watered">Not watered yet</span></p>
<p><img src="beds.svg" alt="The two beds from above" width="240" height="120">
<img src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 40'%3E%3Ccircle cx='20' cy='20' r='18' fill='%23e0a030'/%3E%3C/svg%3E" alt="The sun" width="40" height="40"></p>
<p><a href="bed-notes.html">Notes on the beds</a></p>
<p><a href="planting-calendar.md">The planting calendar</a></p>
<p><a href="https://example.org/">More on raised beds</a></p>
<h2>Week by week</h2><ol id="weeks"></ol>
<script src="bed-plan.js"></script>
</body></html>
EOF
cat >"$files/bed-plan.css" <<'EOF'
body { font: 16px/1.5 system-ui; margin: 2rem; max-width: 36rem; color: #223; background: #fbfaf5 }
td { border: 1px solid #bbb; padding: .6rem 1rem }
li { padding: .5rem 0 }
button { font: inherit; padding: .4rem .9rem }
EOF
cat >"$files/bed-plan.js" <<'EOF'
const beds = [["Tomatoes", "Basil"], ["Peas", "Beans"]];
document.getElementById("beds").innerHTML = "<table>" +
  beds.map(row => "<tr>" + row.map(x => `<td>${x}</td>`).join("") + "</tr>").join("") + "</table>";
let times = Number(localStorage.getItem("watered") || 0);
const say = () => { document.getElementById("watered").textContent = times ? `Watered, ${times} so far` : "Not watered yet"; };
document.getElementById("water").onclick = () => { times += 1; localStorage.setItem("watered", times); say(); };
say();
document.getElementById("clear").onclick = () => { if (confirm("Start counting again?")) { times = 0; localStorage.setItem("watered", 0); say(); } };
for (let week = 1; week <= 20; week++) {
  const li = document.createElement("li");
  li.textContent = `Week ${week}: look at the beds, pull the weeds and water them if it was dry.`;
  document.getElementById("weeks").append(li);
}
EOF
cat >"$files/beds.svg" <<'EOF'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 120"><rect x="5" y="10" width="105" height="100" rx="8" fill="#7aa874"/><rect x="130" y="10" width="105" height="100" rx="8" fill="#c98b5f"/></svg>
EOF
cat >"$files/bed-notes.html" <<'EOF'
<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Bed notes</title>
<link rel="stylesheet" href="bed-plan.css"></head>
<body><h1>Bed notes</h1><p>The left bed has more sun.</p>
<p><a href="bed-plan.html">Back to the plan</a></p></body></html>
EOF
# A picture: one bed from above.
python3 -I - "$files/garden.png" <<'EOF'
import struct, sys, zlib
w, h = 480, 320
rows = b"".join(b"\0" + b"".join(
    bytes((122, 168, 116) if (x // 40 + y // 40) % 2 else (201, 139, 95)) for x in range(w)) for y in range(h))
chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
EOF
"$bin" add --channel "Garden plan" "$files"/planting-calendar.md "$files"/seed-costs.csv \
    "$files"/bed-plan.html "$files"/garden.png scripts/demo/spring-walk.mp4 >/dev/null
# The rest of the page goes beside it, as an agent would leave it.
kept="$(dirname "$(find "$HOOMATE_HOME/channels" -name bed-plan.html | head -1)")"
cp "$files"/bed-plan.css "$files"/bed-plan.js "$files"/beds.svg "$files"/bed-notes.html "$kept/"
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

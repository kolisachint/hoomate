#!/usr/bin/env bash
# Temporary: the real desktop app on the live model, driven by clicks. $1: the hoomate checkout, $2: pictures.
set -uo pipefail
repo=$1 out=$2; mkdir -p "$out"; w=$(mktemp -d)
export DISPLAY=:7 LIBGL_ALWAYS_SOFTWARE=1 HOOCODE_OFFLINE=1
export VK_DRIVER_FILES=$(ls /usr/share/vulkan/icd.d/lvp*.json | head -1)
export HOME=$w/home HOOMATE_HOME=$w/hoomate; mkdir -p "$HOME/.hoocode" "$HOOMATE_HOME" "$w/app" "$HOME/.config/openbox"
echo '{"providers":{"opencode-go":{"baseUrl":"https://opencode.ai/zen/go/v1"}}}' > "$HOME/.hoocode/models.json"
echo '{"defaultProvider":"opencode-go","defaultModel":"muse-ember-1.1","autoNameSessions":false,"enableImage":true,"enableWeb":true,"scopedModels":[{"model":"opencode-go/gpt-5.6-luna","image":"only"}]}' > "$HOME/.hoocode/settings.json"
echo "{\"listen\":\"127.0.0.1:7466\",\"hoocode\":\"$(command -v hoocode)\",\"name\":\"laptop\"}" > "$HOOMATE_HOME/config.json"
Xvfb :7 -screen 0 1280x800x24 >/dev/null 2>&1 & sleep 2
"$repo/target/debug/hoomate" host > "$w/host.log" 2>&1 &
for i in $(seq 100); do grep -q "listening on" "$w/host.log" && break; sleep .2; done
pair=$("$repo/target/debug/hoomate" pair 2>/dev/null)
HOOMATE_HOME=$w/app "$repo/target/debug/hoomate-desktop" --pair "$pair" > "$w/app.log" 2>&1 &
sleep 6; W=$(xdotool search --onlyvisible --class Hoomate | tail -1); xdotool windowmove $W 0 0 windowsize $W 1280 800 windowfocus $W; sleep 1
n=0; t0=$(date +%s)
shot() { n=$((n+1)); import -window root "$out/$(printf %02d $n)-$1.png"; echo "$(( $(date +%s)-t0 ))s $1"; }
ck() { xdotool mousemove $1 $2; sleep .2; xdotool click 1; sleep .5; }
say() { ck 800 766; xdotool type --delay 8 -- "$1"; sleep .3; xdotool key Return; sleep 1; }
tasks() { python3 -I - "$HOOMATE_HOME/state.json" <<'P'
import json,sys
for t in json.load(open(sys.argv[1]))["snapshot"]["tasks"]:
    w=(t.get("work") or {}); a=(t.get("ask") or {})
    print(t["id"],t["state"],"|",t["title"],"|",w.get("doing",""),"|",a.get("question",""),"|",(t.get("summary") or t.get("failure") or "")[:200].replace("\n"," "))
P
}
# Answers what waits with key 1 on Home until no task works or waits, at most $2 seconds.
limit() { grep -q "limit reached" "$HOOMATE_HOME/state.json" && { echo "usage limit reached: the walk ends"; rm -f "$out"/*.png; kill $(jobs -p); exit 0; }; }
settle() { limit; local end=$(( $(date +%s)+$2 )) last=""; while [ $(date +%s) -lt $end ]; do
    s=$(tasks); [ "$s" != "$last" ] && { echo "$s" | sed 's/^/    /'; last=$s; }
    if echo "$s" | grep -q " needs_you "; then ck 50 70; shot "$1-asks"; xdotool mousemove 1100 600; xdotool key 1; sleep 3; continue; fi
    echo "$s" | grep -q " working " || { [ -n "$s" ] && break; }
    sleep 1; done; }
deep() { python3 -I -c 'import os,sys; print(max([r.count("/subagents") for r,_,_ in os.walk(sys.argv[1])]+[0]))' "$HOME/.hoocode/sessions"; }
shot first
ck 80 217; shot general
say "What should I check before a long bike ride? Two sentences."; sleep 20; shot answer
say "Write a one page packing list for a weekend in the hills, as a document."; sleep 12; limit; shot list-started; settle list 240; ck 80 217; sleep 1; shot list-done
ck 600 697; sleep 2; shot list-open; ck 310 22
say "Start a task: compare a city bike, a gravel bike and an e-bike. Use three helpers at the same time, one per bike, and let the first of them use a helper of its own, which uses one more. Then make one web page with a table."
for i in $(seq 90); do sleep 1; tasks | grep -q "helper" && break; done; tasks | sed 's/^/    /'; shot helpers-feed; ck 110 246; sleep 1; shot helpers-page; ck 1254 22
settle helpers 420; echo "helpers went $(deep) levels deep"; grep -ho '"modelId":"[^"]*"' -r "$HOME/.hoocode/sessions" --include='dispatch-*.jsonl' | sort | uniq -c
ck 80 217; sleep 1; shot helpers-done; ck 600 697; sleep 2; shot helpers-open; ck 310 22
say "Draw a small owl on a branch at night, as a picture."; sleep 15; settle owl 240; ck 80 217; sleep 1; shot owl-done; ck 600 697; sleep 2; shot owl-open; ck 310 22
ck 80 217; say "Search the web for the newest stable version of the Rust language and tell me it, with the page you read."; sleep 12; settle web 180; ck 80 217; sleep 1; shot web-done
say "Start a task: give one helper the job to write one line about herons into the new file heron.md. Do not write the file yourself. Then tell me exactly what the helper reported."; sleep 10; settle helperfile 240; ck 80 217; sleep 1; shot helperfile-done; find "$HOOMATE_HOME" -name "heron.md" | sed "s#$w##"
say "Start a task: use two helpers in the background, and let each of them use a helper of its own. Each writes 1500 words about one bird. No files."
for i in $(seq 90); do sleep 1; ps -eo args | grep -q "[/]subagents/.*/subagents/" && break; done; ck 110 246; sleep 1; shot stop-before; echo "helpers running: $(ps -eo args | grep -c "[m]ode json.*/subagents/")"
ck 1216 150; sleep 3; shot stop-after; echo "helpers running after Stop: $(ps -eo args | grep -c "[m]ode json.*/subagents/")"; tasks | sed 's/^/    /'; ck 1254 22
ck 50 70; sleep 1; shot home-end; ck 50 153; sleep 1; shot artefacts-end
say "every weekday at 7 make a short tech digest"; sleep 3; shot schedule
tasks | sed 's/^/    /'; tail -5 "$w/host.log"
kill $(jobs -p) 2>/dev/null; true
# again, for 1.0.32 and results that lead with the answer

#!/usr/bin/env bash
# Temporary: a live host, and the iPhone app on it. Runs in the hoomate checkout.
set -uo pipefail
w=$(mktemp -d); real=$HOME
mkdir -p "$w/home/.hoocode" "$w/hoomate"
echo '{"providers":{"opencode-go":{"baseUrl":"https://opencode.ai/zen/go/v1"}}}' > "$w/home/.hoocode/models.json"
echo '{"defaultProvider":"opencode-go","defaultModel":"muse-ember-1.1","autoNameSessions":false,"enableImage":true,"enableWeb":true,"scopedModels":[{"model":"opencode-go/gpt-5.6-luna","image":"only"}]}' > "$w/home/.hoocode/settings.json"
echo "{\"listen\":\"127.0.0.1:7466\",\"hoocode\":\"$(command -v hoocode)\",\"name\":\"laptop\"}" > "$w/hoomate/config.json"
export HOOMATE_HOME=$w/hoomate HOOCODE_OFFLINE=1
HOME=$w/home target/debug/hoomate host > "$w/host.log" 2>&1 & host=$!
for i in $(seq 100); do grep -q "listening on" "$w/host.log" && break; sleep .2; done
pair=$(HOME=$w/home target/debug/hoomate pair 2>/dev/null)
unset OPENCODE_API_KEY
# How many helpers run, and how deep, every two seconds.
( while sleep 2; do ps -axo args | grep "[m]ode json" | awk '{n=gsub("/subagents/","");c++;if(n>m)m=n}END{if(c)print "HELPERS",c,"deep",m; else print "HELPERS 0"}'; done > /tmp/helpers.txt ) >/dev/null 2>&1 & watch=$!
cd ios
TEST_RUNNER_HOOMATE_PAIRING="$pair" xcodebuild -project Hoomate.xcodeproj -scheme Hoomate \
  -destination "platform=iOS Simulator,id=$SIMULATOR_UDID" -derivedDataPath build/DerivedData -resultBundlePath build/Live.xcresult \
  CODE_SIGNING_ALLOWED=NO -only-testing:HoomateUITests/HoomateWalkTests/testLive test-without-building 2>&1 | grep -vE "^ +t =|Checking|Requesting" | sed "s#$pair#PAIR#g"
grep -q "limit reached" "$HOOMATE_HOME/state.json" && { echo "usage limit reached"; touch /tmp/limit; }
python3 -I - "$HOOMATE_HOME/state.json" <<'P'
import json,sys
for t in json.load(open(sys.argv[1]))["snapshot"]["tasks"]:
    print("TASK",t["state"],"|",t["title"],"|",(t.get("summary") or t.get("failure") or "")[:300].replace("\n"," "))
P
kill $host $watch 2>/dev/null; uniq /tmp/helpers.txt; true

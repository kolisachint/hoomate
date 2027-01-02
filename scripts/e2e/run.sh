#!/usr/bin/env bash
# Usage: scripts/e2e/run.sh [mock|live]
#
# An end-to-end check of hoomate driving the real hoocode: it makes a temporary HOOMATE_HOME and
# hoocode config, starts `hoomate host`, runs the scenario in
# crates/hoomate-client/examples/e2e.rs over the wire protocol, prints its report, and stops
# everything. Exit status: 0 when every step passed.
#
#   mock  hoocode talks to hoocode's mock provider (scripts/eval/mock_provider.py in the hoocode
#         source), scripted by scripts/e2e/mock_llm.py. Needs python3 and the hoocode source.
#   live  hoocode talks to OpenCode Go (muse-ember-1.1, and gpt-5.6-luna for pictures). hoocode reads the key from
#         OPENCODE_API_KEY; this script only checks that it is set and never prints it.
#
# Environment:
#   HOOCODE_BIN     the hoocode binary (default: `hoocode` on PATH; needs 1.0.26 or newer)
#   HOOCODE_SRC     the hoocode source, for the mock provider (default: ../hoocode beside this repo)
#   E2E_KEEP        copy the host's HOOMATE_HOME here after a passing run (paths in it are
#                   rewritten), so an app can be pointed at that state later
#   E2E_KEEP_TMP=1  leave the temporary folder in place (it is printed)
set -euo pipefail
cd "$(dirname "$0")/../.."
repo=$PWD
mode="${1:-mock}"
case "$mode" in
    mock | live) ;;
    *)
        echo "usage: scripts/e2e/run.sh [mock|live]" >&2
        exit 2
        ;;
esac

hoocode_bin="${HOOCODE_BIN:-$(command -v hoocode || true)}"
if [[ -z "$hoocode_bin" || ! -x "$hoocode_bin" ]]; then
    echo "e2e: hoocode not found; put it on PATH or set HOOCODE_BIN" >&2
    exit 2
fi
hoocode_src="${HOOCODE_SRC:-$repo/../hoocode}"
mock_provider="$hoocode_src/scripts/eval/mock_provider.py"
if [[ "$mode" == mock && ! -f "$mock_provider" ]]; then
    echo "e2e: $mock_provider not found; set HOOCODE_SRC to the hoocode source" >&2
    exit 2
fi
if [[ "$mode" == live && -z "${OPENCODE_API_KEY:-}" ]]; then
    echo "e2e: live mode needs OPENCODE_API_KEY in the environment" >&2
    exit 2
fi

cargo build -q -p hoomate-cli --bin hoomate
cargo build -q -p hoomate-client --example e2e
hoomate="$repo/target/debug/hoomate"
driver="$repo/target/debug/examples/e2e"

tmp="$(mktemp -d "${TMPDIR:-/tmp}/hoomate-e2e.XXXXXX")"
export HOOMATE_HOME="$tmp/hoomate"
# hoocode reads its settings and models from $HOME/.hoocode: a fresh one for this run.
export HOME="$tmp/home"
export HOOCODE_OFFLINE=1
unset HOOCODE_CODING_AGENT_DIR HOOCODE_SKIP_PERMISSIONS
mkdir -p "$HOOMATE_HOME" "$HOME/.hoocode"
pids=()
cleanup() {
    for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
    for p in "${pids[@]}"; do wait "$p" 2>/dev/null || true; done
    if [[ "${E2E_KEEP_TMP:-}" == 1 ]]; then
        echo "e2e: kept $tmp"
    else
        rm -rf "$tmp"
    fi
}
trap cleanup EXIT

free_port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])'; }

if [[ "$mode" == mock ]]; then
    mkdir -p "$tmp/mock"
    cp "$mock_provider" "$tmp/mock/"
    python3 -I "$repo/scripts/e2e/mock_llm.py" "$tmp/mock" "$tmp/mock/port" "$tmp/mock/requests.jsonl" \
        >"$tmp/mock/log" 2>&1 &
    pids+=($!)
    for _ in $(seq 1 100); do [[ -s "$tmp/mock/port" ]] && break; sleep 0.1; done
    [[ -s "$tmp/mock/port" ]] || { cat "$tmp/mock/log" >&2; exit 1; }
    read -r port images <"$tmp/mock/port" || true
    # "reasoning": false on purpose: Settings start sessions with effort medium, which such a
    # model refuses, and hoomate must start the session on the model's own effort instead.
    cat >"$HOME/.hoocode/models.json" <<EOF
{
  "providers": {
    "mock": {
      "baseUrl": "http://127.0.0.1:$port/v1",
      "api": "openai-completions",
      "apiKey": "mock-key",
      "models": [{"id": "mock-model", "name": "Mock", "reasoning": false, "contextWindow": 128000, "maxTokens": 4096}]
    },
    "opencode-go": {
      "baseUrl": "http://127.0.0.1:$images/v1",
      "api": "openai-responses",
      "apiKey": "mock-key",
      "models": [{"id": "gpt-5.6-luna", "name": "Image mock", "contextWindow": 128000, "maxTokens": 4096}]
    }
  }
}
EOF
    provider=mock model=mock-model
    # hoocode picks the helpers' model from this list, and a provider's own free one without it.
    helpers='{"model": "mock/mock-model"}, '
else
    # The key stays in the environment: hoocode reads OPENCODE_API_KEY itself.
    cat >"$HOME/.hoocode/models.json" <<'EOF'
{
  "providers": {
    "opencode-go": {"baseUrl": "https://opencode.ai/zen/go/v1"}
  }
}
EOF
    provider=opencode-go model=muse-ember-1.1
    helpers=
fi
cat >"$HOME/.hoocode/settings.json" <<EOF
{"defaultProvider": "$provider", "defaultModel": "$model", "autoNameSessions": false,
 "enableImage": true, "scopedModels": [$helpers{"model": "opencode-go/gpt-5.6-luna", "image": "only"}]}
EOF

if [[ "$mode" == live ]]; then
    # One word from the model first: a key or a model that OpenCode refuses says so here, not as a
    # step that waits in vain.
    works=no
    for m in "$model" kimi-k3; do
        said="$(cd "$tmp" && timeout 90 "$hoocode_bin" --model "$provider/$m" -p "Reply with the word ready." \
            </dev/null 2>&1 | tail -n 1 | cut -c1-200)" || true
        echo "e2e: $provider/$m says: $said"
        [[ "$m" == "$model" && "${said,,}" == *ready* ]] && works=yes && break
    done
    if [[ $works == no ]]; then
        echo "e2e: OpenCode does not answer with $model. If it says the credential is invalid for both models," \
            "the OPENCODE_API_KEY secret needs a new key." >&2
        exit 1
    fi
fi

listen="127.0.0.1:$(free_port)"
cat >"$HOOMATE_HOME/config.json" <<EOF
{"listen": "$listen", "hoocode": "$hoocode_bin", "name": "e2e"}
EOF

"$hoomate" host >"$tmp/host.log" 2>&1 &
host_pid=$!
pids+=("$host_pid")
for _ in $(seq 1 100); do
    grep -q "listening on" "$tmp/host.log" 2>/dev/null && break
    kill -0 "$host_pid" 2>/dev/null || break
    sleep 0.1
done
grep -q "listening on" "$tmp/host.log" || { cat "$tmp/host.log" >&2; exit 1; }
pair="$("$hoomate" pair 2>/dev/null)"

echo "e2e: $mode model ($provider/$model), hoocode $("$hoocode_bin" --version 2>&1 | head -1), host on $listen"
status=0
"$driver" --pair "$pair" "--$mode" || status=$?

# Stop the host (and the mock) before the state is copied.
for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
for p in "${pids[@]}"; do wait "$p" 2>/dev/null || true; done
pids=()

if [[ $status -ne 0 ]]; then
    echo "--- host log ---"
    tail -n 40 "$tmp/host.log"
    if [[ -f "$tmp/mock/requests.jsonl" ]]; then
        echo "--- mock requests (route, turn, tool calls) ---"
        python3 -I -c 'import json,sys
for l in open(sys.argv[1]):
    e=json.loads(l); print(e["route"], e["turn_index"], e["tool_calls"], e["last_user"][-60:].replace("\n"," "))' \
            "$tmp/mock/requests.jsonl" || true
    fi
elif [[ -n "${E2E_KEEP:-}" ]]; then
    rm -rf "$E2E_KEEP"
    mkdir -p "$(dirname "$E2E_KEEP")"
    cp -a "$HOOMATE_HOME" "$E2E_KEEP"
    # Folders in the state point into the run's folder: point them at the copy.
    python3 -I - "$E2E_KEEP" "$HOOMATE_HOME" <<'EOF'
import json, pathlib, sys
keep, old = sys.argv[1], sys.argv[2]
for p in pathlib.Path(keep).rglob("*"):
    if p.is_file() and p.suffix in (".json", ".md"):
        text = p.read_text(encoding="utf-8")
        if old in text:
            p.write_text(text.replace(old, keep), encoding="utf-8")
# The copy listens where a host does by default; the run's port was a free one.
conf = pathlib.Path(keep) / "config.json"
c = json.loads(conf.read_text(encoding="utf-8"))
c["listen"] = "127.0.0.1:7466"
conf.write_text(json.dumps(c) + "\n", encoding="utf-8")
EOF
    echo "e2e: the host's state is in $E2E_KEEP (start a host on it: HOOMATE_HOME=$E2E_KEEP hoomate host)"
fi
exit $status

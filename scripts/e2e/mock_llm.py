#!/usr/bin/env python3
"""The scripted model for `scripts/e2e/run.sh mock`.

It serves hoocode's mock provider (hoocode's `scripts/eval/mock_provider.py`, which run.sh copies
next to the run) with three scripts, picked per request:

- the channel agent: any request whose user messages carry hoomate's `<context>` block. It
  starts one task with hoomate's `task_start` tool, then says one line.
- a chat: a request that asks what goes in a day bag. It says one line.
- the worker: every other request. It writes a three-step plan with `TodoWrite`, runs a shell
  command (which asks for approval), writes packing.md, marks the plan done and says a short
  final line. A reply gets one more line, and the restarted session's first turn waits long
  enough for the driver to stop it.

Usage: mock_llm.py MOCK_PROVIDER_DIR PORT_FILE [LOG_FILE]
The port goes to PORT_FILE once the server listens; the process runs until it is killed.
"""

from __future__ import annotations

import sys
import time
from pathlib import Path
from typing import Any

PLAN = ["Choose what to bring", "Write the packing list", "Check the list"]

PACKING = """# Packing list: a weekend in the hills

- Warm jacket and a fleece
- Rain shell
- Walking boots and two pairs of socks
- Water bottle and snacks
- Torch, map and a small first-aid kit
"""


def todos(done: int, doing: int | None) -> dict[str, Any]:
    items = []
    for i, step in enumerate(PLAN):
        status = "completed" if i < done else ("in_progress" if i == doing else "pending")
        items.append({"content": step, "status": status, "activeForm": step})
    return {"todos": items}


CHANNEL = [
    {
        "tool_calls": [
            {
                "id": "call_task_start",
                "name": "task_start",
                "arguments": {
                    "title": "Packing list",
                    "brief": "Write a short packing list for a weekend trip to the hills into packing.md "
                    "in this folder.",
                },
            }
        ]
    },
    {"text": "I started a task to write the packing list."},
    # Spare lines, in case hoocode asks once more.
    {"text": "Done."},
    {"text": "Done."},
]

CHAT = [{"text": "Water, a map and a warm layer."}] * 3

WORKER = [
    {"tool_calls": [{"id": "call_plan_1", "name": "TodoWrite", "arguments": todos(0, 0)}]},
    {"tool_calls": [{"id": "call_shell", "name": "Shell", "arguments": {"command": "touch packing.md"}}]},
    {"tool_calls": [{"id": "call_plan_2", "name": "TodoWrite", "arguments": todos(1, 1)}]},
    {"tool_calls": [{"id": "call_write", "name": "Write", "arguments": {"path": "packing.md", "content": PACKING}}]},
    {"tool_calls": [{"id": "call_plan_3", "name": "TodoWrite", "arguments": todos(3, None)}]},
    {"text": "The packing list for the hills is in packing.md."},
    # The reply from the channel ("Add sunscreen too").
    {"text": "Noted: I will add sunscreen next time I touch the list."},
    # The restarted session: slow enough for the driver to stop it. If the stop did not reach
    # hoocode, this line would show up in the task's thread after the stop.
    {"delay_s": 8, "text": "Starting over."},
]


def main() -> int:
    if len(sys.argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    sys.path.insert(0, str(Path(sys.argv[1]).resolve()))
    from mock_provider import MockProvider, Route  # noqa: E402

    class Routed(MockProvider):
        def pick_route(self, body: dict[str, Any]) -> str:
            for m in body.get("messages") or []:
                if m.get("role") != "user":
                    continue
                c = m.get("content")
                text = c if isinstance(c, str) else str(c)
                if "<context>" in text:
                    return "channel"
                if "day bag" in text:
                    return "chat"
            return "worker"

    log = sys.argv[3] if len(sys.argv) > 3 else None
    provider = Routed(
        {"channel": Route("channel", CHANNEL), "chat": Route("chat", CHAT), "worker": Route("worker", WORKER)},
        log_path=log,
        default="worker",
    )
    port = provider.start()
    Path(sys.argv[2]).write_text(str(port), encoding="utf-8")
    try:
        while True:
            time.sleep(1)
    except KeyboardInterrupt:
        pass
    finally:
        provider.stop()
    return 0


if __name__ == "__main__":
    sys.exit(main())

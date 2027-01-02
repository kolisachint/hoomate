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

- helpers (`helpers` in the driver): a request that names "three-deep", and the helpers it leads to.
- the things made (`made_things` in the driver): a request that names `<kind>-<chat|task>-<yes|no>`.
  Each makes its kind of file, or asks for the Image tool.

A second port answers the Image tool: a one-pixel picture, as OpenAI Responses sends it.

Usage: mock_llm.py MOCK_PROVIDER_DIR PORT_FILE [LOG_FILE]
Both ports go to PORT_FILE once the servers listen; the process runs until it is killed.
"""

from __future__ import annotations

import json
import re
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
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



def helper(n: int, what: str, beside: bool) -> dict[str, Any]:
    """Gives a part to a helper, which works beside its agent or is waited for."""
    return {
        "tool_calls": [
            {
                "id": f"call_helper_{n}",
                "name": "Agent",
                "arguments": {
                    "subagent_type": "general-purpose",
                    "description": "Find the bird",
                    "prompt": what,
                    "background": beside,
                },
            }
        ]
    }


# Helpers three levels deep: the task gives a part to one, which asks a second, which asks a third.
HELPERS = {
    "three-deep": [helper(1, "bird-one: ask another helper", True), {"text": "A helper is on it."}]
    + [{"text": "Bird: heron."}] * 2,
    "bird-one": [helper(2, "bird-two: ask another helper", False), {"text": "heron"}, {"text": "heron"}],
    "bird-two": [helper(3, "bird-three: name a bird", False), {"text": "heron"}, {"text": "heron"}],
    "bird-three": [{"delay_s": 4, "text": "heron"}] * 2,
    # The same, stopped while the third is at it.
    "stop-deep": [helper(1, "heron-one: ask another helper", True)] + [{"text": "A helper is on it."}] * 2,
    "heron-one": [helper(2, "heron-two: ask another helper", False), {"text": "heron"}],
    "heron-two": [helper(3, "heron-three: write", False), {"text": "heron"}],
    "heron-three": [{"delay_s": 60, "text": "heron"}],
}

CASE = re.compile(r"\b(doc|page|chart|image|pair|pick)-(chat|task)-(yes|no)")

PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="


def call(n: int, name: str, **arguments: Any) -> dict[str, Any]:
    return {"id": f"call_{n}", "name": name, "arguments": arguments}


def made(kind: str, n: str) -> list[dict[str, Any]]:
    """The turns that make `kind` under the name `n`."""
    end = [{"text": f"That is {n}."}] * 3
    if kind == "page":
        page = f"""<!doctype html><title>{n}</title><link rel="stylesheet" href="{n}.css">
<h1>Packing</h1><ul id="list"></ul><a href="{n}-more.html">More</a><script src="./{n}.js"></script>"""
        files = {
            f"{n}.css": "li { padding: 4px }",
            f"{n}.js": "document.getElementById('list').innerHTML = '<li>Boots</li>'",
            f"{n}-more.html": f'<!doctype html><title>More</title><a href="{n}.html">Back</a>',
            f"{n}.html": page,
        }
        return [{"tool_calls": [call(i, "Write", path=p, content=c)]} for i, (p, c) in enumerate(files.items())] + end
    if kind == "chart":
        svg = '<svg xmlns="http://www.w3.org/2000/svg"/>'
        script = f"open('{n}.svg', 'w').write('{svg}')\n"
        return [
            {"tool_calls": [call(0, "Write", path=f"{n}.py", content=script)]},
            {"tool_calls": [call(1, "Shell", command=f"python3 {n}.py")]},
        ] + end
    if kind in ("image", "pair"):
        names = [n] if kind == "image" else [f"{n}-kite", f"{n}-boat"]
        images = [call(i, "Image", action="create", prompt=f"A picture for {x}") for i, x in enumerate(names)]
        # The picture is in the session's folder: a copy gives it its name.
        folder = '"$HOME/.hoocode"/sessions/*"$(basename "$PWD")"--/*/images'
        copy = "sleep 1; " + "; ".join(f"cp {folder}/img-{i + 1}.png {x}.png" for i, x in enumerate(names))
        # One picture alone is left where the tool saved it: hoomate finds it there.
        copies = [{"tool_calls": [call(9, "Shell", command=copy)]}] if kind == "pair" else []
        return [{"tool_calls": images}, {"text": "The picture is on its way."}] + copies + end
    tips = {"tool_calls": [call(1, "Write", path=f"{n}.md", content="# Tips\n\n- Start early\n")]}
    if kind == "pick":
        question = {
            "question": "Tips for what?",
            "options": [{"label": "Sun", "description": "Hot days"}, {"label": "Rain", "description": "Wet days"}],
        }
        return [{"tool_calls": [call(0, "AskUserQuestion", questions=[question])]}, tips] + end
    return [tips] + end


class Images(BaseHTTPRequestHandler):
    """Answers every image request with one small picture."""

    def log_message(self, *args: Any) -> None:
        pass

    def do_POST(self) -> None:  # noqa: N802
        self.rfile.read(int(self.headers.get("content-length") or 0))
        # As in life, the picture comes after the turn that asked for it.
        time.sleep(3)
        item = {
            "type": "image_generation_call",
            "id": "ig_1",
            "status": "completed",
            "result": PNG,
            "output_format": "png",
            "size": "1024x1024",
        }
        usage = {"input_tokens": 1, "output_tokens": 1, "total_tokens": 2}
        events = [
            {"type": "response.created", "response": {"id": "r", "status": "in_progress"}},
            {"type": "response.output_item.done", "item": item},
            {"type": "response.completed", "response": {"id": "r", "status": "completed", "usage": usage}},
        ]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for e in events:
            self.wfile.write(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n".encode())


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
                for name in HELPERS:
                    if name in text:
                        return name
                if "day bag" in text:
                    return "chat"
                if case := CASE.search(text):
                    if case[0] not in self.routes:
                        self.routes[case[0]] = Route(case[0], made(case[1], case[0]))
                    return case[0]
            return "worker"

    log = sys.argv[3] if len(sys.argv) > 3 else None
    provider = Routed(
        {
            "channel": Route("channel", CHANNEL),
            "chat": Route("chat", CHAT),
            "worker": Route("worker", WORKER),
            **{name: Route(name, turns) for name, turns in HELPERS.items()},
        },
        log_path=log,
        default="worker",
    )
    port = provider.start()
    images = ThreadingHTTPServer(("127.0.0.1", 0), Images)
    threading.Thread(target=images.serve_forever, daemon=True).start()
    Path(sys.argv[2]).write_text(f"{port} {images.server_address[1]}", encoding="utf-8")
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

#!/usr/bin/env python3
"""Usage: android/walk/live.py PAIRING_LINE SHOTS_DIR [STEP…]      (default: every step)

The app against a real host with a real model, as its owner would use it on the first day: pair,
make a channel, ask for things, answer what comes back, and read what was made. It spends model
credit, so CI runs it only with the label e2e:live. A model words things its own way: the steps
look at what the app shows, and leave pictures to read.
"""

from __future__ import annotations

import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from phone import Missing, Phone, run  # noqa: E402

PAIRING = sys.argv[1]


def go(p: Phone, place: str) -> None:
    p.tap(f"{place} in the bar", f"place.{place}")


def home(p: Phone) -> None:
    p.stop()
    p.start()
    p.expect("the bar", "place.Home", wait=30)


def channel(p: Phone, name: str = "Hill walks") -> None:
    home(p)
    go(p, "Channels")
    p.tap(name, f"row.channel.{name}")
    p.expect("its box", "box.field")


def write(p: Phone, words: str) -> None:
    p.tap("the box", "box.field")
    p.type(words)
    p.tap("Send", "box.send")
    p.hide_keyboard()


def until(p: Phone, what: str, tests: dict, wait: float, shots: str = "", answer: bool = True) -> str:
    """Waits for one of these; an approval on the way is given, as its owner would. Names which came."""
    end, last, n = time.time() + wait, "", 0
    while time.time() < end:
        screen = p.screen()
        for name, test in tests.items():
            if p.seen(**test, within=screen):
                return name
        if answer:
            yes = p.seen(says="Approve", exact=True, within=screen)
            if yes:
                n += 1
                p.shot(f"{shots}-asks-{n}")
                p.press(yes[0])
                time.sleep(2)
        if shots:
            now = " | ".join(x.words for i in ("task.live", "thinking", "task.card") for x in p.seen(i, within=screen))
            if now and now != last:
                print(f"        {now[:220]}", flush=True)
                last = now
        time.sleep(2)
    raise Missing(f"{what} did not come in {wait:.0f} s")


def first_start(p: Phone) -> None:
    p.night(False)
    p.fresh()
    p.start(PAIRING)
    p.tap("Connect", "pair.connect")
    p.expect("the bar", "place.Home", wait=30)
    time.sleep(2)
    p.shot("60-first-home")
    for place in ("Chat", "Channels", "Artefacts"):
        go(p, place)
        p.shot(f"60-first-{place.lower()}")


def new_channel(p: Phone) -> None:
    home(p)
    go(p, "Channels")
    # The first channel of all: nobody has to make a group before.
    p.press(p.scroll_to("New channel", "new.channel"))
    p.expect("the form", "new.name")
    p.type("Hill walks")
    p.hide_keyboard()
    p.shot("61-new-channel")
    p.tap("Create", "form.save")
    p.expect("the channel, open", "channel.context", wait=30)
    p.shot("61b-empty-channel")


def chat(p: Phone) -> None:
    home(p)
    go(p, "Chat")
    write(p, "In two lines: what should I check in the weather before a hill walk?")
    p.shot("62-chat-asked")
    time.sleep(6)
    p.shot("62b-chat-thinking")
    p.gone("the thinking", "thinking", wait=120)
    p.shot("62c-chat-answer")


def document(p: Phone) -> None:
    channel(p)
    write(p, "Write a short packing list for a weekend walk in the hills into packing.md, as a checklist with a small table of weights. Work in one task.")
    time.sleep(3)
    p.shot("63-doc-asked")
    until(p, "the task's card", {"card": {"id": "task.card"}}, 120, "63-doc")
    p.shot("63b-doc-working")
    until(p, "what it made", {"made": {"id": "row.artefact.packing.md"}}, 300, "63-doc")
    time.sleep(3)
    p.shot("63c-doc-done")
    p.tap("packing.md", "row.artefact.packing.md")
    p.expect("the document", "document.page", wait=30)
    time.sleep(2)
    p.shot("63d-doc-open")


def page(p: Phone) -> None:
    channel(p)
    write(p, "Make one small web page trip.html for the walk, with a checklist I can tick. One file, no questions. Work in one task.")
    until(p, "the page", {"made": {"id": "row.artefact.trip.html"}}, 400, "64-page")
    p.shot("64-page-done")
    # A result may link to the file: that opens it here too.
    links = [n for card in p.seen("task.open") for n in card.all() if "trip.html" in (n.text, n.hint)]
    print(f"        links to the file in the result: {len(links)}", flush=True)
    if links:
        p.press(links[0])
        p.expect("the page behind the link", "document.page", wait=30)
        p.expect("its name", "bar.place", says="trip.html")
        p.back()
    p.tap("trip.html", "row.artefact.trip.html")
    p.expect("the page", "document.page", wait=30)
    time.sleep(3)
    p.shot("64b-page-open")


def question(p: Phone) -> None:
    channel(p)
    write(p, "Ask me first, with your question tool and two options, whether I'd like tips for rain or for sun. Then write three tips for my choice into tips.md. Work in one task.")
    until(p, "the question", {"asks": {"id": "turn.question"}}, 240, "65-question", answer=False)
    p.shot("65-question-channel")
    home(p)
    p.expect("what waits on Home", "turn.card", wait=30)
    p.shot("65b-question-home")
    parts = ("turn.card", "turn.open", "turn.shut", "turn.question", "turn.more", "turn.details")
    p.press(next(n for n in p.seen("turn.*") if n.id not in parts and n.words))
    time.sleep(2)
    p.shot("65c-question-answered")
    channel(p)
    until(p, "the tips", {"made": {"id": "row.artefact.tips.md"}}, 300, "65-question")
    p.shot("65d-question-done")


def decline(p: Phone) -> None:
    channel(p)
    write(p, "Run the command `touch /tmp/hoomate-walk-note` once. If I say no, stop and say so. Work in one task.")
    until(p, "the approval", {"asks": {"says": "Decline", "exact": True}}, 240, "66-decline", answer=False)
    p.shot("66-decline-asks")
    p.tap("Decline", says="Decline", exact=True)
    time.sleep(8)
    p.shot("66b-declined")


def many(p: Phone) -> None:
    channel(p)
    for words in ("boots", "maps", "food"):
        write(p, f"Write five lines on choosing {words} for hill walks into {words}.md. Work in one task.")
    time.sleep(10)
    p.shot("67-three-channel")
    p.tap("Now", "bar.now")
    p.expect("Now", "now.sheet")
    p.shot("67b-three-now")
    p.back()
    # What waits is answered on Home, one after the other.
    home(p)
    p.shot("67c-three-home")
    for _ in range(8):
        until(p, "the next result", {"new": {"id": "home.seen"}}, 300, "67-three")
        p.tap("Mark all as seen", "home.seen")
        time.sleep(3)
        go(p, "Artefacts")
        made = [w for w in ("boots", "maps", "food") if p.seen(f"row.artefact.{w}.md")]
        p.shot("67d-three-made")
        if len(made) == 3:
            return
        go(p, "Home")
    raise Missing("only " + ", ".join(made) + " of the three files were made")


def helpers(p: Phone) -> None:
    channel(p)
    write(p, "Use a subagent that itself uses a subagent, which uses one more, to find three names for a walking club. Each says one name. Then write them into names.md. Work in one task.")
    # The newest card is the last one; the older ones above it have ended.
    until(p, "the work", {"card": {"says": "0/"}, "helpers": {"says": "helper"}}, 120, "68-helpers")
    for n in range(4):
        time.sleep(8)
        p.shot(f"68-helpers-{n}")
    until(p, "names.md", {"made": {"id": "row.artefact.names.md"}}, 500, "68-helpers")
    p.shot("68z-helpers-done")


def soon(p: Phone) -> None:
    channel(p)
    p.tap("the box", "box.field")
    p.type("In 2 minutes tell me one fact about clouds")
    time.sleep(1)
    p.shot("69-soon-typed")
    p.tap("Send", "box.send")
    p.hide_keyboard()
    p.expect("the schedule in the feed", "feed.schedule")
    p.shot("69b-soon-set")
    time.sleep(150)
    p.shot("69c-soon-ran")
    # The card shows the start of the answer, its page all of it.
    p.press(max(p.seen("task.card"), key=lambda n: n.box[3]))
    p.expect("the whole answer", "task.result")
    p.shot("69d-soon-answer")


def stop(p: Phone) -> None:
    channel(p)
    write(p, "Run the command `sleep 120` and then say done. Work in one task.")
    until(p, "the command", {"asks": {"says": "Approve", "exact": True}, "runs": {"says": "sleep 120"}}, 120, "70-stop", answer=False)
    if p.seen(says="Approve", exact=True):
        p.tap("Approve", says="Approve", exact=True)
    time.sleep(5)
    p.shot("70-stop-running")
    # The newest is the lowest.
    p.press(max(p.seen("task.card"), key=lambda n: n.box[3]))
    p.expect("the task", "task.state")
    p.shot("70b-stop-task")
    p.tap("Stop", says="Stop", exact=True)
    time.sleep(4)
    p.shot("70c-stopped")


def back_home(p: Phone) -> None:
    home(p)
    time.sleep(2)
    p.shot("71-home-after")
    p.drag(0.7, 0.3)
    p.shot("71b-home-after-more")
    p.night(True)
    p.shot("71c-home-after-dark")
    p.night(False)


if __name__ == "__main__":
    phone = Phone(Path(sys.argv[2]))
    steps = [globals()[name] for name in sys.argv[3:]] or [first_start, new_channel, chat, document, page, question, decline, many, helpers, soon, stop, back_home]
    sys.exit(run(phone, steps))

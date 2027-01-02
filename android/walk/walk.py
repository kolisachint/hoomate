#!/usr/bin/env python3
"""Usage: android/walk/walk.py PAIRING_LINE SHOTS_DIR [STEP…]      (default: every step)

A walk through every screen of the installed app against a demo host (scripts/demo-host.sh), on
the phone or emulator that adb reaches: the iPhone walk's steps, as a person takes them. Each step
checks what it relies on and leaves a picture named like the iPhone's.
"""

from __future__ import annotations

import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from phone import Phone, once_more, run  # noqa: E402

PAIRING = sys.argv[1]


def go(p: Phone, place: str) -> None:
    p.tap(f"{place} in the bar", f"place.{place}")


def home(p: Phone, night: bool = False) -> None:
    p.night(night)
    p.stop()
    p.start()
    p.expect("the bar", "place.Home", wait=30)


def write(p: Phone, words: str, send: bool = True) -> None:
    p.tap("the box", "box.field")
    p.type(words)
    if send:
        p.tap("Send", "box.send")


def pairing(p: Phone) -> None:
    p.night(False)
    p.fresh()
    p.start()
    p.expect("the pairing field", "pair.field")
    p.shot("00-pairing-light")
    # A wrong line says what is wrong with it.
    p.tap("the field", "pair.field")
    p.type("hello")
    p.hide_keyboard()
    p.tap("Connect", "pair.connect")
    p.expect("what is wrong", "pair.problem")
    p.shot("00b-pairing-wrong-light")
    # The line as a link: shown first, then used.
    p.start(PAIRING)
    p.tap("Connect", "pair.connect")
    p.expect("the bar", "place.Home", wait=30)


def dark(p: Phone) -> None:
    home(p, night=True)
    p.expect("what waits on Home", "turn.card")
    p.shot("01-home-dark")
    p.tap("the task", "turn.open")
    p.expect("the task's state", "task.state")
    p.shot("02-task-dark")
    p.tap("Back", "bar.back")
    go(p, "Channels")
    p.expect("the Garden plan channel", "row.channel.Garden plan")
    p.shot("03-channels-dark")
    p.tap("Garden plan", "row.channel.Garden plan")
    p.expect("the channel's box", "box.field")
    p.shot("04-channel-dark")
    p.tap("Now", "bar.now")
    p.expect("Now", "now.sheet")
    p.shot("05-now-dark")
    p.back()
    p.gone("Now", "now.sheet")


def asks(p: Phone) -> None:
    home(p)
    p.expect("what waits on Home", "turn.card")
    p.shot("10-home-light")
    p.tap("the task", "turn.open")
    p.expect("the task's state", "task.state")
    p.shot("11-task-asks-light")
    p.tap("Approve", says="Approve", exact=True)
    p.expect("the task's result", "task.result", wait=40)
    p.tap("its steps", "task.steps")
    p.shot("12-task-done-light")
    p.back()
    p.expect("the four places after Back", "place.Home")
    p.shot("13-home-answered-light")


def chat(p: Phone) -> None:
    home(p)
    go(p, "Chat")
    p.expect("a chat", "row.chat.*")
    p.shot("14-chat-light")
    write(p, "Which herbs like shade?")
    p.expect("the words in the new chat", says="Which herbs like shade?")
    p.hide_keyboard()
    p.expect("the chat's context line", "channel.context")
    p.shot("15-chat-open-light")
    p.tap("the context", "channel.context")
    p.expect("Start fresh", "context.fresh")
    p.shot("16-context-light")
    p.tap("Back", "bar.back")
    # A longer chat: the bar and the box make room for older words, and come back at the newest.
    for _ in range(4):
        write(p, "Tell me more about herbs that grow well in a small shady bed. " * 2)
        p.hide_keyboard()
    time.sleep(2)
    p.drag(0.35, 0.7, 700)
    p.gone("the bar while older words are read", "bar.options")
    p.shot("17-chat-older-light")
    p.drag(0.7, 0.2, 250)
    p.drag(0.7, 0.2, 250)
    p.expect("the box at the newest words", "box.field")
    p.expect("the bar at the newest words", "bar.options")
    p.shot("18-chat-newest-light")
    p.tap("the way to Chat", "bar.place")
    p.expect("the chats again", "row.chat.*")


def channels(p: Phone) -> None:
    home(p)
    go(p, "Channels")
    p.expect("the Garden plan channel", "row.channel.Garden plan")
    p.shot("20-channels-light")
    # A row's menu, by holding it.
    p.hold(p.expect("Garden plan", "row.channel.Garden plan"))
    p.expect("its menu", says="Rename")
    p.shot("21-channel-menu-light")
    p.back()
    p.press(p.scroll_to("New channel", "new.channel"))
    p.expect("the new channel's form", "new.name")
    p.type("Side projects")
    p.shot("22-new-channel-light")
    p.tap("Create", "form.save")
    p.expect("the new channel, open", "channel.context", wait=20)
    p.expect("its name in the bar", "bar.place", says="Side projects")
    # A channel: its feed, and words with a time in them become a schedule.
    p.tap("the way to Channels", "bar.place")
    p.tap("Garden plan", "row.channel.Garden plan")
    p.expect("a task in the feed", "task.card")
    p.shot("23-channel-light")
    write(p, "Every weekday at 7 check the weather for the beds", send=False)
    p.expect("the time over the box", "box.when")
    p.shot("24-channel-time-light")
    p.tap("Send", "box.send")
    p.hide_keyboard()
    p.expect("the schedule in the feed", "feed.schedule")
    write(p, "Order tomato seeds from the shop")
    p.hide_keyboard()
    p.expect("the asked line", says="Order tomato seeds from the shop")
    p.shot("25-channel-asked-light")


def scheduled(p: Phone) -> None:
    home(p)
    p.press(p.scroll_to("Scheduled on Home", "home.scheduled"))
    p.expect("the schedule in Scheduled", "schedule.*")
    p.shot("26-scheduled-light")
    p.tap("the schedule", says="Check the weather")
    p.expect("the schedule's form", "schedule.text")
    p.shot("27-schedule-form-light")
    p.tap("Time", "schedule.time")
    p.expect("the clock", says="OK", exact=True)
    p.shot("27b-schedule-clock-light")
    p.tap("OK", says="OK", exact=True)
    p.tap("Cancel", "form.cancel")
    p.gone("the form", "schedule.text")


def document(p: Phone) -> None:
    home(p)
    go(p, "Artefacts")
    p.expect("the planting calendar", "row.artefact.planting-calendar.md")
    p.shot("30-artefacts-light")
    p.tap("the planting calendar", "row.artefact.planting-calendar.md")
    p.expect("the document", says="Planting calendar", wait=20)
    time.sleep(1)
    p.shot("31-document-light")
    p.drag(0.7, 0.3, 900)
    p.gone("the bar while the document is read", "bar.ask")
    p.shot("31b-document-room-light")
    p.drag(0.4, 0.6, 400)
    p.expect("the bar on the way back up", "bar.ask")
    p.tap("Ask", "bar.ask")
    p.expect("the document's box", "box.field")
    p.shot("32-document-ask-light")


@once_more
def page(p: Phone) -> None:
    home(p)
    go(p, "Artefacts")
    p.tap("the table", "row.artefact.seed-costs.csv")
    p.expect("the table's words", says="Tomato", wait=20)
    p.shot("33-table-light")
    p.back()
    p.tap("the page", "row.artefact.bed-plan.html")
    p.expect("the page's own words", says="Bed plan", wait=20)
    # Its script and its style came from the laptop, and it can be pressed.
    p.expect("what the page's script writes", says="Week 1:", wait=20)
    time.sleep(1)
    p.shot("34-page-light")
    # A walk before this one left its count: the page keeps it.
    if not p.seen(says="Not watered yet"):
        p.tap("Clear", says="Clear", exact=True)
        p.tap("OK", says="OK", exact=True)
        p.expect("no count", says="Not watered yet")
    p.tap("the page's button", says="Water the beds", exact=True)
    p.expect("the page's button at work", says="Watered, 1 so far")
    # It can ask, and hears the answer.
    p.tap("Clear", says="Clear", exact=True)
    p.expect("the page's question", says="Start counting again?")
    p.tap("Cancel", says="Cancel")
    p.expect("the count after Cancel", says="Watered, 1 so far")
    p.tap("Clear", says="Clear", exact=True)
    p.tap("OK", says="OK", exact=True)
    p.expect("the count after OK", says="Not watered yet")
    p.tap("the page's button", says="Water the beds", exact=True)
    p.expect("the count from the start", says="Watered, 1 so far")
    # Another page of the folder, and Back.
    p.tap("a link", says="Notes on the beds", exact=True)
    p.expect("the second page", says="The left bed has more sun.", wait=20)
    p.shot("34b-page-second-light")
    p.back()
    p.expect("the first page again", says="Water the beds", wait=20)
    # The outside asks first.
    p.tap("a link outside", says="More on raised beds", exact=True)
    p.expect("the question before the browser opens", says="Open in the browser?")
    p.shot("34c-page-outside-light")
    p.tap("Cancel", says="Cancel", exact=True)
    p.drag(0.7, 0.3, 900)
    p.gone("the bar while the page is read", "bar.options")
    p.shot("34d-page-room-light")
    p.drag(0.35, 0.75, 400)
    p.tap("the page's options", "bar.options")
    p.expect("Save a copy", says="Save a copy")
    p.expect("Share", says="Share")
    p.shot("34e-page-options-light")
    p.tap("Reload", says="Reload")
    p.expect("what the page kept, after Reload", says="Watered, 1 so far", wait=20)
    p.tap("a document it links to", says="The planting calendar", exact=True)
    p.expect("the linked document", says="Planting calendar", wait=20)
    p.shot("34f-page-document-light")
    p.back()
    p.expect("the page again", says="Water the beds", wait=20)


def picture(p: Phone) -> None:
    home(p)
    go(p, "Artefacts")
    p.tap("the picture", "row.artefact.garden.png")
    p.expect("the picture", "document.picture", wait=20)
    time.sleep(1)
    p.tap("the picture", "document.picture")
    p.gone("the bar over the picture", "bar.options")
    p.shot("34g-picture-light")
    p.tap("the picture", "document.picture")
    p.expect("the bar after a second tap", "bar.options")
    p.back()
    p.press(p.scroll_to("the video", "row.artefact.spring-walk.mp4"))
    p.expect("the video", "document.video", wait=30)
    p.shot("34h-video-light")
    p.tap("Play", "video.play")
    p.expect("the play button at the end", "video.play", wait=60)
    p.tap("Share", "bar.share")
    p.gone("the app's bar under the share sheet", "bar.share", wait=30)
    p.shot("34i-share-light")
    p.back()
    p.expect("the video again", "document.video")


def ask(p: Phone) -> None:
    home(p)
    p.tap("Ask or find", "ask.open")
    p.expect("the ask box", "ask.field")
    p.shot("35-ask-empty-light")
    p.type("gard")
    p.expect("Garden plan in the box", "ask.row.*", says="Garden plan")
    p.shot("35b-ask-light")
    p.hide_keyboard()
    p.tap("Garden plan", "ask.row.*", says="Garden plan")
    p.expect("the channel", "bar.place", says="Garden plan")


def settings(p: Phone) -> None:
    home(p)
    p.tap("Settings on Home", "home.settings")
    p.expect("the Agents section", "settings.agents")
    p.shot("40-settings-light")
    for id, sign, name in [
        ("general", "settings.opento", "40b-settings-general"), ("agents", "settings.autostart", "41-settings-agents"),
        ("approvals", "settings.files", "41a-settings-approvals"), ("workstation", "settings.pairagain", "41b-settings-workstation"),
        ("permissions", "settings.needs", "41c-settings-permissions"), ("notifications", "settings.quiet", "41d-settings-notifications"),
        ("appearance", "settings.theme", "41e-settings-appearance"), ("about", "", "41f-settings-about"),
    ]:
        p.press(p.scroll_to(f"the {id} section", f"settings.{id}"))
        if sign:
            p.scroll_to(f"the {id} page", sign)
        p.shot(f"{name}-light")
        p.tap("Back", "bar.back")
    p.press(p.scroll_to("the channels section", "settings.channels"))
    p.expect("Garden plan under Channels", "settings.channel.Garden plan")
    p.shot("42-settings-channels-light")
    p.tap("Garden plan", "settings.channel.Garden plan")
    p.expect("the channel's instructions", "channelsettings.instructions")
    p.shot("43-channel-settings-light")
    # Back goes up one page at a time, and leaves the app only from Home.
    for _ in range(3):
        p.back()
    p.expect("Home", "home.settings")


def away(p: Phone) -> None:
    """The laptop goes away and comes back: what was there stays, and the app says how it stands."""
    home(p)
    host("kill")
    p.expect("that the laptop is away", "offline", wait=70)
    p.shot("50-away-light")
    p.stop()
    p.start()
    go(p, "Channels")
    p.expect("what was there last", "row.channel.Garden plan")
    p.shot("51-away-started-light")
    p.tap("Garden plan", "row.channel.Garden plan")
    write(p, "Are you there?")
    p.expect("why it can't be sent", "notice")
    p.shot("52-away-sent-light")
    p.hide_keyboard()
    host("start")
    p.gone("that the laptop is away", "offline", wait=60)
    p.shot("53-back-light")


def forget(p: Phone) -> None:
    """Pairing with another laptop starts with forgetting this one."""
    home(p)
    p.tap("Settings", "home.settings")
    p.tap("Workstation", "settings.workstation")
    p.press(p.scroll_to("Pair again", "settings.pairagain"))
    p.expect("the question", says="Forget this laptop?")
    p.shot("54-forget-light")
    p.tap("Forget it", says="Forget it", exact=True)
    p.expect("the pairing page", "pair.field")


def host(what: str) -> None:
    """Ends the demo host, or starts it again on the same state (demo.sh names both commands)."""
    subprocess.run(os.environ["HOST_" + what.upper()], shell=True, check=True)


if __name__ == "__main__":
    phone = Phone(Path(sys.argv[2]))
    steps = [globals()[name] for name in sys.argv[3:]]
    sys.exit(run(phone, steps or [pairing, dark, asks, chat, channels, scheduled, document, page, picture, ask, settings, away, forget]))

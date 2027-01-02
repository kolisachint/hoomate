"""A phone driven from outside, as a person uses it: what is on the screen, taps, typing, swipes.

It knows the app only through adb and the accessibility tree (Reader.java), so it walks the same
signed release that people install. Names of things are the iPhone walk's identifiers.
"""

from __future__ import annotations

import functools
import os
import re
import select
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from dataclasses import dataclass, field
from pathlib import Path

APP = "dev.hoomate.app"


@dataclass
class Node:
    id: str
    text: str
    hint: str
    box: tuple[int, int, int, int]
    on: bool
    enabled: bool
    inside: list["Node"] = field(default_factory=list)

    @property
    def words(self) -> str:
        """Everything it says, with what is in it."""
        own = " ".join(w for w in (self.text, self.hint) if w)
        return " ".join([own, *(n.words for n in self.inside)]).strip()

    @property
    def middle(self) -> tuple[int, int]:
        a, b, c, d = self.box
        return (a + c) // 2, (b + d) // 2

    def all(self):
        yield self
        for n in self.inside:
            yield from n.all()


class Missing(AssertionError):
    pass


class Phone:
    def __init__(self, shots: Path, serial: str | None = None):
        self.base = ["adb", *(["-s", serial] if serial else [])]
        self.shots = shots
        shots.mkdir(parents=True, exist_ok=True)
        size = re.search(r"(\d+)x(\d+)", self.sh("wm size").splitlines()[-1])
        self.w, self.h = int(size[1]), int(size[2])
        self.dex = self._make_reader()
        self.reader: subprocess.Popen | None = None

    # ---- adb ----

    def adb(self, *args: str, ok: bool = True) -> bytes:
        done = subprocess.run([*self.base, *args], capture_output=True, timeout=180)
        if ok and done.returncode != 0:
            raise RuntimeError(f"adb {' '.join(args)}: {done.stderr.decode(errors='replace')}")
        return done.stdout

    def sh(self, line: str, ok: bool = True) -> str:
        return self.adb("shell", line, ok=ok).decode(errors="replace").strip()

    # ---- what is on the screen ----

    def screen(self) -> Node:
        raw = ""
        for _ in range(8):
            raw = self._read()
            if raw.startswith("<screen><"):
                top = self._node(ET.fromstring(raw))
                # A slow emulator's own trouble ("System UI isn't responding") is waited out.
                wait = [n for n in top.all() if n.id.endswith("aerr_wait")]
                if not wait:
                    return top
                self.sh("input tap {} {}".format(*wait[0].middle))
            time.sleep(0.5)
        raise RuntimeError(f"the screen can't be read: {raw[-300:]!r}")

    def _read(self) -> str:
        """One reading, by the reader that stays on the phone; a new one starts when it is gone."""
        if self.reader is None or self.reader.poll() is not None:
            jars = ":".join(f"/system/framework/{n}.jar" for n in ("uiautomator", "android.test.runner", "android.test.base"))
            self.reader = subprocess.Popen(
                [*self.base, "shell", "-T", f"CLASSPATH={self.dex}:{jars} exec app_process /system/bin Reader {self.w} {self.h}"],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            )
        try:
            self.reader.stdin.write(b"\n")
            self.reader.stdin.flush()
            line = b""
            while not line.startswith(b"<screen>"):
                if line and line.strip():
                    print(f"        the reader: {line.decode(errors='replace').strip()[:300]}", flush=True)
                if not select.select([self.reader.stdout], [], [], 40)[0]:
                    raise TimeoutError
                line = self.reader.stdout.readline()
                if not line:
                    raise BrokenPipeError
            return line.decode(errors="replace").strip()
        except (BrokenPipeError, TimeoutError) as e:
            self.reader.kill()
            self.reader = None
            return f"the reader ended: {type(e).__name__}"

    def _make_reader(self) -> str:
        """Builds Reader.java with the SDK's own tools and puts it on the phone."""
        sdk = Path(os.environ["ANDROID_HOME"])

        def newest(at: str) -> Path:
            found = list(sdk.glob(at))
            if not found:
                raise RuntimeError(f"the Android SDK has no {at}")
            return max(found, key=lambda f: [int(n) for n in re.findall(r"\d+", f.parent.name)])

        jar = newest("platforms/android-*/android.jar")
        with tempfile.TemporaryDirectory() as out:
            source = Path(__file__).with_name("Reader.java")
            subprocess.run(["javac", "-nowarn", "--release", "11", "-cp", jar, "-d", out, source], check=True)
            made = Path(out) / "reader.jar"
            subprocess.run([newest("build-tools/*/d8"), "--min-api", "26", "--lib", jar, "--output", made, *Path(out).glob("*.class")], check=True)
            self.adb("push", str(made), "/data/local/tmp/walk-reader.jar")
        return "/data/local/tmp/walk-reader.jar"

    def _node(self, x: ET.Element) -> Node:
        box = tuple(int(n) for n in re.findall(r"-?\d+", x.get("bounds", ""))) or (0, 0, self.w, self.h)
        return Node(
            x.get("resource-id", "").removeprefix(f"{APP}:id/"), x.get("text", ""), x.get("content-desc", ""), box,
            "true" in (x.get("checked"), x.get("selected")), x.get("enabled") != "false", [self._node(c) for c in x],
        )

    def seen(self, id: str = "", says: str = "", exact: bool = False, within: Node | None = None) -> list[Node]:
        """What has this id (or an id that starts so, for one that ends in `*`) and says these words."""
        out = []
        for n in (within or self.screen()).all():
            if id.endswith("*"):
                if not n.id.startswith(id[:-1]):
                    continue
            elif id and n.id != id:
                continue
            if says and not (says in (n.text, n.hint) if exact else says.lower() in (n.words if id else f"{n.text} {n.hint}").lower()):
                continue
            if n.box[2] > n.box[0] and n.box[3] > n.box[1]:
                out.append(n)
        return out

    def expect(self, what: str, id: str = "", says: str = "", wait: float = 15, exact: bool = False) -> Node:
        end = time.time() + wait
        while True:
            found = self.seen(id, says, exact)
            if found:
                return found[0]
            if time.time() > end:
                raise Missing(f"{what} is not on the screen ({id or says!r})")
            time.sleep(0.4)

    def gone(self, what: str, id: str = "", says: str = "", wait: float = 15) -> None:
        end = time.time() + wait
        while self.seen(id, says):
            if time.time() > end:
                raise Missing(f"{what} is still on the screen ({id or says!r})")
            time.sleep(0.4)

    def has(self, id: str = "", says: str = "") -> bool:
        return bool(self.seen(id, says))

    # ---- what a person does ----

    def press(self, node: Node) -> None:
        x, y = node.middle
        self.sh(f"input tap {x} {y}")
        time.sleep(0.5)

    def hold(self, node: Node) -> None:
        x, y = node.middle
        self.sh(f"input swipe {x} {y} {x} {y} 900")
        time.sleep(0.5)

    def tap(self, what: str, id: str = "", says: str = "", wait: float = 15, exact: bool = False) -> None:
        node = self.expect(what, id, says, wait, exact)
        # It may still move: a tap goes to where it was a moment ago.
        for _ in range(10):
            again = self.seen(id, says, exact)
            if again and again[0].box == node.box:
                break
            node = again[0] if again else node
        self.press(node)

    def type(self, words: str) -> None:
        for part in re.findall(r".{1,60}", words, re.S):
            safe = re.sub(r"([\\\"'`$&|;<>()*?\[\]{}~#!])", r"\\\1", part).replace(" ", "%s")
            self.sh(f"input text {safe}")
        time.sleep(0.5)

    def keyboard(self) -> bool:
        return "mInputShown=true" in self.sh("dumpsys input_method", ok=False)

    def hide_keyboard(self) -> None:
        if self.keyboard():
            self.back()

    def back(self) -> None:
        self.sh("input keyevent 4")
        time.sleep(0.6)

    def drag(self, at: float, to: float, ms: int = 500) -> None:
        """Moves the finger up or down; both are parts of the screen's height."""
        x = self.w // 2
        self.sh(f"input swipe {x} {int(self.h * at)} {x} {int(self.h * to)} {ms}")
        time.sleep(0.7)

    def scroll_to(self, what: str, id: str = "", says: str = "", tries: int = 8) -> Node:
        for _ in range(tries):
            found = [n for n in self.seen(id, says) if n.middle[1] < self.h * 0.8]
            if found:
                return found[0]
            before = self.seen(id, says)
            self.drag(0.7, 0.35)
            # The end of the page: it stands right over the bar.
            after = self.seen(id, says)
            if after and before and after[0].box == before[0].box and after[0].middle[1] < self.h * 0.88:
                return after[0]
        raise Missing(f"{what} is not further down ({id or says!r})")

    def shot(self, name: str) -> None:
        time.sleep(0.4)
        (self.shots / f"{name}.png").write_bytes(self.adb("exec-out", "screencap -p"))

    def night(self, on: bool) -> None:
        self.sh(f"cmd uimode night {'yes' if on else 'no'}", ok=False)
        time.sleep(0.8)

    # ---- the app ----

    def start(self, link: str | None = None) -> None:
        if link:
            self.sh(f"am start -W -a android.intent.action.VIEW -d '{link}' {APP}")
        else:
            self.sh(f"am start -W -n {APP}/.MainActivity")
        time.sleep(1)

    def stop(self) -> None:
        self.sh(f"am force-stop {APP}")

    def fresh(self) -> None:
        self.sh(f"pm clear {APP}")

    def crashes(self) -> str:
        return self.sh("logcat -d -b crash -v brief", ok=False)


def once_more(step):
    """For a step that reads a web page. About once in ten the web view tells Android nothing of the
    page that it shows, so a failed walk of it is said, and done once more. A fault of the app's own
    fails both."""

    @functools.wraps(step)
    def walked(phone: Phone) -> None:
        try:
            step(phone)
        except Missing as e:
            print(f"again   {step.__name__}: {e}", flush=True)
            phone.shot(f"again-{step.__name__}")
            step(phone)

    return walked


def run(phone: Phone, steps: list) -> int:
    """Runs every step; one that fails leaves a picture and what was on the screen, and the next goes on."""
    failed = []
    for step in steps:
        name = step.__name__
        began = time.time()
        try:
            step(phone)
            print(f"ok      {name} ({time.time() - began:.0f} s)", flush=True)
        except Exception as e:  # noqa: BLE001 the report names it
            failed.append(name)
            print(f"FAILED  {name}: {e}", flush=True)
            try:
                phone.shot(f"failed-{name}")
                for n in phone.screen().all():
                    if n.id or n.text or n.hint:
                        print(f"        {n.box} id={n.id!r} {n.text or n.hint!r}")
            except Exception as again:  # noqa: BLE001
                print(f"        and no picture of it: {again}")
    crash = phone.crashes()
    if APP in crash:
        failed.append("no crash")
        print(crash[-6000:])
    print(f"{len(steps) - len([f for f in failed if f != 'no crash'])} of {len(steps)} passed", flush=True)
    sys.stdout.flush()
    return 1 if failed else 0

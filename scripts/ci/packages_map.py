#!/usr/bin/env python3
"""Regenerate the crate table in docs/maps/packages.md (as hoocode's scripts/maps/packages.py).

Usage:
    python3 scripts/ci/packages_map.py           # rewrite the generated part
    python3 scripts/ci/packages_map.py --check   # exit 1 with a diff if the page is stale

Only the lines between the BEGIN and END markers are written; the prose around them is
hand-written. Columns: the crate, its Cargo.toml `description`, and the workspace crates
with a normal (not dev) dependency on it. Needs only Python 3 and cargo.
"""

import argparse
import difflib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PAGE = ROOT / "docs" / "maps" / "packages.md"
BEGIN = "<!-- BEGIN generated: packages -->"
END = "<!-- END generated -->"


def table() -> list[str]:
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=ROOT
        )
    )
    packages = sorted(meta["packages"], key=lambda p: p["name"])
    names = {p["name"] for p in packages}
    used_by = {n: [] for n in names}
    for p in packages:
        for d in p["dependencies"]:
            if d["name"] in names and d.get("kind") is None:
                used_by[d["name"]].append(p["name"])
    rows = ["| Crate | Does | Used by |", "|---|---|---|"]
    for p in packages:
        users = ", ".join(f"`{u}`" for u in sorted(used_by[p["name"]])) or "—"
        desc = (p.get("description") or "").replace("|", "\\|")
        rows.append(f"| `{p['name']}` | {desc} | {users} |")
    return rows


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    text = PAGE.read_text()
    try:
        head, rest = text.split(BEGIN + "\n", 1)
        _, tail = rest.split(END, 1)
    except ValueError:
        print(f"{PAGE}: the {BEGIN} / {END} markers are missing", file=sys.stderr)
        return 1
    new = head + BEGIN + "\n" + "\n".join(table()) + "\n" + END + tail
    if new == text:
        return 0
    if args.check:
        sys.stdout.writelines(
            difflib.unified_diff(
                text.splitlines(True), new.splitlines(True), "packages.md", "generated"
            )
        )
        print("\ndocs/maps/packages.md is stale: run python3 scripts/ci/packages_map.py")
        return 1
    PAGE.write_text(new)
    return 0


if __name__ == "__main__":
    sys.exit(main())

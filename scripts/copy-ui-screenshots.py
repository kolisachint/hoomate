#!/usr/bin/env python3
"""Copy the named screenshots out of an `xcresulttool export attachments` folder.

Usage: copy-ui-screenshots.py <export-dir> <out-dir>

Xcode writes one file per attachment plus manifest.json. Each attachment's name is the one the UI walk
gave it (suggestedHumanReadableName); the `_<n>_<UUID>` suffix Xcode adds is dropped. Only image
attachments are copied (.png, .jpg, .jpeg, .heic): the test runner also attaches text such as debug
descriptions, whose names are not valid as CI artifact paths. Output names keep only [A-Za-z0-9._-]
(anything else becomes '-'), and a name already taken gets a -2, -3, ... suffix.

Used by ios/HoomateUITests/export-screenshots.sh and the CI `apple` job (ci.yml). Copied from Inkuno (MIT, same author).
"""
import json
import os
import re
import shutil
import sys

IMAGE_EXTENSIONS = (".png", ".jpg", ".jpeg", ".heic")


def safe_name(name):
    """The name with every character outside [A-Za-z0-9._-] replaced by '-'."""
    cleaned = re.sub(r"[^A-Za-z0-9._-]", "-", name)
    return cleaned or "attachment"


def unique_name(name, taken):
    """`name`, or `name` with a -2, -3, ... suffix before the extension, not in `taken`."""
    stem, ext = os.path.splitext(name)
    candidate = name
    number = 2
    while candidate in taken:
        candidate = f"{stem}-{number}{ext}"
        number += 1
    return candidate


def main(src, dst):
    os.makedirs(dst, exist_ok=True)
    with open(os.path.join(src, "manifest.json")) as handle:
        manifest = json.load(handle)

    taken = set(os.listdir(dst))
    count = 0
    for test in manifest:
        for attachment in test.get("attachments", []):
            exported = attachment.get("exportedFileName")
            suggested = attachment.get("suggestedHumanReadableName", "")
            if not exported or not suggested:
                continue
            _, ext = os.path.splitext(exported)
            if ext.lower() not in IMAGE_EXTENSIONS:
                continue
            name = re.sub(r"_\d+_[0-9A-Fa-f-]{36}(?=\.[A-Za-z]+$)", "", suggested)
            if not name.lower().endswith(ext.lower()):
                name += ext
            name = unique_name(safe_name(name), taken)
            taken.add(name)
            shutil.copyfile(os.path.join(src, exported), os.path.join(dst, name))
            count += 1
            print(name)
    print(f"{count} screenshots in {dst}")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])

#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["resvg_py", "pillow", "fonttools", "svglib", "reportlab"]
# ///
"""Builds every hoomate icon and logo file from the shapes in this script.

    uv run assets/brand/build.py             # all files, and the iPhone app's icon set
    FONT=path/to/Inter-Bold.otf uv run ...   # the wordmark's font (OFL; outlines only)

Change a colour or a shape here and run it again; never edit a built file. Without the font the
wordmark files are left as they are. `Hoomate.icns` needs macOS (`iconutil`).
"""
import io
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

import resvg_py
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from PIL import Image
from reportlab import rl_config
from reportlab.graphics import renderPDF
from svglib.svglib import svg2rlg

rl_config.invariant = 1  # no dates in the PDFs: the same shapes build the same files

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
IOS = ROOT / "ios/Hoomate/Assets.xcassets/AppIcon.appiconset"
IOS_TILE = ROOT / "ios/Hoomate/Assets.xcassets/BrandTile.imageset"
FONT = Path(os.environ.get("FONT", ROOT / "ios/Vendor/Fonts/Inter-Bold.otf"))
APP_ID = "dev.hoomate.Hoomate"

# The app theme's colours (crates/hoomate-desktop/src/theme.rs), and the brand amber.
INDIGO, NIGHT, LILAC = "#4B45C0", "#15132E", "#A5A0F5"
PAPER, INK, AMBER = "#FDFCFA", "#1C1D20", "#F59E0B"

# The mark on a 1024 grid: a lowercase h that is an owl. Its box is 212..812 by 150..874.
BODY = (
    "M212 236a86 86 0 0 1 172 0V366C388 342 396 322 408 306A20 20 0 0 1 434 298"
    "C462 308 484 326 502 344C540 337 588 337 632 350C652 330 676 312 704 301"
    "A20 20 0 0 1 730 311C738 340 738 372 732 408C784 464 812 540 812 628V812"
    "a62 62 0 0 1-62 62H692a62 62 0 0 1-62-62V806a118 104 0 0 0-236 0V812"
    "a62 62 0 0 1-62 62H274a62 62 0 0 1-62-62Z"
)
BEAK = "M490 634h64a13 13 0 0 1 10 21l-32 42a13 13 0 0 1-20 0l-32-42a13 13 0 0 1 10-21Z"
EYES, EYE_Y, EYE_R = (416, 628), 532, 98

# The mark for 16 and 32 px, on the 16 px grid: no ears, no light in the eyes.
SMALL_BODY = "M3 3.5a1.5 1.5 0 0 1 3 0V5h3.5A3.5 3.5 0 0 1 13 8.5V13a1 1 0 0 1-1 1h-2v-2a1 1 0 0 0-1-1H7a1 1 0 0 0-1 1v2H4a1 1 0 0 1-1-1Z"
SMALL_EYES = '<rect x="4" y="6" width="3" height="3" rx="1.4" fill="{0}"/><rect x="9" y="6" width="3" height="3" rx="1.4" fill="{0}"/>'
SMALL_BEAK = '<rect x="7" y="9" width="2" height="1.4" rx=".3" fill="{}"/>'


def circle(x, y, r):
    return f"M{x - r} {y}a{r} {r} 0 1 0 {2 * r} 0a{r} {r} 0 1 0 {-2 * r} 0Z"


def mark(body, eye, beak):
    """The mark in colours."""
    eyes = "".join(circle(x, EYE_Y, EYE_R) for x in EYES)
    lights = "".join(circle(x + 30, EYE_Y - 34, 25) for x in EYES)
    return (
        f'<path d="{BODY}" fill="{body}"/><path d="{eyes}" fill="{eye}"/>'
        f'<path d="{lights}" fill="{body}"/><path d="{BEAK}" fill="{beak}"/>'
    )


def mono(color):
    """The mark in one colour: the eyes and the beak are holes."""
    holes = "".join(circle(x, EYE_Y, EYE_R) + circle(x + 30, EYE_Y - 34, 25) for x in EYES)
    return f'<path fill-rule="evenodd" d="{BODY}{holes}{BEAK}" fill="{color}"/>'


def small(body, eye, beak):
    return f'<path d="{SMALL_BODY}" fill="{body}"/>' + SMALL_EYES.format(eye) + SMALL_BEAK.format(beak)


def scaled(inner, k):
    """`inner` scaled around the middle of the 1024 grid."""
    move = 512 * (1 - k)
    return f'<g transform="translate({move:g} {move:g}) scale({k:g})">{inner}</g>'


def svg(inner, box="0 0 1024 1024"):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}">{inner}</svg>\n'


def square(bg, inner, radius=0, inset=0):
    size = 1024 - 2 * inset
    return svg(f'<rect x="{inset}" y="{inset}" width="{size}" height="{size}" rx="{radius}" fill="{bg}"/>' + inner)


def small_square(bg, inner, radius):
    return svg(f'<rect width="16" height="16" rx="{radius}" fill="{bg}"/>' + inner, "0 0 16 16")


def render(source, width, height=None):
    data = resvg_py.svg_to_bytes(svg_string=source, width=width, height=height or width)
    return Image.open(io.BytesIO(bytes(data))).convert("RGBA")


def write(path, text):
    path = HERE / path
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)


def save(image, path, **options):
    path = path if isinstance(path, Path) else HERE / path
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.suffix == ".png":
        options.setdefault("optimize", True)
    image.save(path, **options)


def pdf(source, path):
    with tempfile.NamedTemporaryFile("w", suffix=".svg") as file:
        file.write(source)
        file.flush()
        path = HERE / path
        path.parent.mkdir(parents=True, exist_ok=True)
        renderPDF.drawToFile(svg2rlg(file.name), str(path), "hoomate")


def word():
    """"hoomate" in Inter Bold as one path: its data, and its width at 1000 units per em."""
    font = TTFont(FONT)
    glyphs, cmap, k = font.getGlyphSet(), font.getBestCmap(), 1000 / font["head"].unitsPerEm
    pen, x = SVGPathPen(glyphs, lambda n: f"{n:.1f}".rstrip("0").rstrip(".")), 0
    for char in "hoomate":
        glyph = glyphs[cmap[ord(char)]]
        glyph.draw(TransformPen(pen, (k, 0, 0, -k, x, 0)))
        x += glyph.width * k - 22
    return pen.getCommands(), x + 22


# Icon name: background, body, eyes, beak.
ICONS = {
    "indigo": (INDIGO, PAPER, INDIGO, AMBER),
    "night": (NIGHT, PAPER, NIGHT, AMBER),
    "paper": (PAPER, INDIGO, PAPER, AMBER),
    "lilac": (LILAC, NIGHT, LILAC, AMBER),
    "amber": (AMBER, NIGHT, AMBER, PAPER),
    "black": ("#000000", "#FFFFFF", "#000000", "#000000"),
    "white": ("#FFFFFF", "#000000", "#FFFFFF", "#FFFFFF"),
}
# Mark name: the drawing, and the colour of the word beside it.
MARKS = {
    "color": (mark(INDIGO, PAPER, AMBER), INK),
    "on-dark": (mark(PAPER, NIGHT, AMBER), PAPER),
    "black": (mono("#000000"), "#000000"),
    "white": (mono("#FFFFFF"), "#FFFFFF"),
}


def icons():
    for name, (bg, *colors) in ICONS.items():
        full = square(bg, mark(*colors))
        write(f"icon/svg/icon-{name}.svg", full)
        save(render(full, 1024), f"icon/png/icon-{name}-1024.png")
        save(render(square(bg, mark(*colors), 230), 512), f"icon/png/icon-{name}-rounded-512.png")
    full = square(INDIGO, mark(*ICONS["indigo"][1:]))
    for size in (48, 64, 96, 128, 180, 192, 256, 512):
        save(render(full, size), f"icon/png/icon-indigo-{size}.png")
    for size in (16, 32):
        save(render(tiny(0), size), f"icon/png/icon-indigo-{size}.png")
    save(render(full, 1024).convert("RGB"), "icon/icon-indigo-1024.jpg", quality=92)
    save(render(full, 1024), "icon/icon-indigo-1024.webp", lossless=True)
    pdf(full, "icon/icon-indigo.pdf")


def tiny(radius=3.5):
    return small_square(INDIGO, small(PAPER, INDIGO, AMBER), radius)


def logos():
    crop = "212 150 600 724"
    for name, (drawing, _) in MARKS.items():
        source = svg(drawing, crop)
        write(f"logo/svg/mark-{name}.svg", source)
        save(render(source, 848, 1024), f"logo/png/mark-{name}.png")
        pdf(source, f"logo/pdf/mark-{name}.pdf")
    if not FONT.exists():
        print(f"no font at {FONT}: the wordmark files are left as they are")
        return
    path, width = word()
    for name, (drawing, ink) in MARKS.items():
        # The legs of the mark and the word stand on one line, and the h's are one height.
        words = f'<path transform="translate(760 724)" d="{path}" fill="{ink}"/>'
        source = svg(f'<g transform="translate(-212 -150)">{drawing}</g>{words}', f"0 0 {760 + width:.0f} 740")
        write(f"logo/svg/logo-{name}.svg", source)
        save(render(source, 1600, round(1600 * 740 / (760 + width))), f"logo/png/logo-{name}.png")
        pdf(source, f"logo/pdf/logo-{name}.pdf")
    k = 0.15
    card = (
        f'<rect width="1200" height="630" fill="{INDIGO}"/>'
        f'<g transform="translate({600 - (760 + width) * k / 2:.1f} {315 - 724 * k / 2:.1f}) scale({k})">'
        f'<g transform="translate(-212 -150)">{mark(PAPER, INDIGO, AMBER)}</g>'
        f'<path transform="translate(760 724)" d="{path}" fill="{PAPER}"/></g>'
    )
    save(render(svg(card, "0 0 1200 630"), 1200, 630).convert("RGB"), "web/og-image.png")


def web():
    full = square(INDIGO, mark(*ICONS["indigo"][1:]))
    write("web/favicon.svg", tile())
    ico("web/favicon.ico", (16, 32, 48))
    save(render(full, 180).convert("RGB"), "web/apple-touch-icon.png")
    for size in (192, 512):
        save(render(square(INDIGO, mark(PAPER, INDIGO, AMBER), 224), size), f"web/icon-{size}.png")
        # Maskable: everything that matters is inside the middle 80% circle.
        inner = scaled(mark(PAPER, INDIGO, AMBER), 0.82)
        save(render(square(INDIGO, inner), size), f"web/icon-maskable-{size}.png")
    manifest = {
        "name": "hoomate",
        "short_name": "hoomate",
        "theme_color": INDIGO,
        "background_color": PAPER,
        "icons": [
            {"src": f"{stem}-{size}.png", "sizes": f"{size}x{size}", "type": "image/png", "purpose": purpose}
            for stem, purpose in (("icon", "any"), ("icon-maskable", "maskable"))
            for size in (192, 512)
        ],
    }
    write("web/site.webmanifest", json.dumps(manifest, indent=2) + "\n")


def tile():
    """The mark on a round-cornered square: the favicon, and the pairing screen of both apps."""
    return square(INDIGO, scaled(mark(PAPER, INDIGO, AMBER), 1.12), 224)


def ico(path, sizes):
    big = tile()
    images = [render(tiny() if size <= 32 else big, size) for size in sizes]
    save(images[-1], path, format="ICO", sizes=[(s, s) for s in sizes], append_images=images[:-1])


def macos():
    # Apple's grid: an 824 px tile with round corners in a 1024 px clear square.
    big = square(INDIGO, scaled(mark(PAPER, INDIGO, AMBER), 0.805), 185, 100)
    save(render(big, 1024), "macos/icon-1024.png")
    for name, px in (("", 18), ("@2x", 36)):
        image = Image.new("RGBA", (px, px))
        glyph = render(svg(mono("#000000"), "212 150 600 724"), round(px * 0.74), round(px * 0.89))
        image.paste(glyph, ((px - glyph.width) // 2, (px - glyph.height) // 2))
        save(image, f"macos/menubarTemplate{name}.png")
    if not shutil.which("iconutil"):
        print("no iconutil: Hoomate.icns is left as it is")
        return
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp) / "Hoomate.iconset"
        folder.mkdir()
        for size in (16, 32, 128, 256, 512):
            for scale, suffix in ((1, ""), (2, "@2x")):
                px = size * scale
                save(render(tiny() if px <= 32 else big, px), folder / f"icon_{size}x{size}{suffix}.png")
        subprocess.run(["iconutil", "-c", "icns", folder, "-o", HERE / "macos/Hoomate.icns"], check=True)


def ios():
    looks = {
        "Icon-1024.png": square(INDIGO, mark(PAPER, INDIGO, AMBER)),
        "Icon-1024-dark.png": square(NIGHT, mark(PAPER, NIGHT, AMBER)),
        "Icon-1024-tinted.png": square("#000000", mark("#FFFFFF", "#000000", "#8A8A8A")),
    }
    images = []
    for name, source in looks.items():
        image = render(source, 1024).convert("L" if "tinted" in name else "RGB")
        save(image, IOS / name)
        entry = {"filename": name, "idiom": "universal", "platform": "ios", "size": "1024x1024"}
        for look in ("dark", "tinted"):
            if look in name:
                entry = {"appearances": [{"appearance": "luminosity", "value": look}], **entry}
        images.append(entry)
    contents = {"images": images, "info": {"author": "xcode", "version": 1}}
    (IOS / "Contents.json").write_text(json.dumps(contents, indent=2) + "\n")
    IOS_TILE.mkdir(parents=True, exist_ok=True)
    (IOS_TILE / "tile.svg").write_text(tile())
    contents = {
        "images": [{"filename": "tile.svg", "idiom": "universal"}],
        "info": {"author": "xcode", "version": 1},
        "properties": {"preserves-vector-representation": True},
    }
    (IOS_TILE / "Contents.json").write_text(json.dumps(contents, indent=2) + "\n")


def linux():
    rounded = square(INDIGO, mark(PAPER, INDIGO, AMBER), 224)
    apps = "linux/icons/hicolor"
    write(f"{apps}/scalable/apps/{APP_ID}.svg", rounded)
    for size in (16, 32, 48, 64, 128, 256, 512):
        save(render(tiny() if size <= 32 else rounded, size), f"{apps}/{size}x{size}/apps/{APP_ID}.png")
    write(
        f"linux/{APP_ID}.desktop",
        "[Desktop Entry]\nType=Application\nName=hoomate\n"
        "Comment=One person and a swarm of agents, on your own laptop\n"
        f"Exec=hoomate-desktop\nIcon={APP_ID}\nStartupWMClass={APP_ID}\n"
        "Categories=Utility;Development;\nTerminal=false\n",
    )


def android():
    # Adaptive icon: 108 dp layers, of which the middle 66 dp always shows.
    front = svg(scaled(mark(PAPER, INDIGO, AMBER), 0.7))
    one = svg(scaled(mono("#FFFFFF"), 0.7))
    full = square(INDIGO, mark(PAPER, INDIGO, AMBER), 224)
    for density, k in (("mdpi", 1), ("hdpi", 1.5), ("xhdpi", 2), ("xxhdpi", 3), ("xxxhdpi", 4)):
        folder = f"android/res/mipmap-{density}"
        save(render(full, int(48 * k)), f"{folder}/ic_launcher.png")
        save(render(front, int(108 * k)), f"{folder}/ic_launcher_foreground.png")
        save(render(one, int(108 * k)), f"{folder}/ic_launcher_monochrome.png")
    head = '<?xml version="1.0" encoding="utf-8"?>\n'
    write(
        "android/res/mipmap-anydpi-v26/ic_launcher.xml",
        head + '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
        '    <background android:drawable="@color/ic_launcher_background" />\n'
        '    <foreground android:drawable="@mipmap/ic_launcher_foreground" />\n'
        '    <monochrome android:drawable="@mipmap/ic_launcher_monochrome" />\n</adaptive-icon>\n',
    )
    write(
        "android/res/values/ic_launcher_background.xml",
        head + f'<resources>\n    <color name="ic_launcher_background">{INDIGO}</color>\n</resources>\n',
    )
    save(render(square(INDIGO, mark(PAPER, INDIGO, AMBER)), 512).convert("RGB"), "android/play-store-512.png")


if __name__ == "__main__":
    icons()
    logos()
    web()
    macos()
    ios()
    linux()
    android()
    ico("windows/hoomate.ico", (16, 32, 48, 64, 128, 256))

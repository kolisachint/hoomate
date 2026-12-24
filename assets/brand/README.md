# hoomate brand

The mark is a lowercase **h** that is also an owl: two round eyes for the "oo" in hoo, and an amber
beak. The tall stem also reads as a raised hand, or the aerial of a walkie-talkie. Both fit: an
agent raises its hand when it needs you, and you answer.

`build.py` holds the shapes and builds every file here, and the iPhone app's icon set:

```bash
uv run assets/brand/build.py
```

Change it there, never in a built file. The wordmark needs Inter Bold: run
`scripts/fetch-inkuno-package.sh` first, or set `FONT`. `Hoomate.icns` needs macOS.

| For | Use |
|---|---|
| Mac app, menu bar | `macos/Hoomate.icns`, `macos/menubarTemplate.png` and `@2x` |
| iPhone and iPad | `ios/Hoomate/Assets.xcassets/AppIcon.appiconset` (light, dark, tinted) |
| Pairing screens | `web/favicon.svg` (desktop), `BrandTile` in the iPhone app's assets |
| Linux | `linux/dev.hoomate.Hoomate.desktop`, `linux/icons/hicolor/` |
| Windows | `windows/hoomate.ico` (16 to 256) |
| Android | `android/res/` (adaptive and themed), `android/play-store-512.png` |
| Web | `web/`: favicon, touch icon, PWA icons and manifest, `og-image.png` |
| Square icon in 7 colours | `icon/`: SVG and PNG; indigo also as PDF, WebP and JPG |
| Mark, and mark with the name | `logo/`: SVG, PNG and PDF, in color, on-dark, black and white |

| Colour | Hex | |
|---|---|---|
| Indigo | `#4B45C0` | the main colour, and the app's accent |
| Night | `#15132E` | dark backgrounds |
| Lilac | `#A5A0F5` | the accent in dark mode |
| Paper | `#FDFCFA` | light backgrounds, the owl on indigo |
| Ink | `#1C1D20` | the name on light backgrounds |
| Amber | `#F59E0B` | the beak only; in the app it means "needs you" |

- At 16 and 32 px the icon is a simpler drawing on the pixel grid (no ears). Use those files; don't
  scale the big one down.
- Keep clear space of one eye around the mark.
- Don't recolour the parts, tilt it, or put the color logo on a dark background (use `on-dark`).

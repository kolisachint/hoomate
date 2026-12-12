# hoomate

One person and a swarm of agents, on your own laptop.

You ask in a channel. A task starts for it, and a hoocode worker does the work in the channel's
folder. When a task needs you (a command to approve, a question, finished work to look over) it
turns amber and waits, with answer buttons, on your Mac, your Linux machine and your iPhone.

![The desktop app](docs/screenshots/desktop-1440-light.png)

## How it fits together

- **The host** (`hoomate host`) runs on the laptop that stays on. It keeps the workspace in
  `~/.hoomate`, runs one coordinator per channel and one hoocode session per task
  (`hoocode app-server`), and serves the apps over one small JSON protocol.
- **The apps** connect to it: the desktop app for macOS and Linux (GPUI), and the iPhone app
  (SwiftUI). Both run the same Rust core (`hoomate-client`, `hoomate-core`) for the connection,
  the workspace and the tree; the iPhone gets it through `hoomate-ffi` (UniFFI).
- **The tree**: workstation > group > channel > task. Groups only group. You live in channels.
  A task is its hoocode session stripped to text; the session itself stays hidden, and the task
  shows the command that opens it in the hoocode TUI.

The design, the decisions and what is deferred: [docs/design/README.md](docs/design/README.md).
Where the code is: [docs/maps/packages.md](docs/maps/packages.md).

## Set up

Build (Rust 1.98, from `rust-toolchain.toml`; on Linux the desktop app needs the Wayland, X11,
fontconfig and xkbcommon headers, see `LINUX_DEPS` in `.github/workflows/ci.yml`):

```bash
cargo build --release --bin hoomate --bin hoomate-desktop
```

On the laptop that stays on, with [hoocode](https://github.com/kolisachint/hoocode) installed:

```bash
hoomate host                                  # keep it running; `hoomate service` prints a launchd or systemd unit
hoomate channel add "Family/Konkan trip"      # a channel under a group (made when missing)
hoomate ask --channel "Konkan trip" "Plan a 4-day trip in March"
hoomate tree                                  # or `hoomate watch`
```

The desktop app on the same laptop finds the host by itself. For another device, run
`hoomate pair` and paste the line it prints (`hoomate://host:7466?token=…`) into the app. The
host listens on loopback by default: to reach it from the phone, set `"listen"` in
`~/.hoomate/config.json` to the laptop's Tailscale address. `hoomate pair --rotate` makes a new
token; devices paired with the old one are refused.

Try it without hoocode: `hoomate host --demo` runs a scripted worker, and
`scripts/demo-host.sh` starts one with channels and asks already in it.

Phone alerts are opt-in: add `"ntfy": {"server": "https://ntfy.sh", "topic": "<long random>"}`
to `config.json` and subscribe to the topic in the ntfy app.

### The desktop app

`hoomate-desktop` (or `hoomate-desktop --pair LINE`). Keys (Cmd on macOS, Ctrl on Linux):

| Key | Does |
|---|---|
| Up / Down, j / k, Home / End | move in the tree |
| Left / Right, h / l, Space | fold and unfold |
| Enter | open the channel or task |
| Cmd J | All / Needs you |
| Cmd \\ | hide the sidebar |
| Cmd ] | hide the channel, so the task takes the width |
| Cmd 1 | back to the tree |
| Cmd N | ask in the channel |
| Cmd R | reply to the task |
| Cmd W | close the task |

### The iPhone app

On a Mac with Xcode and [XcodeGen](https://github.com/yonaskolb/XcodeGen):

```bash
scripts/build-ios-core.sh          # the Rust core as an xcframework, and its Swift bindings
cd ios && xcodegen generate && open Hoomate.xcodeproj
```

Device builds need your team in `ios/Local.xcconfig` (see `Local.xcconfig.example`).
`ios/HoomateUITests/export-screenshots.sh` walks every screen against a demo host and saves
screenshots.

## Develop

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run -p <crates you touched>       # CI runs the whole workspace
```

The CI, PR and release process is hoocode's: see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT. `crates/hoomate-desktop/src/{line,field}.rs`, the UniFFI bindings generator and the iOS
build scripts are adapted from [Inkuno](https://github.com/kolisachint/inkuno) (MIT, same author).

<img src="assets/brand/web/icon-192.png" width="72" alt="">

# hoomate

One person and a swarm of agents, on your own laptop.

You ask in a channel. A task starts for it, and a hoocode worker does the work in the channel's
folder. When a task needs you (a command to approve, a question) it waits on Home with its answer
buttons, on your Mac, your Linux machine and your phone. What it makes is an artefact: a document,
a table, a page or a picture that opens at full size.

![Home on the desktop](docs/screenshots/desktop-home.png)

Every app has the same places in the same order:

- **Home**: what waits for you, what is new, what works now, and what runs next.
- **Chat**: ask anything, and get an answer or an artefact. No channel needed.
- **Channels**: the parts of your life or work, each with its folder, its tasks and its memory.
- **Artefacts**: everything your agents made and you added.

Write a time in a channel ("every weekday at 7, make a tech digest") and it runs by itself.
Start fresh clears what an agent remembers in one tap; pinned things stay, and a checkpoint takes
you back.

## How it fits together

- **The host** (`hoomate host`) runs on the laptop that stays on. It keeps the workspace in
  `~/.hoomate`, keeps one hoocode session (`hoocode app-server`) per channel for its
  coordinator and one per task, reopens them after a restart, and serves the apps over one small
  JSON protocol. How messages map to sessions: [docs/sessions.md](docs/sessions.md).
- **The apps** connect to it: the desktop app for macOS and Linux (GPUI), the iPhone app
  (SwiftUI) and the Android app (Compose). All run the same Rust core (`hoomate-client`,
  `hoomate-core`) for the connection, the workspace and what every page says; the phones get it
  through `hoomate-ffi` (UniFFI).
- **The shape**: group > channel > task, and chats beside them. Groups only group. A task is its
  hoocode session stripped to text; the session stays hidden, and a task's options copy the command
  that opens it in the hoocode TUI.

The design, the decisions and what is deferred: [docs/design/README.md](docs/design/README.md).
Where the code is: [docs/maps/packages.md](docs/maps/packages.md).

## Download

Each release on the [Releases page](https://github.com/kolisachint/hoomate/releases) has:

| File | For |
|---|---|
| `Hoomate-macos-arm64.zip` | Mac (Apple silicon): `Hoomate.app`, with the `hoomate` CLI inside |
| `Hoomate-ios-unsigned.ipa` | iPhone, signed by you on the way in (see below) |
| `Hoomate-android.apk` | Android 8 or newer, on a phone with an arm64 processor |
| `hoomate-<target>.tar.gz` | the CLI and the desktop app for Linux (x86_64, arm64) and macOS |
| `SHA256SUMS` | checksums for all of them |

**Mac.** Unzip, move `Hoomate.app` to Applications. The app is signed ad hoc, not notarized, so
macOS blocks the first open: right-click it and choose Open, or run
`xattr -dr com.apple.quarantine /Applications/Hoomate.app`. The CLI is at
`/Applications/Hoomate.app/Contents/MacOS/hoomate`; link it into your PATH to use it in a terminal.

**Linux.** Unpack, put `hoomate` and `hoomate-desktop` in your PATH, and copy the archive's `share/`
into `~/.local/share` to have hoomate and its icon in your launcher.

**iPhone.** Apple only installs apps signed for your device. Two ways, both with your own Apple ID:

1. Sign the `.ipa` with a sideloading tool such as Sideloadly or AltStore on your Mac. A free
   Apple ID gives a signature that lasts 7 days; sign again to renew it.
2. Build from Xcode on your Mac (see "The iPhone app" below) with your team selected. A free
   Apple ID also lasts 7 days here.

**Android.** Open `Hoomate-android.apk` on the phone and press Install. The first time, Android asks
whether your browser or file app may install apps: allow it for that app. The app is not
in the Play Store. The first version has to be uninstalled once before you install the next, and then
paired again; from then on an update installs over the old one and keeps the pairing.

TestFlight and the App Store need a paid Apple developer account and are not set up yet.

## Set up

Build (Rust 1.100, from `rust-toolchain.toml`; on Linux the desktop app needs the Wayland, X11,
fontconfig and xkbcommon headers, see `LINUX_DEPS` in `.github/workflows/ci.yml`):

```bash
cargo build --release --bin hoomate --bin hoomate-desktop
```

On the laptop that stays on, with [hoocode](https://github.com/kolisachint/hoocode) 1.0.12 or newer
installed, open the desktop app and press **Run it on this Mac** (or **this computer**). hoomate then runs
in the background: it comes back after a restart, a crash and an update, and closing the window leaves
it running. The app starts it again when it is down, and says why when it can't. Without the app,
`hoomate service start` does the same, `hoomate service` says how it stands, and `hoomate service
remove` ends it. A Mac that is paired with another machine starts no host of its own.

**What it asks for.** Nothing at launch. Settings › Permissions lists what your system still has to allow,
each with one button:

| System | |
|---|---|
| Mac | the switch under App Background Activity, notifications, and a folder in Desktop, Documents, Downloads, iCloud Drive or another disk once a channel works there |
| Linux | staying after you sign out, notifications, and a folder that the system refuses |
| Android | nothing |
| iPhone | Local Network, only when it is paired over the same Wi-Fi. It says what the Mac needs; only the Mac can allow it |

A task that needs a folder which isn't allowed waits, says so, and goes on by itself once it is. The
downloads are signed ad hoc, so after an update macOS may ask for the folders once more.

In a terminal:

```bash
hoomate channel add "Personal/Garden plan"    # a channel under a group (made when missing)
hoomate ask --channel "Garden plan" "Plan a small vegetable garden for the spring"
hoomate chat "What grows well next to tomatoes?"
hoomate add --channel "Garden plan" ~/plans/beds.html    # a file of yours, as an artefact
hoomate tree                                  # or `hoomate watch`
```

The desktop app on the same laptop finds the host by itself. For another device, run
`hoomate pair` and paste the line it prints (`hoomate://host:7466?token=…`) into the app. On Android
a tap on the line opens the app with it. The
host always answers on the laptop itself: to reach it from the phone too, set `"listen"` in
`~/.hoomate/config.json` to the laptop's Tailscale address. It doesn't matter whether Tailscale is up when
the host starts. `hoomate pair --rotate` makes a new
token; devices paired with the old one are refused.

Try it without hoocode: `hoomate host --demo` runs a scripted worker, and
`scripts/demo-host.sh` starts one with channels, chats, artefacts and asks already in it.

Update the host and the apps together: they say so when their versions
don't fit.

Phone alerts are opt-in: add `"ntfy": {"server": "https://ntfy.sh", "topic": "<long random>"}`
to `config.json` and subscribe to the topic in the ntfy app.

### The desktop app

`hoomate-desktop` (or `hoomate-desktop --pair LINE`). Keys (Cmd on macOS, Ctrl on Linux):

| Key | Does |
|---|---|
| Cmd K | ask, find or schedule |
| Cmd 1 to Cmd 5 | Home, Chat, Channels, Artefacts, Scheduled |
| Cmd 6 | Now: what the agents are doing |
| Cmd J | to Home and back |
| Cmd N | a new chat |
| Cmd R | write in the open page's box |
| 1, 2, 3 | answer the question that is open |
| Cmd [ / Cmd ] (Alt ← / Alt → on Linux) | back and forward through the places seen |
| Cmd W, Esc | close what is open on the right |
| Cmd . | focus: only the open page |
| Cmd \\ | hide the sidebar |
| Cmd + / Cmd − / Cmd 0 | text size |
| ← / → | the next artefact, with one open |
| Cmd , | Settings |

### The iPhone app

The same places as on the desktop, in a bar at the bottom. On a page the bar shows Back, what is
open, and its options; the round button is Now. There is no bar at the top.

On a Mac with Xcode and [XcodeGen](https://github.com/yonaskolb/XcodeGen):

```bash
scripts/build-ios-core.sh          # the Rust core as an xcframework, its Swift bindings, and Inkuno's viewer package
cd ios && xcodegen generate && open Hoomate.xcodeproj
```

Device builds need your team in `ios/Local.xcconfig` (see `Local.xcconfig.example`).
`ios/HoomateUITests/export-screenshots.sh` walks every screen against a demo host and saves
screenshots.

### The Android app

The iPhone app's places, pages and words, drawn with Compose. Back is the phone's own. Documents and
tables open as a page that the core makes; web pages run in a web view that reads only the laptop's
files and never the network.

With the Android SDK, its NDK and Java 17 or newer, on Linux or a Mac:

```bash
rustup target add aarch64-linux-android x86_64-linux-android
scripts/build-android-core.sh      # the Rust core for the phone and the emulator, and its Kotlin
cd android && ./gradlew installDebug
```

`android/walk/demo.sh APP.apk SHOTS` walks every screen of the installed app against a demo host, over
`adb`, and saves screenshots; CI does it on an emulator for each change. A release is signed with
the key that `scripts/android-key.sh` makes once and stores in the repository's secrets. Until it is there,
each build is signed with a key of its own, and no build updates another.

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

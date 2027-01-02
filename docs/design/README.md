# hoomate design

hoomate is a personal agent app: one person and a swarm of agents, on the person's own laptop.
It works like Claude Duet. You ask in a channel; a task starts for it; a worker does the work;
when the task needs you it waits with its question and answer buttons, and you answer from
whichever device is in your hand.

This page is the design as built: the parts, the protocol, the decisions and what is
deferred. Code layout: [../maps/packages.md](../maps/packages.md).

## The shape

```
workstation            the laptop that runs the host (one per host)
  group                grouping only, such as Personal or Code
    channel            where you work: a feed, a folder, a context, instructions (AGENTS.md)
      task             one piece of work: its state, its question, its steps, its result
        session        the hoocode session behind the task, hidden (1:1 with the task)
      schedule         a task that starts by itself
  chat                 a conversation: answers and artefacts, no tasks and no schedules
artefact               a file that was made or added, in a channel's or a chat's folder
```

- **Places**, in one order on both apps: Home, Chat, Channels, Artefacts, Scheduled. Scheduled is
  in the desktop's sidebar and on Home on the iPhone. Settings is at the top right of Home.
- **General** is the channel to ask in when you don't know where a thing belongs. It is always
  there and first. (Before v9.2 it was the Home channel.)
- A **task** is working, in line, waiting for you, stopped or done. The amber number counts what
  waits for you: open questions, stopped tasks and a channel agent's question.
- A task waits on at most one **ask**: an approval (a command or a file change) or a question. It
  carries its answer buttons; a reply in words also answers a question.
- A **context** is what an agent remembers of a channel or chat: words, tasks and artefacts. Pinned
  things stay when you start fresh. Every Start fresh keeps a **checkpoint** to go back to.
- A new result is **new** until you leave the page that shows it.
- The **session** stays hidden. A task's options copy the line that opens it in the hoocode TUI.

## The parts

```
 iPhone (SwiftUI)        Mac / Linux (GPUI)          terminal
   hoomate-ffi                 │                     hoomate CLI
        └──────── hoomate-client + hoomate-core ─────────┘
                           │  JSON lines over TCP (loopback or Tailscale), token
                     hoomate host  (~/.hoomate)
                      ├─ store: state.json, tasks/<id>.md, chats/<id>/
                      ├─ coordinator: channels, chats, contexts, artefacts, schedules
                      └─ engine: hoocode app-server per folder, one thread per task, channel and chat
```

### Host (`hoomate-host`)

One process on the always-on laptop, a launchd agent or a systemd user service that the desktop app sets
up and looks after through `hoomate service start --json` (`service.rs`). It starts again after a
crash, and by itself when a new version was put in its place and no task runs.
A core thread owns the workspace and handles one input at a time: a client's request or an
engine event. Each client has a reader and a writer thread; the engine runs on its own thread and
its events come back through a channel. There is no async runtime.

- **Store**: `~/.hoomate/state.json` holds the whole workspace with a revision number; every
  change bumps the revision and is broadcast. Writes are atomic (temp file and rename). It keeps
  the last 2000 messages per feed or thread and sends the last 200. Each task also gets a
  readable `tasks/<id>.md`, written and never read.
- **Coordinator**: each channel has a read-only hoocode agent that answers or acts through
  hoomate's client tools (`task_start`, `task_message`, `task_stop`, `task_rename`,
  `channel_post`); see [../sessions.md](../sessions.md). A reply goes to the task's worker as its
  next turn. Each task event is one feed item that settles in place: Needs you, Done with its
  result and files, Stopped with the reason. Done tasks have Close; there is no look-over ask.
  At most 4 tasks run at once per machine and the rest wait in line. When a task starts
  waiting, an alert goes out.
- **Chats** (`coordinator/chats.rs`): a chat is a channel with `chat` set, its own folder and an
  agent that may write there but starts no tasks; its approvals go to the person, unlike a
  channel coordinator's, which the host declines. What only a channel can do (a schedule, work in a
  folder) it offers to hand to the channel that fits best. Chats archive themselves after the time
  in Settings; channels never do.
- **Contexts** (`coordinator/memory.rs`): the host keeps the list of what an agent remembers. When
  the person changes it, the hoocode session goes and the next message tells a new session what is
  left. The messages in the feed never change.
- **Schedules** (`coordinator/schedules.rs`): a run is an ordinary task in the schedule's channel.
  A run that was missed while the laptop slept runs on waking, or is skipped (Settings).
- **Artefacts** (`coordinator/artefacts.rs`): one entry per file a turn made or the person added,
  with its version. Rename, move and remove act on the real file, and links to it follow. A removed
  file waits in `.hoomate/removed` of its folder.
- **Undo**: deleting, removing, starting fresh and the rest answer with the request that takes it
  back; the apps show it for nine seconds.
- **Restart**: a task that was Working or waiting on an approval when the host stopped is marked
  Stopped, because its hoocode turn is gone. Tasks waiting in line stay in line. State files
  from protocol 1 load: a Done task opens as closed, and a look-over ask becomes Done.
- **How an agent is** (`coordinator/live.rs`): the host decides whether a running task is working, quiet
  or may be stuck, and every app shows that ([../sessions.md](../sessions.md)).
- **Guarded folders** (`coordinator/access.rs`): on macOS the host opens Desktop, Documents, Downloads,
  iCloud Drive and other disks only after the person pressed Allow on the Mac, because the first open
  shows the system's question. Until then the turn is held as a question of its task (`access:<place>`),
  and it goes on once the place opens. `access.json` keeps what came of each try, with the version:
  with an ad hoc signature an approval may end with an update. On every system a folder that is
  refused, or taken away while a task runs, holds the work in the same way. The host knows only the
  folder that work runs in: a command that opens another guarded place can still show the question.
- **Security**: the host always listens on 127.0.0.1 (port 7466). A client must send the 32-hex
  token from `~/.hoomate/token` (mode 600) in its first message; the check is constant time.
  Other devices reach the host over Tailscale (set `listen` to the laptop's Tailscale address, which it
  takes up whenever it is there).
  `hoomate pair --rotate` replaces the token.

### Engine (`hoomate-engine`)

`HoocodeEngine` runs `hoocode app-server` (JSON-RPC over stdio), one process per channel folder,
one app-server thread per task and one per channel coordinator: `initialize`, `thread/start` (its
`sessionId` is the session), `thread/resume` to reopen a kept thread after a restart, `turn/start`
or `turn/steer` for each message, `turn/interrupt` for Stop. See [../sessions.md](../sessions.md). It maps
`item/commandExecution/requestApproval` and `item/fileChange/requestApproval` to an approval ask
(Approve, Approve for this task, Decline → `accept`, `acceptForSession`, `decline`), agent messages
to the task's thread, and commands and file changes to short activity lines. `ScriptedEngine`
plays a fixed task for `--demo` and the tests.

### Protocol (`hoomate-protocol`)

One JSON object per line over TCP. Version 4; the store is format 3, and older stores load. The
main messages (all of them are in `wire.rs`):

| From | Message | |
|---|---|---|
| client | `hello {protocol, token, client}` | first message |
| client | `ask {channel_id, text, task_id?}` | ask in a channel |
| client | `reply {task_id, text}` | the task's next turn |
| client | `answer {task_id, ask_id, option_id}` | press an answer button |
| client | `stop`, `resume`, `restart`, `close {task_id}` | a task's own actions; close drops it |
| client | `check {task_id}` | ask hoocode now how a running task is |
| client | `allow_folder {place}` | try a guarded folder; only the app on the laptop sends it |
| client | `add_channel`, `edit_channel`, `delete`, `add_group`, … | the groups and channels |
| client | `new_chat`, `branch_chat`, `make_channel`, `take_offer` | chats; the app makes the id |
| client | `start_fresh`, `save_checkpoint`, `go_back`, `pin`, `remember` | a context |
| client | `set_schedule`, `turn_schedule`, `run_schedule`, `delete_schedule` | schedules |
| client | `add_artefacts`, `rename_artefact`, `remove_artefact`, `ask_artefact`, … | artefacts |
| client | `seen {task_ids}` | these results are no longer new |
| client | `ping` | every 15 s; 45 s of silence drops the connection |
| host | `welcome {protocol, host, rev, snapshot}` | the whole workspace |
| host | `changed {rev, change}` | one upsert: a group, channel, task, message, artefact, schedule, …, or what is gone |
| host | `refused {reason}` | a request or the connection was refused, in words |
| host | `pong` | |

A client that sees a revision gap reconnects and gets a fresh snapshot. The pairing line is
`hoomate://host:port?token=…`.

### Shared core (`hoomate-core`, `hoomate-client`)

Everything both apps say and allow, worked out once and tested here. The apps only draw.

| Module | Works out |
|---|---|
| `workspace` | the workspace a client holds, and how changes apply |
| `places`, `sidebar` | the places, the groups and channels, the chats |
| `board` | Home, Now and Scheduled: what waits, what is new, what works, what runs next |
| `feed` | a channel's lines and a task's page |
| `artefacts`, `document` | the lists of artefacts, and how each kind of file is shown |
| `context` | what an agent remembers, and what a new session is told |
| `ask`, `when` | the one box: find, ask or schedule, and the times people type |
| `reorganise` | every menu and what its lines may do; rename, move, drag, remove |
| `rich` | an agent's Markdown as lines to draw |
| `live`, `health` | how a running agent is and how long it takes; whether the host and hoocode answer |
| `needs` | what a system still has to allow: the first setup, Settings › Permissions and the warnings |
| `choices`, `words` | the settings' choices and the shared words |
| `told` | what a channel's agent hears about its tasks |

`hoomate-client` keeps one connection, reconnects with back-off (at once, without showing Offline,
after a revision gap), pings, and tells the app when to draw again.

### Desktop app (`hoomate-desktop`)

GPUI 0.3.0 (Zed's official `gpui`, the same pin as Inkuno), one window: the places and channels on
the left, the open page in the middle with its box at the bottom, and a task or a context on the
right. An artefact takes the whole page. `place_view.rs` draws the places, `feed_view.rs` a channel
and the boxes, `side_view.rs` a task, a context and an artefact, `ask_view.rs` the one box and Now,
`organise_view.rs` menus, forms and notices, `take_view.rs` Save a copy, Share and Play, `parts.rs`
what they share. Window tests
(`app_tests.rs`) open every page, menu and form. Settings is a window of its own.

### iPhone app (`ios/`, `hoomate-ffi`)

SwiftUI on iOS 17. `hoomate-ffi` exports the client and the core's own page types through UniFFI
0.31 as `HoomateCore.xcframework` (`#[uniffi::remote]`: no copies and no conversions), built by
`scripts/build-ios-core.sh`. The project is generated by XcodeGen, and the pairing line is kept in
the Keychain. `Store.swift` is the connection and the reads, `Nav.swift` where the person is;
`Views/Shell.swift` is the frame around a page with the bar at the bottom, `Places.swift` the
places, `Feed.swift` a channel, `Pages.swift` a task, an artefact and a context, `MessageBox.swift`
the box, `Sheets.swift` Ask, Now and the forms.

## Decisions

| Date | Decision | Why |
|---|---|---|
| 2026-12-12 | Separate repo `kolisachint/hoomate`, CI and release copied from hoocode | The owner asked for the same process as hoocode |
| 2026-12-12 | The apps are hoomate's own (GPUI desktop, SwiftUI iPhone), not a panel inside Inkuno | One product, one release; Inkuno's components are reused where they fit |
| 2026-12-12 | One Rust core for every client; the iPhone reaches it through UniFFI | Owner: "core is same for mac and ios multi crate"; one place to fix and test |
| 2026-12-12 | State is JSON in `~/.hoomate` with a Markdown copy per task, not a Cloud Notes vault | One writer, atomic saves, no sync conflicts; `HOOMATE_HOME` can point anywhere |
| 2026-12-12 | Plain JSON lines over TCP with a token; remote access over Tailscale | Small enough to read in a log; no web server, no TLS to manage |
| 2026-12-12 | The coordinator routes; it is not a model in v1 (replaced below) | Every task is one hoocode session already; a model coordinator comes later |
| 2026-12-12 | One kept session per task and one per channel; messages resume, never start, a session | Owner: take hoobot's resume, not a session per message. See [../sessions.md](../sessions.md) |
| 2026-12-12 | The channel coordinator is a read-only hoocode session that hands work to tasks | Replaces the router: small asks get an answer, work still runs in its own task |
| 2026-12-12 | Window chrome and scroll thumbs from Inkuno; no unsafe code for the traffic lights | Owner: reuse Inkuno's UI. hoomate denies unsafe code, so macOS keeps its own buttons |
| 2026-12-12 | Phone alerts through ntfy, opt-in | No Apple push setup or paid account for v1 |
| 2026-12-12 | Sessions are shown as a TUI command, not opened in the apps | Owner: defer session integration |
| 2026-12-12 | macOS and iPhone CI run with the `ci:macos` label, as in hoocode | The repo is private and macOS minutes cost ten times as much |
| 2026-12-13 | The channel agent acts through hoocode client tools, not `<task>`/`<reply>` text | Structured calls are checked and answered; the agent's questions come as asks with buttons |
| 2026-12-13 | Four task states; a failure shows as Stopped with "Failed: reason"; Done has Close (a flag), replacing the look-over ask and Mark done | Owner picked these; one item per task event in the feed, settled in place |
| 2026-12-13 | No limit per channel; 4 running tasks per machine, the rest wait in line as Working with "Queued"; only running tasks take a slot; needs hoocode 1.0.12 or newer | Owner: "I would not limit it for just three"; a waiting or stopped task holds nothing |
| 2026-12-13 | The channel agent starts tasks without asking by default; when off, it offers "Start a task" or "Just answer" | Owner picked it; asking only when there are options |
| 2026-12-14 | Settings: Channels, Agents and Approvals live on the host (`settings.json`) and every device sees the same; Notifications and Appearance are per device (`device.json` next to the pairing) | Owner picked the v2 spec's split; a phone and a laptop want different alerts and text sizes |
| 2026-12-14 | "Always ask before" goes into each task's instructions, and Settings says hoocode doesn't enforce it; File access maps to hoocode's sandbox, which doesn't limit shell commands | Owner picked it; hoocode has no per-action approval list, so the app says plainly what is only asked |
| 2026-12-14 | Channel instructions are the folder's `AGENTS.md`; archiving a channel keeps its folder, tasks and history, closes its sessions, and is refused while a task runs | Owner picked it; hoocode reads AGENTS.md already, and nothing is lost by archiving |
| 2026-12-14 | Desktop notifications come from the app (notify-rust) and follow its toggles and quiet hours; ntfy for the iPhone stays on the host | Owner picked it; the Mac shows its own alerts, the phone gets them while the Mac app is closed |
| 2026-12-14 | The iPhone workspace is v2: Needs you first, Home, then groups with a count line per channel; Edit's ⋯ menus come from the shared reorganise rules (`row_menu`), so the lines match the Mac's | Owner picked it ("Use all five picks"); one set of rules and host calls for both apps |
| 2026-12-14 | iPhone Settings has Workstation plus the Mac's five sections (no General or Keyboard); its Notifications edits the host's ntfy alerts and quiet hours, with no per-phone toggles; theme and emoji are per phone | Owner picked it; ntfy is how the phone gets alerts in v2 |
| 2026-12-14 | The iPhone shows a result's file names only; opening them comes with the Inkuno viewer | Owner picked it; the viewer is its own task |
| 2026-12-14 | Groups and channels carry an emoji, and channels a one-line description; both are set when a channel is added (`AddChannel`) or edited in Settings; with none, the apps show 📁 for a channel and 🗂️ for a group | The v2 tree and header lead with them; Home gets 🏠 and its own line |
| 2026-12-14 | A task not yet started (new, or past the 4 that run) shows 🔄 with the line "Queued" | The tree keeps four states; the line says why it isn't moving |
| 2026-12-14 | Home's feed is `Workspace::home_feed`: Home's own lines plus every other channel's asks, results and stops; `feed::home` gives the same list with each entry's channel | One rule for the desktop and the iPhone |
| 2026-12-14 | Reorganising: a group is removed (archived) only when empty; a renamed channel keeps its folder; a task the person renamed is never renamed by the agent; tasks get Close, not delete; archived channels take no new work and leave Needs you and search | Owner took all five picks; nothing is lost and his own names win |
| 2026-12-13 | Move from `gpui-pre` 0.3.14 to Zed's official `gpui` 0.3.0 (Rust 1.100), in step with Inkuno | Owner: v2 shares Inkuno's Markdown viewer, which needs the very same gpui; the official crate replaces a weekly community snapshot |
| 2026-12-13 | Documents (result files) open through the host: `open_document` asks, the host answers that client only with the text, for files inside the channel folder up to 2 MB | The iPhone is never on the laptop, so one path serves every app; `..` and links that leave the folder are refused |
| 2026-12-13 | The viewer opens in the right pane on the desktop (Esc closes it) and as a pushed screen on the iPhone; a local image shows as one line with its name for now | As in the v2 prototype; sending images is more host and app work for later |
| 2026-12-14 | The document viewer is Inkuno's reader: `inkuno-markdown` on the desktop, the Swift package `InkunoMarkdown` on the iPhone. `hoomate-ffi` links `inkuno-ffi`, and `scripts/fetch-inkuno-package.sh` fetches the package into `ios/Vendor` at the commit Cargo.toml pins | One renderer for figures and tables on every app. SwiftPM can't take a package from a folder of a repository, and the package's bindings must match the linked Rust code, so one pin feeds both |
| 2026-12-14 | Protocol 3 for `open_document`; hoomate's copy of the line editor's actions is named `hoomate_line` | An older host cannot answer the new message, so both sides say to update; gpui allows one action per name and Inkuno registers `line` |
| 2026-12-13 | Feed messages stay plain text; Markdown shows in the document viewer only | As in the v2 prototype (result items show two lines and document chips); one viewer per open document keeps the feed light |
| 2026-12-15 | "Ask once per task" joins the approval choices (`AskWhen::Once`, hoocode's `on-first-request`): the first risky step of a task asks, later ones run, and changes to hoocode's project config still ask. With a hoocode older than 1.0.14 the host sends `on-request` instead | The v5 prototype offers it; asking once keeps a long task moving without giving up the first check. Older hoocode refuses the new word, so the host falls back to asking for risky steps |
| 2026-12-15 | The host says its own version and its hoocode's on the workstation (`host_version`, `hoocode_version`), and who started each task (`started_by`: you or the agent). All three are optional, so older hosts and apps still read each other | The v5 card and task line show them; a missing value is left out of the line |
| 2026-12-15 | The words the apps share move into the core: the approval, file-access and open-to choices with their help lines, the Settings pages, the keys list, the workstation line, the task view's head lines and progress label, a task's newest result, and the palette rows' emoji | One place for the desktop and the iPhone, each with a test, so the two apps can't drift |
| 2026-12-15 | Desktop task band: Stop, Close task (while open, in any state), ⋯ (the task's menu from the sidebar) and × (hides the pane). The channel's folder and session line move under ⓘ; the task's session line sits under the conversation with a copy button | As in the v5 prototype; the session lines are for people who open hoocode, so they leave the composers |
| 2026-12-15 | Prototype controls with nothing behind them are left out: the Memory page, Open at login and the menu bar icon | A switch that does nothing isn't an improvement; each can come with the feature behind it |
| 2026-12-15 | 📎 Attach: an ask or a reply can carry files (10 at most, 5 MB together). The host saves them under `attachments/` in the channel's folder (`plan 2.pdf` when the name is taken), shows them as chips under the person's message, and adds an `<attachments>` note with their paths to the words the agent gets. A sent picture opens as a picture in the viewer; other files that aren't text say so | hoocode's read tool already opens pictures and files in the folder, so hoocode needs no change and one path serves a new task, a queued reply, an answer and a steer. Keeping the files in the folder lets the person and the agent find them later. iPhone photos go as JPEG, which the agent reads |
| 2026-12-15 | v6.0 prototype (`docs/design/prototype/hoomate-v6.0.html`) replaces v5 as the design reference. Prototypes are numbered vX.y from here on | The owner asked for versioned prototypes; v6.0 records what the app does now and what it shows |
| 2026-12-15 | A task's checklist is the agent's own to-do list (hoocode's `turn/plan/updated`, from its todo tool), in its words. Commands and file changes go to Activity only. Workers are asked to keep a short plan in plain words | The owner wants the surface to show agent to-dos and clear status, never code or commands |
| 2026-12-15 | Approvals ask in plain words, from the agent's reason ("Save the plan and notes: OK to change these files?"). The command or files sit behind Show details, closed by default | Same reason: the decision is readable without reading a command |
| 2026-12-15 | No code on the main screens: the task view drops its session box (replies "Go to this task's agent"), ⓘ opens Channel settings, the session line shows only there as "Open in hoocode", and a new channel's first line names no folder. Supersedes the 2026-12-15 band row on where session lines sit | As above; the session line is still one copy away for people who open hoocode |
| 2026-12-15 | Channels have a Description (channel settings and New channel, desktop and iPhone). Home starts with a morning line ("Good morning. N need you, …") from the chosen hour until noon. Every step posts each finished plan step to the channel | In the v5 prototype; the setting for Every step already existed and did nothing |
| 2026-12-15 | Close and Restart stop a task that waits on you; Restart works for any open task. A reply on a task's item shows in the channel as ↳ to the task | No approval is left behind a closed task; the reply shows where it was written |
| 2026-12-15 | A model with no reasoning efforts starts sessions on its own effort when Settings name one it refuses | Otherwise every session fails with such a model |
| 2026-12-15 | `scripts/e2e/run.sh` drives a real host and hoocode through groups, channels and a task, with a mock model on every PR and the live OpenCode model on the `e2e:live` label | One repeatable end-to-end check; the live run spends model credit, so it is opt-in |
| 2026-12-15 | Phone alerts (ntfy) go out for Needs you, Done and Stopped; the Notifications switches are for the device they are on. Fixed in the prototype, not the code | That is how the code already works, and the host does not know a device's switches |
| 2026-12-16 | Every list both apps show (sidebar groups and channels, Needs you, Home) leaves out archived groups and channels, through the same core functions (`live_groups`, `shown_channels_in`, `is_live`); the iPhone's workspace list is built from the desktop's sidebar rows (`sidebar_rows` exports them whole) and the v1 tree is gone | The iPhone listed archived groups and both feeds kept archived channels' asks while the counts left them out, so the Mac and iPhone showed different things |
| 2026-12-16 | The host sends a client's Welcome only after it has sent and saved every change made so far; a client that sees a revision gap fetches a fresh snapshot at once, without showing Offline | Changes made while a client joined (e.g. the model list at startup) reached it after a snapshot that already held them: the client saw a gap and showed Offline while it waited to reconnect |
| 2026-12-16 | A task can start in another folder than its channel's: `task_start` takes an absolute `folder` (refused when it is not an existing folder), kept on the task (`Task::folder`). Workers are told their folder and to ask, not search the disk, when the work is not there | A task started in an empty channel folder hunted the disk for the code and stayed stuck |
| 2026-12-16 | A worker turn that is silent (no event) for 10 minutes is stopped and its task shows Stopped with a reason; a new message to a turn silent for 2 minutes stops it and starts over with that message, instead of a steer that waits behind it | A stuck turn swallowed the person's follow-up and never ended. Silence, not age, as in hoobot's stall timer |
| 2026-12-16 | Settings › Agents › Show: Final answer (default, `PostToChannel::ResultsAndAsks`) or Every step. `hoomate_core::shown` decides for both apps: with Final answer an agent's in-between messages and the tool-step lines (`Message::step`: commands, file changes, posted plan steps) go, and a task's newest words wait while its worker is at work; each turn's last word, the person's choices, plain notices, asks, results, task cards and files stay. Fenced code (CommonMark fences) becomes one "Code left out" line and `$ command` lines go. Workers and the channel agent get their own line asking for plain answers | The person asked never to see code or intermediate steps when set to final answer. Filtering in the core keeps the Mac and iPhone identical; the stored messages keep everything for Every step |
| 2026-12-16 | v6.1 prototype (`docs/design/prototype/hoomate-v6.1.html`) replaces v6.0 as the design reference. It records Show (Final answer, Every step), the same workspace on both apps, task folders and stall recovery | The owner asked for v6.1, kept in step with the code |
| 2026-12-16 | The desktop's sidebar and task or file pane are dragged at their inner edge (double click resets). Limits and fitting live in `hoomate_core::panes`: sidebar 200 to 440 (272 default), pane 320 to 760 (440 default), channel at least 440; the pane being dragged keeps its width, the other gives way, and the layout is saved per machine in `device.json` as the person saw it. The edges are drawn over the panes below the window band, and a clear cover follows the pointer during a drag. The iPhone keeps its system layout | The owner asked for mouse-adjustable side widths. Drawing the edges last keeps the band and scroll bars from taking the press; the cover ends a drag whose release was lost |
| 2026-12-16 | A picture the person sent shows in Inkuno's shared picture viewer on both apps: `inkuno_markdown::picture::Picture` on the desktop (from the bytes; fit, zoom keys Cmd + − 0, pan, caption) and `PictureViewer` from Inkuno's Swift package on the iPhone (pinch, double tap). HTML still shows as Source on both: the only web view (`inkuno-view`, wry) is macOS-only and runs apart, so the Mac and the iPhone would differ | The person asked that Inkuno own the viewers, fixed in one place with no copy in hoomate. hoomate kept its own picture view, with no zoom and no size |
| 2026-12-16 | Desktop Back and Forward walk `hoomate_core::nav::History` (50 places each way) of places seen: the middle view and the open task, noted at each frame once the first snapshot is in and the view is settled; places whose channel is archived or whose task is gone are dropped, never shown. Mac: Cmd [ and Cmd ], the Mac's usual keys; elsewhere Alt ← and Alt →, the browsers' keys. Hide the channel moves from Cmd ] to Cmd Alt \\. iPhone: the composer takes a `focusAsk` count (each Reply raises it, so Reply on the same item works again) and reports focus, so the screen scrolls to the end; the feeds hide the keyboard on a drag (`.scrollDismissesKeyboard(.interactively)`); an empty focused field shows Hide keyboard in Send's place | The owner asked for back and forth navigation and a keyboard that shows and hides by itself. Cmd ] for Forward is the Mac standard and was worth the move; the iPhone keeps its system Back, so only the desktop needs a history |
| 2026-12-16 | The words both apps show come from `hoomate_core::words` (item word, agent name, place, task line, steps, tone, task card, reply and composer hints, empty feed, activity line, group and channel labels) and `hoomate_client::Status::line`; hoomate-ffi hands them to Swift as `TaskInfo` fields (`tone`, `line`, `stepsShort`, `progress`, `replyHint`, `card`, `documentsSoFar`), `FeedEntry.agentName` and `place`, `MessageInfo.who`, and free functions. The iPhone draws them and keeps only layout. An answered ask says "Asked"; a stop card with no failure says what Resume does. `shown::text` turns activity lines into plain words (`shown::plain_step`: "Ran the tests", "Built the project", "Ran a command"), so no command shows even with Every step | The owner asked that the iPhone be a thin wrapper over the Rust the Mac uses, so both show exactly the same things. An audit found 25 places where each app had its own words |
| 2026-12-17 | Chat bubbles (yours right, the agent's left, time only, no name); agent replies cut to 5 lines by `hoomate_core::bubble::short_reply` with More; the worker's result files attach to its last words (host `attach_to_last_word`) and open in Inkuno's reader, HTML turned into Markdown by `document::html_as_markdown` so both apps render it the same; a 📎 Files row (`hoomate_core::files`); `Task.past_plans` keeps up to 20 earlier plans (host moves the old plan on a new turn id; hoocode replays each turn's plan on resume); drop to attach; desktop zoom Cmd/Ctrl + − 0 (`hoomate_core::zoom`) of the whole window: the rem and every size drawn through `device::zpx` follow it, so controls grow with the text; window and dragged pane widths stay in real pixels; an open picture takes the keys first. Groups, channels and tasks keep Archive as their delete | The owner asked for a messaging look, short replies, files as attachments, a files list, kept plan history, drag and drop and font zoom. HTML as Markdown avoids the macOS-only web view; Archive stays because protocol v3 has no delete and Archive can be undone |
| 2026-12-15 | `developerInstructions` (role, plan with TodoWrite, approvals) go with every thread start and resume. With hoocode older than 1.0.15 a new session's first message carries them too | The live run showed hoocode 1.0.14 takes `developerInstructions` but never gives them to the model, so workers made no plan. hoocode 1.0.15 gives them to the model and keeps them only in memory, so a resume sends them again |
| 2026-12-23 | v9.2 prototype (`docs/design/prototype/hoomate-v9.2.html`) replaces v6.2 and v8.0 as the design reference. Four places in one order on both apps (Home, Chat, Channels, Artefacts; the desktop adds Scheduled), one box at the bottom, Now for what agents are doing, Settings at the top right. Artefacts are plain rows that open at full size. A chat is a plain conversation that answers and writes artefacts, with no tasks, decisions or schedules; work goes to a channel. Chats and channels share pins, Start fresh and checkpoints; chats archive themselves after a month | The owner reviewed v9.0 to v9.2 and approved v9.2: hoomate is for getting things done, chat is an extra. The same places in the same order on both apps make one habit |
| 2026-12-23 | v9.2 is built. The old Home channel is General (📥): first, and never archived, moved or deleted; Home is a page. The amber number counts open questions, stopped tasks and a channel agent's question | The design's Home shows only what needs the person, so the channel needed a name of its own |
| 2026-12-23 | Protocol 4 and store format 3. Chats, contexts, checkpoints, schedules and artefacts live on the host; older stores load, older apps are told to update | Both apps show the same thing at once, and one place keeps it |
| 2026-12-23 | The core returns whole pages as owned structs, and `hoomate-ffi` exports those very types with `#[uniffi::remote]` | The Swift copies of the core's types were most of the ffi crate, and each could drift |
| 2026-12-23 | An HTML artefact draws in a web view on the iPhone, with its scripts off. The desktop reads it as Markdown and opens the page in the browser, also with its scripts off. Supersedes the 2026-12-17 row on HTML as Markdown on both | Pages are what agents make most; the iPhone has a web view, and GPUI has none on Linux |
| 2026-12-23 | A new result counts as seen when the person leaves the page that shows it | Marking it on opening took the dot away before it was read |
| 2026-12-23 | iPhone: native menus for options, and the bar at the bottom stays when the page scrolls (the prototype hid it). Focus puts it away | A bar that comes and goes moves the page while reading; Focus is one tap |
| 2026-12-24 | An HTML artefact is a working page on the Mac and the iPhone, as in Inkuno: its scripts run, its links to other pages work, and it has Reload, and Share (iPhone) or Open in the browser and Show in its folder (Mac). Nothing comes from the network: the page's policy, Inkuno's content rules, and links to the outside that ask first. On the Mac Inkuno's embedded view reads the folder. The iPhone asks the host for each file (`ReadPageFile`, core `web_page`), only inside the page's folder, never a hidden file, 5 MB at most. What a page keeps (`localStorage`) stays apart per channel on the iPhone. Linux still reads the page as Markdown and opens it in the browser. Supersedes the 2026-12-23 HTML row | Pages are what agents make most, and one without its scripts is often empty. Putting a page's files into its text broke scripts and styles in ways no parser of ours would get right |
| 2026-12-24 | Workers and chat agents are told that Decline is the answer: no second ask for the same step, and no other way to the same end. They do what may need an approval themselves, not in a subagent | hoocode only says that a gate denied the call. In the live run an agent asked up to eight times for a file that was declined, then gave it to a subagent. The app-server refuses what a subagent has to ask, so nobody hears of it |
| 2026-12-24 | Workers and chat agents are told to keep a page's scripts, styles, fonts and pictures in its folder, to ask on the page and not with `alert` or `confirm`, and to make it fit a phone | A page that loads them from the network shows bare here, and breaks when the network does |
| 2026-12-24 | iPhone: the bar and the box make room while a page, a document or a feed is read. They come back at the end, on a tap, and on the way back up; in a feed at the newest line. A picture puts them away and back with a tap. The rule is core `bar`. The four places, an artefact's open box and VoiceOver keep the bar. Supersedes the 2026-12-23 row on the bar that stays | The person asked for the room: pages, documents and pictures are what the phone is for |
| 2026-12-24 | The Image tool works in the background from hoocode 1.0.26: its call ends with where the picture will be, the turn can end, and hoocode starts a turn of its own when the picture is there or failed. The engine holds the end of the work until then (at most 4.5 minutes), and reports the picture when its file is there. The host names its copy after the prompt, and keeps one copy when the agent put the same picture in the folder itself | A task was Done before its picture, whose late turn the host ignored, so the picture never appeared |
| 2026-12-24 | hoocode's `resultFile` items are every file that a Write or Edit changed, not what the agent chose. The host adds the Image tool's pictures and what the look at the folder finds, and keeps what there is to read or look at. Code is a result only when nothing else was made, and never in a project of the person's own | One Write in a turn hid every picture and chart of that turn, and each style and script of a page got a row |
| 2026-12-24 | The pictures of a Markdown document come from its folder on both apps: from the disk on the desktop, through `ReadPageFile` on the iPhone. Its links open the web, or the file in its viewer | Reports with charts are common, and showed only the captions |
| 2026-12-24 | A question or an approval that comes while another waits stands in line and is asked next. Nothing is declined for the person because of the order | A second approval in one turn was declined at once, and a second question was lost |
| 2026-12-24 | A picture an agent makes during a task becomes an artefact: the engine reports the Image tool's saved path (named in its finished call's text) and a shell copy of a picture, and the host copies a picture made outside the channel folder into `attachments/` and keeps it there. What a script writes is named by nobody, so after a turn the host also takes the pages, documents, tables and pictures that are newer than the turn: not in a git folder, not while another task works in the folder, and not when there are more than 20 | The Image tool saves in the session's images folder, which neither `resultFile` nor a file change ever named, so made pictures never appeared. The path the tool itself reports comes first; the look at the folder finds a chart that a script drew |
| 2026-12-24 | The desktop repaints on the host's change, not on the next key: the client listener queues every `Changed` for the window's poll, and a poll that found something new also refreshes the window (both windows) | The feed and the Artefacts list kept yesterday's words until the person typed or clicked, though the workspace was already current |
| 2026-12-24 | A chat's approvals go to the person (Approve / Approve for this task / Decline, like a task's); only a channel coordinator's approvals are declined for it. Words typed in a chat while its approval waits are refused and stay in the box; starting fresh still clears the ask. The Image tool's approval reads "OK to make an image?" (or "OK to edit an image?") with a shortened prompt in the question, since the detail sits behind Show details | The coordinator only reads, so declining its approvals is right; a chat's agent may write in its folder, so silently declining (its Image tool, among others, always asks) left the person never seeing the request. The prompt must be visible to decide without opening Show details |
| 2026-12-24 | The icon is a lowercase h that is also an owl, on indigo, with an amber beak. `assets/brand/build.py` holds the shapes and builds every size, colour and format; the packages take built files from `assets/brand`, and the Mac icon has Apple's tile shape. 16 and 32 px are a drawing of their own | The two circles said nothing about hoomate. An image model gave the idea; the shapes are drawn by hand, because generated pictures have uneven edges and colours and cannot be one-colour or 16 px |
| 2026-12-25 | One engine thread, with an engine of its own, per folder (`server::spawn_engine`) | One thread called hoocode for all of them, so a slow start in one folder held the tasks of every channel at "Starting" |
| 2026-12-25 | A task may come `after` others of its channel (`Task::after`, set by the agent in `task_start`). It stands in line until they are done. A stopped one keeps it waiting, and the line says so; resuming the waiting task by hand lets it go | Work that does not depend runs side by side; work that does should say what it waits for |
| 2026-12-25 | The agent's context has a full line per task, and `task_look` gives more on one (core `told`) | A title and a summary left the channel blind to its own tasks |
| 2026-12-25 | An activity line is read from the most telling command of a chain (core `shown::did`). One that would say only "Ran a command" is left out, and without any line there is no Show activity. Still never a command | Agents' commands start with `cd … &&`, so nearly every line said "Ran a command" |
| 2026-12-25 | The Mac names itself (`notify_rust::set_application`) before its first notification | The library otherwise looks for an app called "use_default", and macOS asked where that is |
| 2026-12-25 | A device keeps the last snapshot and copies of the artefacts (`hoomate-client::keep`): the newest 200 of 5 MB or less and 100 MB in all by themselves, a larger one when it is opened, saved or shared, 1 GB at most. `ReadPageFile` gives a large file in parts (`part`, `total`; an older host sends what it can). On the iPhone it is out of the backups, and unpairing removes it | Artefacts should be there without the laptop. Only what is on the device already can be, so small ones come before they are asked for |
| 2026-12-25 | Save a copy and Share are the systems' own: the save panel and `NSSharingServicePicker` on the Mac (`share.rs`, the one place with `unsafe`: AppKit's initializer), the Files picker and the share sheet on the iPhone. A file goes out as it is; a page goes without the files beside it | People know these sheets, and they reach every app on the device |
| 2026-12-25 | A video is an artefact. The iPhone plays the device's copy with AVKit; the desktop opens it in the computer's own player. The Video tool works like the Image tool: in the background, copied into `attachments/`, asked for each time with its cost | Inkuno's web view on the Mac does not serve parts of a file, which video needs, and Linux has no web view |
| 2026-12-25 | The desktop app owns the host of its machine: a launchd agent or systemd user service, set up from the first page, started when it is down, never on a machine paired with another | The host was not running after a restart while the app looked fine: nobody had loaded its service, and macOS's switch for it was off. A separate service still outlives the window |
| 2026-12-25 | The host always listens on 127.0.0.1, and takes the other address of `listen` when it is there. The app on the same machine uses the first | After a restart Tailscale came up after the host, which then ended with "can't assign requested address" |
| 2026-12-25 | A task is never stopped for being silent. This replaces the 10 and 2 minute limits of 2026-12-16. The host asks hoocode (`thread/read`) after 45 s of silence and says Working, Quiet or May be stuck; the person can Check, Stop or Retry. Only May be stuck alerts | Long builds and tests say nothing for a long time and were stopped in their middle; a question from the person ended a running command after 2 minutes |
| 2026-12-25 | May be stuck means: hoocode doesn't answer, says twice that it does nothing, thinks for 10 minutes with no word, or runs a command for 30 minutes that uses no computing time | Each is something the host can see. It is a guess, so it only tells |
| 2026-12-25 | Folders that macOS guards open only after Allow on the Mac; the work waits as a question of its task. One list of needs in the core for setup, Settings and warnings | The system's question came up at night with nobody there, and held the task. The ideas are Jisuno's: nothing is asked at launch, never again for what works, and after a refusal the button opens System Settings |
| 2026-12-25 | Finished tasks no longer alert by default | The person asked to hear only when needed or when something looks stuck |
| 2027-01-02 | The screen says a thing once. What a card, a badge or a list shows is not said again in a bubble, a subtitle, a hint or a tooltip, and an empty list or an idle Now takes no room | The owner: hoomate is chat based and needs fewer words. Walked as a user, each task came with two bubbles, and Home, Now and the sidebar counted the same things |
| 2027-01-02 | Files only read, in the apps. A change is asked for in words, and an agent makes it | The owner: editing Markdown, pages, pictures or video is not an option here. Inkuno's reader lost its text cursor and its table bars |
| 2027-01-02 | While helpers work, a task says how many it gave parts to, for the whole turn. Their own steps and depth are not shown | hoocode's app-server holds the turn open and says nothing of them meanwhile. The count is what hoomate can know |
| 2027-01-02 | The channel's card has the start of a result, with "…" when there is more, and the task's page has all of it. The worker is told to lead with the answer | The page hid the agent's last words because the result stood above them, and that was their first 160 characters: a live run's answer could not be read anywhere |
| 2027-01-02 | A command is put in plain words only when every part of it is on a short list of harmless, known ones. Else the question stays general, with the command behind Show details | A wrong summary of a command is worse than none |
| 2027-01-02 | The Android app is its own Compose app over the same core, not a web view of the prototype and not one Kotlin code base for both phones | The core says what every page holds, so a phone app only draws. Two small native apps feel like their phones and need no third layer |
| 2027-01-02 | On Android a document is a page that the core makes (`reader.rs`) and a web view shows without scripts | Inkuno has no Android viewer. This way one piece of code draws Markdown, tables, diagrams and formulas, and it can only be read |
| 2027-01-02 | Android's web pages have an https name per channel under `.invalid`, and the app answers every request itself | Android's web view gives storage and scripts only to https names. `.invalid` leads nowhere, so a page can't reach the network even by mistake |
| 2027-01-02 | No own notifications, no swipe on rows and no dragging on Android; alerts come through ntfy and every action is in the row's menu | Android stops a hidden app's connection, so its own alerts would be late or missing. ntfy works already, and a menu needs no discovery |
| 2027-01-02 | The Android app is a download on the release, signed with one key that the person keeps; no Play Store | It needs no account and no review. Android updates an app only with the same key, so a lost key means installing and pairing again |

## Deferred

- Opening a task's hoocode session inside the apps.
- The menu bar icon on the Mac, and Live Activities and widgets on the iPhone (Outside the app in
  the v9.2 prototype). Both need work outside the shared core.
- Apple push notifications, and a signed iPhone build (TestFlight, App Store).
- Signed and notarized macOS builds; crates.io, Homebrew and AUR packages.
- Discord and Slack channels, and other people in a workspace.
- Moving the host between laptops (a lease), and more than one workstation.
- Voice in asks.

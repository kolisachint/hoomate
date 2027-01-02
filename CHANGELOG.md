# Changelog

All notable changes to hoomate are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added: the Android app (2027-01-02)
- **hoomate on an Android phone** (Android 8 or newer): `Hoomate-android.apk` on each release. It has the
  iPhone's places, pages and words, in light and dark, and the phone's own Back.
- Everything an agent makes opens to look at: documents with diagrams and formulas, tables, web pages,
  pictures you can bring closer, and video. Share and Save a copy are there too.
- A tap on the line from `hoomate pair` opens the app with it.
- **This first app has to be uninstalled once before you install the next version**, and then paired again. That
  loses only what the phone kept: the pairing, its own settings and its copies. Your laptop keeps everything.

### Changed: fewer words, and the ones that count (2027-01-02)
- **A task's card speaks for itself.** The agent no longer announces each task above its card, and a task's
  page no longer repeats its brief, its result and your answers under Messages.
- **Home** shows what waits, with the task's name on every row, and says nothing when its lists say it. Empty
  lists are gone. Now shows only when something works or is scheduled, and never says "All quiet" while you
  are waited for.
- **Questions say what each answer means** beside it, without Show details.
- **Settings, hints and empty pages** are a few words each, on the desktop and the iPhone. A chat on the
  iPhone no longer repeats its first words as a title.
- **An error is said once, in its first sentence**: "Go usage limit reached (5-hour, resets in 35m)". All of it
  is there with Every step.

### Fixed (2027-01-02)
- **Documents and tables only read.** The desktop's viewer showed a text cursor after a press, and bars that add
  rows and columns to a table. They did nothing (Inkuno's reader).
- **A task that works with helpers says so** ("Working with 3 helpers"). Before, it said "Thinking", and after
  ten minutes that it may be stuck. Helpers three levels deep, and a Stop that ends them all, are now part of the
  end-to-end check, which runs with hoocode 1.0.32.
- **After a restart** a task says "hoomate restarted while this was going on." Before, it said that you
  stopped it.
- A new file asks "OK to create…", not "OK to change…", and a simple command is said in words.
- **A web search, a page or the browser asks for what it is** ("OK to search the web for “…”?"), with the tools that
  hoocode 1.0.31 brought. Before, each asked "OK to run a command on this machine?".
- **A finished task's page shows its whole answer.** It had only the first lines, at most 160 characters, and the rest
  could not be read anywhere. In the channel, "…" says that there is more.
- A result names a file of its folder by its name, not by its whole path, and its first line says something. A link
  to such a file opens it in the app. Before, the agent's `file://` links did nothing.
- A task's agent writes files itself and leaves its helpers the looking up: hoocode refuses what a helper needs
  permission for, and the person never hears of it.
- The feed stays at its end when a task opens beside it.
- A task whose result is a list shows its first point on the card, not all of them in one line, and a page shown as
  text has its quotes and signs (`&ldquo;`, `&times;`).

### Fixed: a document with many formulas or diagrams no longer freezes the iPhone app (2026-12-27)
- With more than 64 of them the viewer drew the same ones again and again, until iOS closed the app. The fix
  is in Inkuno's viewer, now at v0.1.18 (was v0.1.12).

### Added: hoomate looks after itself (2026-12-25)
- **Run it on this Mac**: the first page of the desktop app sets hoomate up in the background. It comes back
  after a restart, a crash and an update; the app starts it when it is down and says why when it can't.
  Closing the window leaves it running. An app that is paired with another machine starts nothing.
- **The app on the laptop needs no Tailscale.** The host always answers on the machine itself, and takes
  up its other address when that is there. Before, it ended when Tailscale was not up yet.
- `hoomate service start`, `remove` and `print`; `hoomate service` alone says how it stands. A service file
  you made by hand is kept beside the new one.
- **Settings › Workstation** says whether hoomate, hoocode and the agents are well.

### Added: how a task really is (2026-12-25)
- **Working, Quiet, May be stuck, Needs you, Not connected**, with what the agent does, since when, and
  about how long it takes. The host decides, so every device says the same, and only real work moves.
- **Check** and **Retry this step** beside Stop.
- Alerts only when you are needed or something may be stuck. "Done" is off unless you turn it on.

### Added: permissions while you are there (2026-12-25)
- **Settings › Permissions**, and a short step in the first setup: what this Mac, this computer or this iPhone
  has to allow, each with one button. Nothing is asked at launch.
- **A task that needs a folder waits for you**, says which one, and goes on by itself once it is allowed. On a
  Mac no agent starts in Desktop, Documents, Downloads, iCloud Drive or on another disk before you press
  Allow. The iPhone says what the Mac needs. An agent that looks into another such folder on its own can
  still make macOS ask.

### Fixed: long steps are left alone (2026-12-25)
- A step was stopped after 10 minutes without news, and a message from you ended a running command
  after 2. Neither happens now.
- When hoocode crashes, its commands no longer run on, and your next message works at once.

### Added: take artefacts with you, and videos (2026-12-25)
- **Save a copy** and **Share** for every artefact: buttons on the open one, and lines in its menu. The
  Mac has its save panel and its own Share menu; the iPhone has the Files app and the share sheet.
  On Linux there is Save a copy.
- **Without the laptop**: a device keeps what it saw last and copies of the newest artefacts (up to 200
  files of 5 MB or less, 100 MB in all), so they open, save and share while the host is away, also
  after the app starts again. A larger file is kept once you open, save or share it. Unpairing the
  iPhone removes all of it.
- **Videos** (mp4, mov, m4v, webm) are artefacts, with those that hoocode's Video tool makes. The
  iPhone plays them in the app, the Mac and Linux in the computer's own player. The approval for one
  says what it costs.

### Fixed: tasks side by side, and the channel sees them (2026-12-25)
- **A task no longer holds up the others.** hoocode starting slowly in one folder (or waiting there for a
  macOS permission) held every task of every channel. Each folder now has its own line.
- **A task waits only for a task it needs**, and says for which one: "Waits for “Draw the plan”".
- **The channel's agent knows its tasks**: the step, what each did last, what it waits for, its last
  words and files. It can look at one more closely.
- **Show activity** says what was done: "Ran the tests", "Committed the changes", "Read plan.md". Lines
  that said only "Ran a command" are gone, and so is the link when there is nothing to tell.
- A task that was stopped before its agent started gets its whole brief when you resume it.
- **"Where is use_default?"** no longer shows on the Mac. It came from the first notification, not from
  the approval.

### Changed: a new icon (2026-12-24)
- hoomate's icon is an **h** that is also an owl. The iPhone has it in light, dark and tinted, the Mac
  icon has the system's tile shape, and the Linux archive has a launcher entry with icons (`share/`).
  The pairing screens and the Linux notifications show it too.
  Every size, colour and format is in `assets/brand`.

### Added: working pages, and more room on the iPhone (2026-12-24)
- **Pages work** on the Mac and the iPhone, as in Inkuno: scripts run, pictures, styles and links to
  other pages of the folder load, and the options have Reload. The iPhone can Share any document,
  and a page there can ask with `confirm` and `prompt`; the Mac's web view leaves those out.
  A page never loads from the internet, and a link to the outside asks before the browser opens. On
  Linux a page still reads as text, with Open in the browser.
- **More room on the iPhone**: the bar at the bottom goes away while you read a page, a document or
  older messages. It comes back at the end, when you scroll back up, or with a tap. A tap on a
  picture does the same.
- Agents are told to put all that a page needs in its folder, and to make it fit a phone.
- Update the host, the desktop app and the iPhone app together: with an older host a page on the
  iPhone comes without its pictures and styles.

### Fixed: made pictures appear, questions wait their turn, screens repaint at once (2026-12-24)
- **Pictures**: a picture an agent makes while working is kept in the channel folder and listed with
  the artefacts: from the Image tool, copied in the shell, or drawn by a script. So are the pages,
  documents and tables that a script writes. Before, they never appeared. The Image tool works in
  the background now (hoocode 1.0.26): a task waits for its picture, which gets a name from what it
  shows.
- **Artefacts show results, not the code behind them**: a page's styles and scripts no longer have
  rows of their own. When code is all that you asked for, it is the result.
- **Documents**: the pictures in a Markdown document show, its links open the web page or the file,
  and a drawing (SVG) draws. Before, both apps showed neither, and an SVG as its source.
  On the desktop a scrolled document no longer covers its title and buttons, a link to a heading
  goes there, and Back from a linked document returns to the one with the link.
- **Chat approvals**: a chat's approvals (the Image tool's among them) reach you as buttons, with
  what it is making named. They count on Home and in Now, and they notify you like a task's.
- **Decline is an answer**: agents are told not to ask again for what you declined, nor to try it
  another way.
- **Two questions at once**: the second waits until you have answered the first. Before, it was
  declined or lost.
- **Your words stay in the box** when they can't be sent yet, for example while an approval waits.
- **Repaint**: the feed and the Artefacts list update the moment the host speaks, with no need to
  type or click first.

### Changed: hoomate v9.2, on the desktop and the iPhone (2026-12-23)
- **Update the host, the desktop app and the iPhone app together.** They speak a new version of the
  protocol. Your groups, channels, tasks and files stay.
- Both apps have the same places in the same order: Home, Chat, Channels, Artefacts. The desktop
  has Scheduled in its sidebar; on the iPhone it is on Home.
- Home shows what waits for you with its answer buttons, what is new, what works now, what runs
  next, and what was decided. The old Home channel is now called General.
- On the iPhone the bar at the top is gone. A bar at the bottom has the places; on a page it has
  Back, what is open, and its options. The round button is Now: what your agents are doing.

### Added: chats, artefacts, schedules and contexts (2026-12-23)
- **Chat**: ask anything without a channel, and get an answer or an artefact. A chat can become a
  channel, and archives itself after a month without a message (Settings, Agents).
- **Artefacts**: every document, table, page and picture your agents made or you added, by day or by
  channel. Each opens at full size. Ask about it, or ask for a change. Rename, move and remove act on
  the real file, links to it follow, and a removed one can be put back.
- **Schedules**: write a time in a channel ("every weekday at 7, make a tech digest"), or use the
  clock. Each run is a task whose result is waiting for you.
- **Context**: see what an agent remembers. Start fresh in one tap; pinned things stay, and
  checkpoints take you back.
- **One box**: Cmd K on the desktop and the pill over the bar on the iPhone ask, find and schedule.
- **Undo** for what you delete, remove, archive or start fresh.
- A new result stays marked until you have looked at it.
- Agents' words show their bold text, lists and links in every bubble.
- CLI: `hoomate chat` starts a chat and `hoomate add` adds files as artefacts.

### Fixed: review fixes for the core, the desktop and the iPhone (2026-12-17)
- A task's earlier plans are no longer repeated each time its session reopens.
- Dropping a folder on a composer says "Folders can't be attached." instead of adding it.
- A reply that is only a code block or a table shows "A code block" or "A table" in its bubble,
  not an empty bubble or the raw text.
- The host and the app say "This app and the host are different versions: update the older one."
  without the version numbers.
- The iPhone's viewer shows 📝 for a Markdown file, the same icon as its Files row.

### Fixed: a reopened task no longer says Closed in the feed (2026-12-17)
- Reopening a task clears the "Closed." line on its result in the channel feed, so the result's
  Close button comes back and the feed shows the task as open again.

### Changed: a laptop that can't be reached says so in plain words (2026-12-17)
- When the iPhone or the Mac can't reach the laptop, the connection line and a failed send say "Can't reach your laptop. Check that hoomate is running and you're on the same network." instead of the system's error text.

### Added: chat bubbles, short replies, file attachments, a Files list and text size (2026-12-17)
- A channel and a task read like a chat on both apps: your words on the right, the agent's on the
  left, with only the time under each. The agent's name no longer shows on its words.
- An agent's reply shows at most five lines, as bullets where it can; More opens the whole reply
  in the Inkuno reader. The worker is asked to keep its replies short.
- A file the agent makes shows as a chip on its words. It opens in the Inkuno reader (pictures,
  Markdown, and HTML pages read as Markdown), with Full size and Close.
- A new 📎 Files row lists every file you sent and every file the agents made, with where it came
  from, whether it went in or came out, and an icon for its kind.
- A task keeps its earlier plans: when a new turn starts, the old plan folds under "Earlier plans",
  closed by default (up to 20).
- Drop files on the composer or a task's reply box to attach them, on the desktop and the iPhone.
- On the desktop, Cmd + / Cmd − / Cmd 0 (Ctrl on Linux and Windows) zoom the whole window in, out
  or back to normal: text, buttons, bubbles, icons, rows and gaps together, the reader's text too.
  With a picture open the same keys still zoom the picture.
- Prototype v6.2 (docs/design/prototype/hoomate-v6.2.html) shows all of this.

### Changed: the Mac and the iPhone show the same words (2026-12-16)
- Both apps now take their words from the shared core: the word on a feed item ("🙋 Needs you",
  "✅ Done", "⏸️ Stopped"), the agent's name and where a line came from, the line under a task
  ("2/3 ›"), the card at the top of a task, the composer's hint, an empty feed, the connection
  line, and who wrote each line of a task's conversation.
- An answered ask now says "🙋 Asked" instead of "Needs you", and folds to one line with what
  came of it, on both apps.
- The Mac shows the state emoji on feed items too, following Appearance › Use emoji for states.
- A stopped task's card says what Resume does, instead of saying you stopped it, since a host
  restart stops tasks too.
- A line of unfolded activity reads "✓ …" in the feed and in a task, on both apps.
- Activity lines no longer show the command that ran, also with Show › Every step: "Ran
  cargo test" reads "Ran the tests", and a failed one adds "(it failed)".
- In Home, a run of activity no longer joins two channels' lines into one fold on the iPhone.

### Added: Back and Forward, and an iPhone keyboard that comes and goes (2026-12-16)
- Desktop: ‹ › in the channel's header (in the task's header while the channel is hidden), or
  Cmd [ and Cmd ] on the Mac (Alt ← and Alt → elsewhere), go back and forward through the
  places you saw: a channel or Home, with the task that was open. A closed or archived place is
  passed over. Hide the channel moves from Cmd ] to Cmd Alt \, next to the other pane keys.
- iPhone: Reply on an item brings the keyboard up with the cursor in the field. When the field
  takes the cursor, the feed scrolls to its newest line. While the field is empty, a keyboard
  button in Send's place hides the keyboard; dragging the feed down hides it too.

### Changed: pictures open in Inkuno's viewer (2026-12-16)
- A picture you sent opens in the same viewer as Inkuno's, on the Mac and the iPhone: fitted,
  never enlarged, with its name and size under it.
- On the desktop, Cmd + and Cmd − zoom (Ctrl on Linux and Windows), Cmd 0 fits again, and the
  wheel or trackpad moves the picture. On the iPhone, pinch zooms and a double tap toggles.
- Bytes that are no picture say so instead of showing an empty pane.

### Added: drag the sidebar and task pane widths on the desktop (2026-12-16)
- Drag the inner edge of the sidebar or of the task or file pane to make it wider or narrower;
  double click the edge to put the default back. Each computer keeps its own widths.
- The sidebar takes 200 to 440 points and the pane 320 to 760; the channel between always
  keeps room for its message box, so a narrow window narrows the panes first.

### Changed: Final answer hides code and steps, prototype v6.1 (2026-12-16)
- Settings › Agents › **Show** replaces "Post to the channel": **Final answer** (the default)
  shows each turn's last words with code and command lines left out, and no tool steps
  (commands run, files changed, plan steps); your own choices ("You approved.") and plain
  notices still show. **Every step** shows everything. The Mac and the iPhone show the same,
  from the shared core.
- A task's in-between words stay back until the worker's turn ends.
- In Final answer, agents are told to answer in a few plain sentences; workers name files
  instead of showing code, and the channel agent says it in words or starts a task.
- Task summaries never carry code. The iPhone task page drops its summary line and shows the
  result on the Done card, as the Mac does. In Final answer, plain notices stand alone on both
  apps instead of folding into "Activity".

### Fixed: the Mac and iPhone show the same things, and stuck tasks recover (2026-12-16)
- The iPhone no longer lists archived groups, and Needs you and Home no longer show asks and
  results from archived channels on either app.
- A device joining while the laptop was busy no longer flashes Offline and reconnects.
- A task can work in another folder than its channel's; the agent is told its folder and asks
  where the work is instead of searching the disk.
- A task whose agent goes quiet for 10 minutes stops and says why; a new message to a task
  quiet for 2 minutes starts it over with that message.

### Changed: plain agent to-dos and no code on the main screens, prototype v6.0 (2026-12-15)
- A task's checklist is now the agent's own plan of 3 to 7 steps in plain words, ticked as it
  goes; commands and file changes fold into **Activity · N steps**.
- Approvals ask in plain words ("Save the plan and notes: OK to change these files?"); the
  command or files are under **Show details**.
- The task view no longer shows its session line; channel ⓘ opens Channel settings, which
  gain a **Description** and **Open in hoocode**. New channels ask for a description too.
- Home shows a morning line (how many need you, are working, stopped, done) from the chosen
  morning hour until noon.
- With **Every step**, each finished step posts once to the channel.
- Closing or starting over a task that waits on you stops its agent; a reply on a task item
  shows in the channel.
- If the model refuses Settings' effort, the task starts on the model's own effort.
- The agents get hoomate's instructions (make a plan, ask in plain words) on hoocode 1.0.15
  and newer; with an older hoocode they come in the task's first message.
- A new end-to-end check runs the real host and hoocode through groups, channels and a task
  on every pull request; the design is in `docs/design/prototype/hoomate-v6.0.html`.

### Added: attach files to a message (2026-12-15)
- 📎 in the channel and task composers on the desktop and the iPhone: pick files (or photos on
  the iPhone), see them as chips with ✕, and send them with or without words. 10 files at
  most, 5 MB together.
- The host keeps them in the channel's folder under `attachments/` and tells the agent where
  they are; the files show as chips under your message, and a picture opens in the viewer.
- `hoomate ask --file PATH` sends files from the command line.
- No hoocode change: its read tool opens the files.

### Changed: closer to the v5 prototype on the desktop and the iPhone (2026-12-15)
- The workstation card shows the host's and hoocode's versions; click it for **Settings ›
  Workstation**.
- New **Settings** pages on the desktop: **General** (open on Home, the last channel, or Needs
  you), **Workstation** and **Keyboard**. The iPhone gets **About**.
- Approvals gain **Ask once per task**: the first risky step asks, the rest of the task runs.
  It needs hoocode 1.0.14 or newer; with an older hoocode it asks for risky steps instead.
- The task view says who started the task, shows the documents so far, and keeps its session
  line under the conversation with a copy button. Its band has **Close task**, ⋯ and ×.
- The channel's folder and session line move under ⓘ in the channel band.
- Search rows show the emoji of each task and channel.
- Text sizes on the desktop: Small 13, Default 14, Large 16.

### Added: read result files in the document viewer (2026-12-14)
- A **Done** item shows a chip for each file the task made. Click or tap it to read the file.
- On the desktop the viewer takes the task pane's place: 📄 and the file name, **Read**,
  **Live** and **Source**, an outline of the headings, **Copy Markdown**, and **Back** (Esc). It
  is Inkuno's own Markdown view, with its figures, tables and formulas.
- On the iPhone the file opens as its own screen with **Read**, **Live**, **Source** and
  **Copy**, drawn by the same Inkuno view.
- The host reads the file for the app that asked: only files inside the channel's folder, up
  to 2 MB, as text. Paths with `..`, and links that lead out of the folder, are refused.
- Protocol 3: the host and the apps must both be this version or newer.

### Added: the v2 iPhone screens and Settings (2026-12-14)
- **Workspace:** 🙋 Needs you comes first, then 🏠 Home, then each group (tap to fold) with its
  channels. Each channel shows its emoji and a line of counts, such as "🙋 1 need you · 🔄 2
  working".
- **Edit:** each group and channel has the Mac's ⋯ menu (rename, change emoji, move up or
  down, move to another group, channel settings, archive or remove), and a swipe renames or
  archives a channel. ＋ New group and ＋ New channel open a sheet with a name, an emoji grid and
  the group. A task's ⋯ menu adds Rename to Stop, Restart, Copy session line, Close and Reopen.
- **Channel feed:** the agent's items, as on the Mac: Needs you with its buttons, Done with the
  result, its file names and Close task, Stopped with Resume or Restart. Items settle in place.
  The Active tray above the composer opens a running task; the ＋ menu picks who decides (let the
  agent decide, just answer, or start a task), and Reply sends a line to one task.
- **Task view:** the task's state, a card for Needs you, Stopped or Done (with the result's file
  names), the progress steps with ✓ ◉ ○ ⊗, and the worker's conversation.
- **Settings (⚙️):** 🖥️ Workstation (host, connection, Pair again), 🗂️ Channels (with each
  channel's name, emoji, group, folder, standing instructions, model and effort, Archive, and
  Restore for archived ones), 🤖 Agents, 🛡️ Approvals and 🔔 Notifications (the laptop's own
  settings, shared with the Mac; Notifications edits the host's ntfy alerts and quiet hours), and
  🎨 Appearance (theme and emoji, on this phone only).

### Added: reorganise the tree (2026-12-14)
- Right-click a sidebar row, or the ⋯ that shows on hover, for its menu. Groups: Rename, Change
  emoji, New channel here, Move up, Move down, Remove group (only when empty). Channels: Rename,
  Change emoji, Channel settings, Move up, Move down, Move to another group, Archive channel.
  Tasks: Rename, Stop, Restart in a new session, Copy session line, Close task or Reopen.
- Rename edits the row in place: Enter saves, Esc cancels. A channel keeps its folder name. A
  task you rename keeps your name: the agent does not rename it again.
- Change emoji opens a grid, with a field for any other emoji.
- Drag a group or a channel to reorder it, or drop a channel on another group.
- ＋ at the bottom of the sidebar, New channel here, ⌘⇧N (Ctrl+Shift+N on Linux) or the palette
  open the New channel sheet (name, emoji, group) and the New group sheet. hoomate makes the
  channel's folder; Settings › Channels changes it.
- An archived channel, or a channel in an archived group, takes no new work and leaves Home,
  Needs you and search until you restore it in Settings › Channels.
- The iPhone library (`hoomate-ffi`) has the same menus and calls for the iPhone app.

### Changed: v2 desktop screens (2026-12-14)
- The sidebar is an emoji tree: 🏠 Home, 🙋 Needs you, groups and channels with their emoji, and
  each open task with its state (🔄 🙋 ⏸️ ✅) under thin guide lines. Closed tasks fold into an
  "N closed" row. ⚙️ Settings in the footer opens Settings.
- A channel opens with its emoji, name and description. Its feed shows each task as a row, and
  asks, results and stops as items with their buttons; an item settles to one line once
  answered. Live tasks sit in an Active tray above the composer, whose menu picks Let the agent
  decide, Just answer or Start a task.
- The task view shows a state card (Needs you, Stopped with Resume or Restart, Done with Close),
  the checklist, the conversation with folded activity, and the session line.
- `hoomate channel add` takes `--emoji`, `--description` and `--group-emoji`, and Settings can
  edit a channel's description. The demo seed uses them.
- Settings › Appearance (emoji or dots for states, tasks in the sidebar, density, text size,
  theme) applies to the new tree.

### Added: Settings on the desktop (2026-12-14)
- **⌘,** (Ctrl+, on Linux) or **hoomate › Settings…** opens a Settings window with
  🗂️ Channels, 🤖 Agents, 🛡️ Approvals, 🔔 Notifications, 🎨 Appearance and About.
- **Channels:** add, rename and archive groups; give groups and channels an emoji; move a channel
  to another group; set its folder, its standing instructions (the folder's `AGENTS.md`), its
  model, reasoning effort and approvals, or leave them on the defaults. Archived groups and
  channels leave the sidebar and can be restored here; a channel with a running task can't be
  archived.
- **Agents:** start tasks without asking, what the channel agent posts, the default model (from
  hoocode's list) and effort, how many tasks run at once on the machine (4; no limit per
  channel), and when idle sessions close.
- **Approvals:** when to ask before commands and file changes, a list of steps the agent is told
  to ask about first, and file access. Settings says plainly that hoocode doesn't enforce the
  list and that file access doesn't limit shell commands.
- **Notifications:** desktop notifications for Needs you, Done, Stopped and Started, with quiet
  hours; the iPhone's ntfy server, topic and quiet hours.
- **Appearance:** theme, emoji or dots for task states, tasks in the sidebar, density and text
  size.
- The host keeps its settings in `~/.hoomate/settings.json`; the old `ntfy` setting in
  `config.json` moves there once.

### Changed: the channel agent runs on hoocode's client tools (2026-12-13)
- The channel's agent now starts, adds to, stops and renames tasks, and posts in the channel,
  through tools hoomate gives it, instead of writing `<task>` and `<reply>` text. It is
  read-only: it can look at the channel's folder but never change it.
- Its questions show in the channel as asks with buttons, one at a time, the recommended
  option first.
- The channel feed shows one item per task event: **Needs you** with its buttons, **Done** with
  the result and the files the task made, **Stopped** with the reason. A failure reads
  "Failed: reason"; the host can go on in the same session or start over. Items settle in place
  once answered.
- **Close** replaces the look-over ask and Mark done. A closed task folds away; Reopen brings
  it back, and a reply sends a Done task back to work.
- There is no limit per channel. At most 4 tasks run at once on the machine; the rest show
  "Queued" and start in order.
- An ask carries a mode: Auto (the agent decides), Answer (it answers without starting a task)
  and Task (start a task at once). The apps send Auto until their new composer lands.
- Protocol version 2; state files from version 1 still load.

### Changed: official GPUI 0.3.0 (2026-12-13)
- **Desktop:** built on Zed's official `gpui` 0.3.0 instead of the `gpui-pre` snapshot, the same
  version as Inkuno. Building from source now needs Rust 1.100.

### Added: a search palette (2026-12-12)
- **Desktop:** Cmd/Ctrl+K opens a palette over the window, as in Inkuno. With nothing typed it
  lists what needs you, the open tasks and the channels. Type to find a channel or task by name,
  or type `>` for commands such as toggling the sidebar, each with its key. Up and Down (or
  Ctrl+P and Ctrl+N) move, Enter opens, Esc closes.
- **iPhone:** a search button on every screen opens the same list as a sheet. Picking a task
  opens it under its channel, so Back lands on the channel.
- One ranking for both, in the shared core (`hoomate_core::palette`).

### Changed: idle hoocode sessions close (2026-12-12)
- A task or channel session that has been idle for 30 minutes (no running turn, no open
  question) is closed, and a folder's `hoocode app-server` stops when none of its sessions is
  open. The next message reopens the same session, with its history.

### Added: channel follow-ups go to the running task (2026-12-12)
- When you add to open work in a channel ("also check parking"), the coordinator now passes your
  words into that task's own session instead of starting a second task. The channel shows a line
  with the task's card. See [docs/sessions.md](docs/sessions.md).

### Added: the channel's session line (2026-12-12)
- **Desktop:** under the ask box, the line that opens the channel coordinator's hoocode session
  in the TUI, with a Copy button.
- **iPhone:** the same line, with Copy, under the tasks in the channel's tasks panel.

### Fixed: desktop crash on Linux (2026-12-12)
- The desktop app no longer crashes on start where it draws its own window buttons (Linux with
  client decorations, such as Hyprland). Fixed in v0.1.2; a test now draws the buttons in both
  themes so it can't come back.

### Changed: sessions are kept and reopened (2026-12-12)
- Each channel now has its own hoocode session for its coordinator. It answers small things,
  hands bigger work to a task, and only reads files. `/task` starts a task at once; `/new`
  starts the channel's session again. See [docs/sessions.md](docs/sessions.md).
- A reply goes to the task's own session. After a host restart, the host reopens that session
  instead of failing, so the task keeps its history.

### Changed: window chrome from Inkuno (2026-12-12)
- **Desktop:** the content runs under a clear title bar on macOS. On Linux, hoomate draws its own
  bar with working minimize, maximize and close buttons, window moves and edge resizing. Icons
  at the ends of the top band toggle the sidebar and the task pane (Shift+Cmd/Ctrl+\). The tree,
  the feed and the thread scroll with a thumb.
- **iPhone:** a left button goes back to all channels from any screen, and a right button opens
  the channel's tasks in a panel. The task thread follows the newest message.

### Added: downloads for Mac and iPhone (2026-12-12)
- Releases attach `Hoomate-macos-arm64.zip` (`Hoomate.app` with the CLI inside, signed ad hoc)
  and `Hoomate-ios-unsigned.ipa` (sign it with your Apple ID to install). CI builds both on a
  PR labelled `ci:macos`.

### Fixed
- The host and the first CLI command no longer race when both write the default config and the
  pairing token on a new laptop.

### Added: hoomate v1 (2026-12-12)
- **The host** (`hoomate host`): keeps the workstation, groups, channels and tasks in
  `~/.hoomate`, starts a hoocode session per task through `hoocode app-server`, turns its
  approval requests into questions with answer buttons, and asks you to look over finished work.
  A Markdown copy of each task is written to `~/.hoomate/tasks/`. Phone alerts through ntfy are
  opt-in. `--demo` runs a scripted worker.
- **The CLI**: `pair`, `channel add`, `ask`, `tree`, `watch` and `service` (a launchd or systemd
  unit for the host).
- **The desktop app** for macOS and Linux: the tree with needs-you counts, a channel's feed with
  task cards, the task pane with its question, thread, reply box and session command, and fast
  keys for all of it.
- **The iPhone app**: the same tree, channels and tasks on the same Rust core, with big answer
  buttons.

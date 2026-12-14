# How conversation maps to hoocode sessions

hoomate talks to hoocode through `hoocode app-server`. This page says which hoocode session
(app-server thread) each message goes to, and why.

## The rule

- **A task has one session.** The worker's session opens when the task starts. Every reply to
  the task goes to the same session: it steers the running turn, or starts the next turn when
  the session is idle.
- **A channel has one session.** It belongs to the channel's coordinator. What you ask in a
  channel goes there. The coordinator answers small things itself and hands bigger work to a
  new task.
- **A message never starts a session by itself.** Only a new task or a new channel does.
- **Sessions survive a host restart.** The host stores each session's thread id (the task's
  `session.thread`, the channel's `session.thread`) and reopens it with `thread/resume`. A reply
  to a task that stopped when the host restarted goes on in the same session, with its history.
- **Idle sessions close.** A session with no running turn and no open question, unused for 30
  minutes, is closed (`thread/unsubscribe`), and a folder's `hoocode app-server` stops once none
  of its sessions is open. The next message reopens the session with `thread/resume`, as after
  a restart, so its history stays. This keeps a laptop with many old tasks light.
- **If hoocode cannot reopen a session,** the host starts a new one and says so in the task or
  the channel: "Could not reopen the earlier session, so this is a new one." Nothing is lost
  silently.

## The channel's coordinator

- It gets a short `<context>` block before each ask: the channel's open tasks (up to 15, newest
  first), with id, state and summary. So it knows what is already running, without a copy of the
  chat.
- It runs in a read-only sandbox with approvals on request, and the host declines every
  approval it asks for, so it can read the channel's folder but never change it. Work that
  changes files goes to a task.
- It acts through five client tools that hoomate declares on `thread/start` and `thread/resume`
  (hoocode keeps them in memory only, so a resume passes them again):
  - `task_start {title, brief}` starts a task. With "Start tasks without asking" off, it first
    asks you with its question tool: "Start a task" or "Just answer".
  - `task_message {task_id, text}` adds your words to open work ("also check parking"): they go
    into that task's own session, or into its brief while it waits in line.
  - `task_stop {task_id}` and `task_rename {task_id, title}`.
  - `channel_post {text}` posts a line in the channel.
  A tool call that names a task outside this channel fails and the agent is told why.
- Its questions (`item/tool/requestUserInput`, which hoomate declares at `initialize`) show in
  the channel as one ask item at a time, with a button per option and the recommended one first.
- `/task <what>` skips the coordinator and starts a task at once.
- `/new` forgets the channel's session; the next ask starts a fresh one.
- The apps show the line that opens the channel's session in the hoocode TUI, with a Copy
  button: on desktop under the ask box, on iPhone under the tasks in the tasks panel.

## The channel feed

Every task event becomes one item in the channel: **Needs you** with its buttons, **Done** with
its result and the files it made or chose, **Stopped** with the reason (a failure reads
"Failed: reason"). When the event is over the item settles in place ("You chose Approve.");
nothing else about a task's progress is posted. A Done task has Close, which folds it away;
Reopen brings it back, and a reply sends it back to work.

## The queue

There is no limit per channel. At most 4 tasks run at once on the machine; the rest show as
Working with "Queued" and start in order as slots free ("Starting" once their turn begins). Only running tasks take a slot:
a task that needs you, a stopped task and the channel agents do not.

## What we took from hoobot, and what we did not

hoobot keeps one app-server thread per chat space, which works well for a conversation.

Good, and kept:

- Resume one thread instead of a thread per message, and steer a running turn with a new
  message.
- A bounded catch-up before each turn (hoobot sends the chat messages since the bot last spoke).
- A link store that survives restarts, and a command to start fresh (`!new`).

Not a fit for hoomate, and changed:

- One thread per space puts unrelated asks into one long context. hoomate gives each piece of
  work its own task session, and keeps the channel session for talk and triage.
- One thread per space runs one thing at a time, and a long job blocks the conversation.
  hoomate runs tasks side by side, and the channel stays free to talk.
- hoobot's catch-up replays chat between several people. hoomate has one person, so the
  catch-up is the state of the channel's tasks instead.
- When a resume fails, hoobot starts over with only a short note. hoomate also starts over, but
  the task's own thread in hoomate still holds the history and says that the session is new.

## Not yet

- Settings for the run limit and "Start tasks without asking" in the apps (the host has both,
  with 4 and on as defaults).

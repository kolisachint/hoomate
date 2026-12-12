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
- It may read files in the channel's folder, but never change them. Its approval requests are
  declined. Work that changes files goes to a task.
- To hand work over it writes `<task title="…">brief</task>`. The host turns each block into a
  task and shows the coordinator's other words in the channel.
- When you add to work that is already open ("also check parking"), it writes
  `<reply task="ID">words</reply>`. The host sends the words into that task's own session, as a
  reply would, and shows a line with the task's card in the channel. An id it cannot name in
  this channel starts a new task with the words, so nothing is dropped.
- `/task <what>` skips the coordinator and starts a task at once.
- `/new` forgets the channel's session; the next ask starts a fresh one.
- The apps show the line that opens the channel's session in the hoocode TUI, with a Copy
  button: on desktop under the ask box, on iPhone under the tasks in the tasks panel.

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

- Unloading idle sessions (hoobot unloads after 30 minutes). hoocode keeps them cheap enough for
  now.
- Sending a follow-up in the channel into an existing task. For now, reply in the task.

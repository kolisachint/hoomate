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
- **A chat has one session.** Its agent answers, and may write files in the chat's own folder. It
  starts no tasks.
- **A message never starts a session by itself.** Only a new task, channel or chat does, and a
  changed context (below).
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

## How a running task is

The host decides it, so every app says the same (`Task.work` in the protocol).

- **Working**: hoocode sent something in the last minute, or its command uses the computer.
- **Quiet**: nothing new for a minute, and hoocode still says that the turn runs. A long build or a
  download looks like this, for as long as it takes. hoomate never stops a task for being quiet.
- **May be stuck**: hoocode doesn't answer; it says twice that nothing runs; the model said nothing for
  10 minutes; or a command ran for 30 minutes without using the computer. The host tells you once.
- **Needs you**: an approval, a question, or a folder that the system has to open first.
- **Not connected**: only the app can know this. It shows how things were, and when.

hoocode sends an event when a step begins and when it ends, and nothing in between. So after 45
seconds of silence the host asks it (`thread/read`), and looks whether the processes it started use
any time. Time that the laptop slept doesn't count.

**Check** asks at once. **Retry this step** stops the step and lets the agent go on from there, in the same
session. When hoocode itself died, what its commands left running is ended, the task says that its
agent quit, and your next message starts it again. A message to a task whose command runs waits for
that command; it no longer ends it.

The times under a task are its own ("8 min so far"), with what the last runs of its schedule took, or
the pace of its plan so far.

## The context

The host keeps the list of what a channel's or a chat's agent remembers: what you said with the
answer, tasks, and artefacts. You can pin things in it, take things out, start fresh, and go back to
a checkpoint.

hoocode's session holds the conversation itself, and it can't forget one part. So when you change
the list, the host lets the session go, and your next message opens a new one that is first told
what is left, as text. Your messages in the feed never change. A task keeps its own session: the
channel's context does not touch it.

## The channel's coordinator

- It gets a short `<context>` block before each ask: the channel's open tasks (up to 15, newest
  first), with id, state, step, what each did last and when, its last words, what it waits for and
  its files (core `told`). So it knows what is running, without a copy of the chat.
- It runs in a read-only sandbox with approvals on request, and the host declines every
  approval it asks for, so it can read the channel's folder but never change it. Work that
  changes files goes to a task. A chat's agent is different: it runs workspace-write in the
  chat's folder, and its approvals go to the person like a task's. Words typed in the chat
  while an approval waits are refused (starting fresh still clears the ask).
- It acts through six client tools that hoomate declares on `thread/start` and `thread/resume`
  (hoocode keeps them in memory only, so a resume passes them again):
  - `task_start {title, brief, folder?, after?}` starts a task. With "Start tasks without asking" off,
    it first asks you with its question tool: "Start a task" or "Just answer". `after` names tasks of
    the channel that have to be done first.
  - `task_look {task_id}` gives more on one task: its plan, what happened, its last words.
  - `task_message {task_id, text}` adds your words to open work ("also check parking"): they go
    into that task's own session, or into its brief while it waits in line.
  - `task_stop {task_id}` and `task_rename {task_id, title}`.
  - `channel_post {text}` posts a line in the channel.
  A tool call that names a task outside this channel fails and the agent is told why.
- Its questions (`item/tool/requestUserInput`, which hoomate declares at `initialize`) show in
  the channel as one ask item at a time, with a button per option and the recommended one first.
- `/task <what>` skips the coordinator and starts a task at once.
- "Start fresh" (or `/new`) clears its context and keeps a checkpoint.
- A channel's settings show the line that opens its session in the hoocode TUI, with a Copy button.

## The channel feed

A task has one card in the channel, and the card changes in place: at work with its steps, a question
with its buttons, stopped with the reason ("Failed: reason" for a failure), or its result with the
artefacts it made. A reply to a finished task sends it back to work.

## The queue

There is no limit per channel: tasks run side by side. At most 4 run at once on the machine; the rest
show "Waits for a free place" and start in order as slots free ("Starting" once their turn begins).
Only running tasks take a slot: a task that needs you, a stopped task and the channel agents do not.

A task that the channel's agent started `after` another one waits for it and says so ("Waits for “Read
the prices”"). It starts by itself when that one is done, and is told what came of it. Stop it and
resume it to let it go without the other one.

A worker is told which tasks work in its folder already, so that it leaves their files alone and does
other work while they hold a lock (two builds in one folder run one after the other, whatever hoomate
does).

The engine has one thread per folder. A call to hoocode can take a minute (it starts there, or macOS
asks for a permission), and then only that folder's tasks wait.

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

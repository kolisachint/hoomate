//! What the host does with what people say and what workers do.
//!
//! Every channel has its own conversation, the coordinator: one hoocode session, kept for the
//! channel's life, that answers in the channel and hands real work to tasks by writing
//! `<task title="…">brief</task>`, or passes a follow-up to a task already running by writing
//! `<reply task="ID">words</reply>`. Every task has its own worker session, kept for the task's
//! life.
//! A message never starts a session of its own: it goes into the conversation's session, which
//! the engine opens the first time and reopens after a restart (see `docs/sessions.md`).
//!
//! Each coordinator turn carries a short context block with the channel's open tasks and where
//! they stand, so the coordinator knows what the workers did since it last spoke. In a channel,
//! `/task …` starts a task without asking the coordinator and `/new` starts a fresh coordinator
//! session. A worker's question becomes the task's ask, shown with answer buttons in every
//! client; a finished turn asks you to look it over.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use hoomate_engine::{
    DECLINE, EngineEvent, REOPEN_FAILED, Role, TaskBrief, channel_key, channel_of,
};
use hoomate_protocol::{
    Ask, AskKind, AskOption, Author, Change, Channel, ClientMessage, Group, Message, OptionStyle,
    Place, Task, TaskState, Workstation,
};

use crate::alert::Alerts;
use crate::store::Store;

/// Work for the engine thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineCmd {
    /// One turn for a conversation (a task's worker or a channel's coordinator).
    Turn(TaskBrief),
    Answer {
        task_id: String,
        ask_id: String,
        option_id: String,
    },
    Stop {
        task_id: String,
    },
    /// Let go of a conversation's session (`/new`).
    Forget {
        task_id: String,
    },
}

/// The answer id that closes a task from its review ask.
pub const MARK_DONE: &str = "done";

pub struct Host {
    pub store: Store,
    engine: Sender<EngineCmd>,
    alerts: Box<dyn Alerts>,
    clock: Box<dyn Fn() -> i64 + Send>,
    /// Where channels made without a folder get one, and where the task mirror goes.
    channels_dir: Option<PathBuf>,
    tasks_dir: Option<PathBuf>,
}

impl Host {
    pub fn new(
        store: Store,
        engine: Sender<EngineCmd>,
        alerts: Box<dyn Alerts>,
        clock: Box<dyn Fn() -> i64 + Send>,
    ) -> Host {
        Host {
            store,
            engine,
            alerts,
            clock,
            channels_dir: None,
            tasks_dir: None,
        }
    }

    pub fn with_dirs(mut self, channels: PathBuf, tasks: PathBuf) -> Host {
        self.channels_dir = Some(channels);
        self.tasks_dir = Some(tasks);
        self
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    /// First run: the workstation and the home channel. After a restart: tasks whose turn was
    /// lost are marked stopped; a reply reopens the same session and goes on.
    pub fn boot(&mut self, name: &str) {
        if self.store.ws.workstation.is_none() {
            self.store.commit(Change::Workstation {
                workstation: Workstation {
                    id: "w1".into(),
                    name: name.into(),
                },
            });
        }
        if self.store.ws.home().is_none() {
            let id = self.store.id("c");
            let folder = self.folder_for("Home");
            self.store.commit(Change::Channel {
                channel: Channel {
                    id: id.clone(),
                    group_id: String::new(),
                    name: "Home".into(),
                    folder,
                    home: true,
                    session: None,
                },
            });
            self.say(
                Place::Channel(id),
                Author::Coordinator,
                "Hi, I'm hoomate. Ask me anything here. I answer small things myself and hand real \
                 work to a task you can follow on its own. Type /task to start one yourself, or \
                 /new for a fresh conversation. Add a channel for each area of your life or work \
                 so each gets its own folder.",
                None,
            );
        }
        let lost: Vec<Task> = self
            .store
            .ws
            .tasks()
            .iter()
            .filter(|t| {
                t.state == TaskState::Working
                    || matches!(&t.ask, Some(a) if a.kind == AskKind::Approval)
            })
            .cloned()
            .collect();
        for mut t in lost {
            t.state = TaskState::Stopped;
            t.ask = None;
            self.activity(
                &t.id,
                "The host restarted, so this worker stopped. Reply and it goes on in the same session.",
            );
            self.put(t);
        }
    }

    fn folder_for(&self, name: &str) -> String {
        let Some(dir) = &self.channels_dir else {
            return format!("/tmp/hoomate/{}", slug(name));
        };
        let path = dir.join(slug(name));
        let _ = std::fs::create_dir_all(&path);
        path.to_string_lossy().into_owned()
    }

    // ---- writes -------------------------------------------------------------------------

    fn say(&mut self, place: Place, author: Author, text: &str, task_id: Option<&str>) {
        let id = self.store.id("m");
        let message = Message {
            id,
            author,
            text: text.into(),
            at: self.now(),
            task_id: task_id.map(str::to_string),
        };
        self.store.commit(Change::Message { place, message });
    }

    fn activity(&mut self, task_id: &str, text: &str) {
        self.say(Place::Task(task_id.into()), Author::Activity, text, None);
    }

    fn put(&mut self, mut task: Task) {
        task.updated_at = self.now();
        self.store.commit(Change::Task { task: task.clone() });
        if let Some(dir) = &self.tasks_dir {
            let channel = self
                .store
                .ws
                .channel(&task.channel_id)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            crate::mirror::write(
                dir,
                &task,
                &channel,
                self.store.ws.messages(&Place::Task(task.id.clone())),
            );
        }
    }

    fn engine(&self, cmd: EngineCmd) {
        let _ = self.engine.send(cmd);
    }

    fn task(&self, id: &str) -> Option<Task> {
        self.store.ws.task(id).cloned()
    }

    // ---- from clients -------------------------------------------------------------------

    pub fn client(&mut self, m: ClientMessage) {
        match m {
            ClientMessage::Ask {
                channel_id,
                text,
                task_id: None,
            } => self.ask(&channel_id, &text),
            ClientMessage::Ask {
                text,
                task_id: Some(task_id),
                ..
            }
            | ClientMessage::Reply { task_id, text } => self.reply(&task_id, &text, Author::You),
            ClientMessage::Answer {
                task_id,
                ask_id,
                option_id,
            } => self.answer(&task_id, &ask_id, &option_id),
            ClientMessage::MarkDone { task_id } => self.mark_done(&task_id),
            ClientMessage::Stop { task_id } => {
                if let Some(mut t) = self.task(&task_id)
                    && t.state != TaskState::Done
                {
                    self.engine(EngineCmd::Stop {
                        task_id: task_id.clone(),
                    });
                    t.state = TaskState::Stopped;
                    t.ask = None;
                    self.activity(&task_id, "You stopped this task.");
                    self.put(t);
                }
            }
            ClientMessage::AddChannel {
                group,
                name,
                folder,
            } => self.add_channel(&group, &name, folder.as_deref()),
            ClientMessage::Hello { .. } | ClientMessage::Ping => {}
        }
    }

    fn ask(&mut self, channel_id: &str, text: &str) {
        let text = text.trim();
        let Some(channel) = self.store.ws.channel(channel_id).cloned() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.say(Place::Channel(channel.id.clone()), Author::You, text, None);
        if text == "/new" {
            self.engine(EngineCmd::Forget {
                task_id: channel_key(&channel.id),
            });
            let id = channel.id.clone();
            self.store.commit(Change::Channel {
                channel: Channel {
                    session: None,
                    ..channel
                },
            });
            self.say(
                Place::Channel(id),
                Author::Activity,
                "Started a fresh conversation. Tasks keep their own sessions.",
                None,
            );
            return;
        }
        if let Some(rest) = text.strip_prefix("/task") {
            let rest = rest.trim();
            if !rest.is_empty() {
                self.start_task(&channel, &title_of(rest), rest, Author::You, None);
            }
            return;
        }
        let prompt = format!("{}\n\n{text}", self.context(&channel.id));
        self.engine(EngineCmd::Turn(TaskBrief {
            task_id: channel_key(&channel.id),
            title: channel.name.clone(),
            folder: channel.folder.clone(),
            prompt,
            role: Role::Coordinator,
            resume: channel.session.as_ref().map(|s| s.thread.clone()),
        }));
    }

    /// What the coordinator should know before each turn: the channel's open tasks.
    fn context(&self, channel_id: &str) -> String {
        let mut tasks: Vec<&Task> = self
            .store
            .ws
            .tasks()
            .iter()
            .filter(|t| t.channel_id == channel_id && t.state != TaskState::Done)
            .collect();
        tasks.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
        let mut out = String::from("<context>\n");
        if tasks.is_empty() {
            out.push_str("This channel has no open tasks.\n");
        } else {
            out.push_str("Open tasks in this channel, newest first:\n");
            for t in tasks.iter().take(15) {
                out.push_str(&format!("- [{}] {} ({})", t.id, t.title, t.state.label()));
                if !t.summary.is_empty() {
                    out.push_str(&format!(": {}", t.summary));
                }
                out.push('\n');
            }
            out.push_str(REPLY_HINT);
            out.push('\n');
        }
        out.push_str("</context>");
        out
    }

    /// A task with its own worker session, in `channel`, started with `prompt` (the person's
    /// words, or the coordinator's brief).
    /// Starts a task and tells the channel, with the task's card. `note` is the line that carries
    /// the card: the coordinator's own words when it handed over one task, else a plain one.
    fn start_task(
        &mut self,
        channel: &Channel,
        title: &str,
        prompt: &str,
        author: Author,
        note: Option<&str>,
    ) {
        let task_id = self.store.id("t");
        let now = self.now();
        let task = Task {
            id: task_id.clone(),
            channel_id: channel.id.clone(),
            title: title.to_string(),
            state: TaskState::Working,
            summary: "Starting a worker.".into(),
            ask: None,
            steps: Vec::new(),
            session: None,
            created_at: now,
            updated_at: now,
        };
        self.say(Place::Task(task_id.clone()), author, prompt, None);
        self.put(task);
        self.say(
            Place::Channel(channel.id.clone()),
            Author::Coordinator,
            &note
                .map(str::to_string)
                .unwrap_or_else(|| format!("I started a task for this: {title}.")),
            Some(&task_id),
        );
        self.engine(EngineCmd::Turn(TaskBrief {
            task_id,
            title: title.to_string(),
            folder: channel.folder.clone(),
            prompt: prompt.to_string(),
            role: Role::Worker,
            resume: None,
        }));
    }

    /// Words for a task's session: the person's reply, or a follow-up the coordinator passes on.
    fn reply(&mut self, task_id: &str, text: &str, author: Author) {
        let text = text.trim();
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.say(Place::Task(t.id.clone()), author, text, None);
        // A reply answers a question or a review; an approval still needs its buttons.
        if matches!(&t.ask, Some(a) if a.kind != AskKind::Approval) {
            t.ask = None;
        }
        if t.ask.is_none() {
            t.state = TaskState::Working;
        }
        let folder = self
            .store
            .ws
            .channel(&t.channel_id)
            .map(|c| c.folder.clone())
            .unwrap_or_default();
        let brief = TaskBrief {
            task_id: t.id.clone(),
            title: t.title.clone(),
            folder,
            prompt: text.into(),
            role: Role::Worker,
            resume: t
                .session
                .as_ref()
                .map(|s| s.thread.clone())
                .filter(|th| !th.is_empty()),
        };
        self.put(t);
        self.engine(EngineCmd::Turn(brief));
    }

    /// The coordinator passes `text` to a task in its channel. A task it cannot name (another
    /// channel's, or made up) gets a new task, so the words are never dropped.
    fn follow_up(&mut self, channel: &Channel, task_id: &str, text: &str, note: Option<&str>) {
        let Some(t) = self.task(task_id).filter(|t| t.channel_id == channel.id) else {
            self.start_task(channel, &title_of(text), text, Author::Coordinator, note);
            return;
        };
        self.reply(&t.id, text, Author::Coordinator);
        self.say(
            Place::Channel(channel.id.clone()),
            Author::Coordinator,
            &note
                .map(str::to_string)
                .unwrap_or_else(|| format!("I passed that to the task: {}.", t.title)),
            Some(&t.id),
        );
    }

    fn answer(&mut self, task_id: &str, ask_id: &str, option_id: &str) {
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        let Some(ask) = t.ask.clone().filter(|a| a.id == ask_id) else {
            return; // Answered already, maybe from another device.
        };
        let Some(option) = ask.options.iter().find(|o| o.id == option_id) else {
            return;
        };
        if ask.kind == AskKind::Review && option_id == MARK_DONE {
            self.mark_done(task_id);
            return;
        }
        self.activity(task_id, &format!("You chose {}.", option.label));
        t.ask = None;
        t.state = TaskState::Working;
        self.put(t);
        self.engine(EngineCmd::Answer {
            task_id: task_id.into(),
            ask_id: ask_id.into(),
            option_id: option_id.into(),
        });
    }

    fn mark_done(&mut self, task_id: &str) {
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        if t.state == TaskState::Done {
            return;
        }
        if t.state == TaskState::Working {
            self.engine(EngineCmd::Stop {
                task_id: task_id.into(),
            });
        }
        t.state = TaskState::Done;
        t.ask = None;
        self.activity(task_id, "You marked this done.");
        self.put(t);
    }

    fn add_channel(&mut self, group: &str, name: &str, folder: Option<&str>) {
        let (group, name) = (group.trim(), name.trim());
        if group.is_empty() || name.is_empty() {
            return;
        }
        let group_id = match self
            .store
            .ws
            .groups
            .iter()
            .find(|g| g.name.eq_ignore_ascii_case(group))
        {
            Some(g) => g.id.clone(),
            None => {
                let id = self.store.id("g");
                self.store.commit(Change::Group {
                    group: Group {
                        id: id.clone(),
                        name: group.into(),
                    },
                });
                id
            }
        };
        if self
            .store
            .ws
            .channels_in(&group_id)
            .any(|c| c.name.eq_ignore_ascii_case(name))
        {
            return;
        }
        let folder = match folder.map(str::trim).filter(|f| !f.is_empty()) {
            Some(f) => {
                let path = crate::config::expand_home(f);
                let _ = std::fs::create_dir_all(&path);
                path.to_string_lossy().into_owned()
            }
            None => self.folder_for(&format!("{group}-{name}")),
        };
        let id = self.store.id("c");
        self.store.commit(Change::Channel {
            channel: Channel {
                id: id.clone(),
                group_id,
                name: name.into(),
                folder: folder.clone(),
                home: false,
                session: None,
            },
        });
        self.say(
            Place::Channel(id),
            Author::Coordinator,
            &format!("This channel works in {folder}. Tell me what you want done here."),
            None,
        );
    }

    // ---- from workers -------------------------------------------------------------------

    pub fn engine_event(&mut self, e: EngineEvent) {
        let key = match &e {
            EngineEvent::Started { task_id, .. }
            | EngineEvent::Said { task_id, .. }
            | EngineEvent::Did { task_id, .. }
            | EngineEvent::Asks { task_id, .. }
            | EngineEvent::AskSettled { task_id, .. }
            | EngineEvent::Finished { task_id, .. } => task_id.clone(),
        };
        if let Some(channel) = channel_of(&key) {
            let channel = channel.to_string();
            self.coordinator_event(&channel, e);
            return;
        }
        match e {
            EngineEvent::Started { task_id, session } => {
                if let Some(mut t) = self.task(&task_id) {
                    t.session = Some(session);
                    if t.summary == "Starting a worker." {
                        t.summary = "Working on it.".into();
                    }
                    self.put(t);
                }
            }
            EngineEvent::Said { task_id, text } => {
                if let Some(mut t) = self.task(&task_id) {
                    self.say(Place::Task(task_id.clone()), Author::Worker, &text, None);
                    t.summary = summary_of(&text);
                    self.put(t);
                }
            }
            EngineEvent::Did { task_id, text } => {
                if let Some(mut t) = self.task(&task_id) {
                    self.activity(&task_id, &text);
                    t.steps.push(hoomate_protocol::Step { text, done: true });
                    let keep = t.steps.len().saturating_sub(50);
                    t.steps.drain(..keep);
                    self.put(t);
                }
            }
            EngineEvent::Asks { task_id, ask } => {
                if let Some(t) = self.task(&task_id)
                    && t.state != TaskState::Done
                {
                    self.waits(t, ask);
                }
            }
            EngineEvent::AskSettled { task_id, ask_id } => {
                if let Some(mut t) = self.task(&task_id)
                    && t.ask.as_ref().is_some_and(|a| a.id == ask_id)
                {
                    t.ask = None;
                    t.state = TaskState::Working;
                    self.put(t);
                }
            }
            EngineEvent::Finished { task_id, result } => {
                let Some(mut t) = self.task(&task_id) else {
                    return;
                };
                if matches!(t.state, TaskState::Done | TaskState::Stopped) {
                    return;
                }
                match result {
                    Ok(()) => {
                        let id = self.store.id("a");
                        let ask = Ask {
                            id,
                            kind: AskKind::Review,
                            question: "Ready for you to look over.".into(),
                            detail: String::new(),
                            options: vec![AskOption {
                                id: MARK_DONE.into(),
                                label: "Mark done".into(),
                                style: OptionStyle::Primary,
                            }],
                        };
                        self.waits(t, ask);
                    }
                    Err(reason) => {
                        self.activity(&task_id, &format!("Stopped: {reason}."));
                        t.state = TaskState::Stopped;
                        t.ask = None;
                        self.put(t);
                    }
                }
            }
        }
    }

    /// What a channel's coordinator did: its words go to the channel, its tasks start.
    fn coordinator_event(&mut self, channel_id: &str, e: EngineEvent) {
        let Some(channel) = self.store.ws.channel(channel_id).cloned() else {
            return;
        };
        let place = Place::Channel(channel.id.clone());
        match e {
            EngineEvent::Started { session, .. } => {
                self.store.commit(Change::Channel {
                    channel: Channel {
                        session: Some(session),
                        ..channel
                    },
                });
            }
            EngineEvent::Said { text, .. } => {
                let (words, blocks) = split_blocks(&text);
                // One hand-over: the coordinator's words carry the task's card, so the channel
                // gets one line, not two that say the same.
                let one = blocks.len() == 1 && !words.is_empty();
                if !words.is_empty() && !one {
                    self.say(place.clone(), Author::Coordinator, &words, None);
                }
                let note = one.then_some(words.as_str());
                for block in blocks {
                    match block {
                        Block::Task { title, brief } => {
                            let title = if title.is_empty() {
                                title_of(&brief)
                            } else {
                                cut(&title, 60)
                            };
                            self.start_task(&channel, &title, &brief, Author::Coordinator, note);
                        }
                        Block::Reply { task, text } => {
                            self.follow_up(&channel, &task, &text, note);
                        }
                    }
                }
            }
            EngineEvent::Did { text, .. } => {
                // The coordinator's reading is noise in the channel; its trouble is not.
                if text == REOPEN_FAILED || text.starts_with("Error:") {
                    self.say(place, Author::Activity, &text, None);
                }
            }
            EngineEvent::Asks { task_id, ask } => {
                // The coordinator only reads and talks: changes are a task's work.
                self.engine(EngineCmd::Answer {
                    task_id,
                    ask_id: ask.id,
                    option_id: DECLINE.into(),
                });
                self.say(
                    place,
                    Author::Activity,
                    &format!(
                        "The coordinator asked \"{}\" and I said no: it only reads. Changes go to a task.",
                        ask.question
                    ),
                    None,
                );
            }
            EngineEvent::AskSettled { .. } => {}
            EngineEvent::Finished { result, .. } => {
                if let Err(reason) = result
                    && reason != "stopped"
                {
                    self.say(
                        place,
                        Author::Activity,
                        &format!("I could not answer: {reason}."),
                        None,
                    );
                }
            }
        }
    }

    /// An engine call failed (hoocode missing, a crashed server).
    pub fn engine_failed(&mut self, task_id: &str, error: &str) {
        if let Some(channel) = channel_of(task_id) {
            if self.store.ws.channel(channel).is_some() {
                self.say(
                    Place::Channel(channel.to_string()),
                    Author::Activity,
                    &format!("I could not reach hoocode: {error}"),
                    None,
                );
            }
            return;
        }
        if let Some(mut t) = self.task(task_id) {
            self.activity(task_id, &format!("The worker could not go on: {error}"));
            t.state = TaskState::Stopped;
            t.ask = None;
            self.put(t);
        }
    }

    fn waits(&mut self, mut t: Task, ask: Ask) {
        let line = match ask.kind {
            AskKind::Review => format!("{} is ready for you.", t.title),
            _ => format!("{} needs you: {}", t.title, ask.question),
        };
        self.alerts.needs_you(&t.title, &ask.question);
        t.ask = Some(ask);
        t.state = TaskState::NeedsYou;
        let (channel, id) = (t.channel_id.clone(), t.id.clone());
        self.put(t);
        self.say(
            Place::Channel(channel),
            Author::Coordinator,
            &line,
            Some(&id),
        );
    }
}

/// A task's title: the first line of what was asked, cut at a word near 60 characters.
pub fn title_of(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    cut(line, 60)
}

/// Told to the coordinator, with the open tasks, before each ask.
const REPLY_HINT: &str = "To add to one of these tasks while it runs, write \
<reply task=\"ID\">what the worker needs to know</reply> instead of starting a new task.";

/// What the coordinator hands on, out of its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// `<task title="…">brief</task>`: start a task.
    Task { title: String, brief: String },
    /// `<reply task="ID">words</reply>`: pass a follow-up to a task already running.
    Reply { task: String, text: String },
}

/// Splits a coordinator's message into its words for the person and the blocks it hands on:
/// each `<task title="…">brief</task>` and `<reply task="ID">words</reply>`, in order (an
/// unclosed one runs to the end).
pub fn split_blocks(text: &str) -> (String, Vec<Block>) {
    let mut words = String::new();
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        let tag = ["task", "reply"].into_iter().find(|name| {
            rest[at + 1..]
                .strip_prefix(name)
                // `<tasks>` or `<taskbar` are not our tags.
                .is_some_and(|after| after.starts_with([' ', '>', '\n', '\t']))
        });
        let Some(name) = tag else {
            words.push_str(&rest[..at + 1]);
            rest = &rest[at + 1..];
            continue;
        };
        words.push_str(&rest[..at]);
        let after = &rest[at + 1 + name.len()..];
        let Some(close) = after.find('>') else {
            rest = "";
            break;
        };
        let attrs = &after[..close];
        let body = &after[close + 1..];
        let end = format!("</{name}>");
        let (inner, next) = match body.find(&end) {
            Some(e) => (&body[..e], &body[e + end.len()..]),
            None => (body, ""),
        };
        let inner = inner.trim();
        if name == "task" {
            let title = attr(attrs, "title");
            if !inner.is_empty() || !title.is_empty() {
                let brief = if inner.is_empty() { &title } else { inner };
                blocks.push(Block::Task {
                    brief: brief.to_string(),
                    title,
                });
            }
        } else {
            let task = attr(attrs, "task");
            if !inner.is_empty() {
                blocks.push(Block::Reply {
                    task,
                    text: inner.to_string(),
                });
            }
        }
        rest = next;
    }
    words.push_str(rest);
    let words = words
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    (words.trim().to_string(), blocks)
}

/// The value of `name=` in a tag's attributes, quoted or bare.
fn attr(attrs: &str, name: &str) -> String {
    let key = format!("{name}=");
    let mut from = 0;
    // `title=` must not match inside `subtitle=`.
    while let Some(i) = attrs[from..].find(&key) {
        let at = from + i;
        if at == 0 || attrs[..at].ends_with(char::is_whitespace) {
            let v = attrs[at + key.len()..].trim_start();
            let v = match v.chars().next() {
                Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or(""),
                _ => v.split_whitespace().next().unwrap_or(""),
            };
            return v.trim().to_string();
        }
        from = at + key.len();
    }
    String::new()
}

fn summary_of(text: &str) -> String {
    let para = text.split("\n\n").next().unwrap_or("").replace('\n', " ");
    cut(para.trim(), 160)
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max).collect();
    let at = head
        .rfind(' ')
        .filter(|&i| i > max / 2)
        .unwrap_or(head.len());
    format!(
        "{}…",
        head[..at].trim_end_matches([',', '.', ';', ':', ' '])
    )
}

/// A folder name from a channel name.
pub fn slug(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let s = s
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if s.is_empty() { "channel".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alert::Silent;
    use hoomate_protocol::SessionRef;
    use std::sync::mpsc;

    fn host() -> (Host, mpsc::Receiver<EngineCmd>) {
        let (tx, rx) = mpsc::channel();
        let mut h = Host::new(Store::in_memory(), tx, Box::new(Silent), Box::new(|| 1000));
        h.boot("laptop");
        (h, rx)
    }

    fn home(h: &Host) -> String {
        h.store.ws.home().unwrap().id.clone()
    }

    #[test]
    fn boot_makes_the_home_channel_once() {
        let (mut h, _) = host();
        assert_eq!(h.store.ws.workstation.as_ref().unwrap().name, "laptop");
        let c = home(&h);
        h.boot("laptop");
        assert_eq!(h.store.ws.channels.len(), 1);
        assert_eq!(h.store.ws.messages(&Place::Channel(c)).len(), 1);
    }

    fn turn(eng: &mpsc::Receiver<EngineCmd>) -> TaskBrief {
        match eng.try_recv() {
            Ok(EngineCmd::Turn(b)) => b,
            other => panic!("expected a turn, got {other:?}"),
        }
    }

    fn ask(h: &mut Host, channel: &str, text: &str) {
        h.client(ClientMessage::Ask {
            channel_id: channel.into(),
            text: text.into(),
            task_id: None,
        });
    }

    fn session(id: &str, thread: &str) -> SessionRef {
        SessionRef {
            id: id.into(),
            cwd: "/w".into(),
            thread: thread.into(),
        }
    }

    #[test]
    fn an_ask_goes_to_the_channels_own_session_and_reopens_it() {
        let (mut h, eng) = host();
        let c = home(&h);
        ask(&mut h, &c, "What is on this week?");
        let b = turn(&eng);
        assert_eq!(b.task_id, channel_key(&c));
        assert_eq!(b.role, Role::Coordinator);
        assert_eq!(b.resume, None);
        assert!(
            b.prompt
                .starts_with("<context>\nThis channel has no open tasks.")
        );
        assert!(b.prompt.ends_with("</context>\n\nWhat is on this week?"));
        assert!(h.store.ws.tasks().is_empty(), "a question starts no task");

        h.engine_event(EngineEvent::Started {
            task_id: channel_key(&c),
            session: session("s-c", "th-c"),
        });
        h.engine_event(EngineEvent::Said {
            task_id: channel_key(&c),
            text: "Nothing yet.".into(),
        });
        let feed = h.store.ws.messages(&Place::Channel(c.clone()));
        assert_eq!(feed.last().unwrap().text, "Nothing yet.");
        assert_eq!(feed.last().unwrap().author, Author::Coordinator);

        // The next ask goes into the same session, reopened if the engine lost it.
        ask(&mut h, &c, "And next week?");
        assert_eq!(turn(&eng).resume.as_deref(), Some("th-c"));
    }

    #[test]
    fn the_coordinator_hands_work_to_tasks() {
        let (mut h, eng) = host();
        let c = home(&h);
        ask(&mut h, &c, "Find homestays in Dapoli and book one");
        let _ = turn(&eng);
        h.engine_event(EngineEvent::Said {
            task_id: channel_key(&c),
            text: "I'll start on that.\n<task title=\"Find homestays in Dapoli\">Find three sea-facing homestays in Dapoli for 14-16 Aug.</task>".into(),
        });
        let t = h.store.ws.tasks()[0].clone();
        assert_eq!(t.title, "Find homestays in Dapoli");
        assert_eq!(t.state, TaskState::Working);
        let w = turn(&eng);
        assert_eq!((w.task_id.as_str(), w.role), (t.id.as_str(), Role::Worker));
        assert_eq!(
            w.prompt,
            "Find three sea-facing homestays in Dapoli for 14-16 Aug."
        );
        let feed = h.store.ws.messages(&Place::Channel(c.clone()));
        let n = feed.len();
        // One line carries the words and the task's card.
        assert_eq!(feed[n - 1].text, "I'll start on that.");
        assert_eq!(feed[n - 1].task_id.as_deref(), Some(t.id.as_str()));
        assert_eq!(feed[n - 2].author, Author::You);
        let first = &h.store.ws.messages(&Place::Task(t.id.clone()))[0];
        assert_eq!(first.author, Author::Coordinator);

        // The next turn tells the coordinator where its tasks stand.
        ask(&mut h, &c, "How is it going?");
        assert!(turn(&eng).prompt.contains(&format!(
            "- [{}] Find homestays in Dapoli (Working): Starting a worker.",
            t.id
        )));
    }

    #[test]
    fn the_coordinator_passes_follow_ups_to_a_running_task() {
        let (mut h, eng) = host();
        let c = home(&h);
        ask(&mut h, &c, "/task Find homestays in Dapoli");
        let t = h.store.ws.tasks()[0].clone();
        let _ = turn(&eng);
        h.engine_event(EngineEvent::Started {
            task_id: t.id.clone(),
            session: session("s1", "th1"),
        });

        ask(&mut h, &c, "Also ask about parking");
        let b = turn(&eng);
        assert!(b.prompt.contains(&format!("- [{}] Find homestays", t.id)));
        assert!(b.prompt.contains("<reply task="));
        h.engine_event(EngineEvent::Said {
            task_id: channel_key(&c),
            text: format!(
                "I'll add that.\n<reply task=\"{}\">Also ask each place about parking.</reply>",
                t.id
            ),
        });
        // The words go into the task's own session, not a new task.
        let w = turn(&eng);
        assert_eq!(w.task_id, t.id);
        assert_eq!(w.role, Role::Worker);
        assert_eq!(w.resume.as_deref(), Some("th1"));
        assert_eq!(w.prompt, "Also ask each place about parking.");
        assert_eq!(h.store.ws.tasks().len(), 1);
        let thread = h.store.ws.messages(&Place::Task(t.id.clone()));
        assert_eq!(thread.last().unwrap().author, Author::Coordinator);
        let feed = h.store.ws.messages(&Place::Channel(c.clone()));
        assert_eq!(feed.last().unwrap().text, "I'll add that.");
        assert_eq!(feed.last().unwrap().task_id.as_deref(), Some(t.id.as_str()));

        // A task it cannot name becomes a new task: the words are never lost.
        h.engine_event(EngineEvent::Said {
            task_id: channel_key(&c),
            text: "<reply task=\"t999\">Book the train.</reply>".into(),
        });
        assert_eq!(h.store.ws.tasks().len(), 2);
        let w = turn(&eng);
        assert_ne!(w.task_id, t.id);
        assert_eq!((w.prompt.as_str(), w.resume), ("Book the train.", None));
    }

    #[test]
    fn slash_task_and_slash_new() {
        let (mut h, eng) = host();
        let c = home(&h);
        ask(&mut h, &c, "/task Plan the trip\nsea facing");
        let t = h.store.ws.tasks()[0].clone();
        assert_eq!(t.title, "Plan the trip");
        let w = turn(&eng);
        assert_eq!(w.role, Role::Worker);
        assert!(w.prompt.ends_with("sea facing"));

        h.engine_event(EngineEvent::Started {
            task_id: channel_key(&c),
            session: session("s", "th"),
        });
        assert!(h.store.ws.channel(&c).unwrap().session.is_some());
        ask(&mut h, &c, "/new");
        assert_eq!(
            eng.try_recv().unwrap(),
            EngineCmd::Forget {
                task_id: channel_key(&c)
            }
        );
        assert!(h.store.ws.channel(&c).unwrap().session.is_none());
        ask(&mut h, &c, "hello");
        assert_eq!(turn(&eng).resume, None);
    }

    #[test]
    fn the_coordinator_only_reads() {
        let (mut h, eng) = host();
        let c = home(&h);
        h.engine_event(EngineEvent::Asks {
            task_id: channel_key(&c),
            ask: Ask {
                id: "a1".into(),
                kind: AskKind::Approval,
                question: "Change these files?".into(),
                detail: String::new(),
                options: hoomate_engine::approval_options(),
            },
        });
        assert_eq!(
            eng.try_recv().unwrap(),
            EngineCmd::Answer {
                task_id: channel_key(&c),
                ask_id: "a1".into(),
                option_id: DECLINE.into()
            }
        );
        assert_eq!(h.store.ws.needs_you(), 0);
        h.engine_failed(&channel_key(&c), "hoocode is not installed");
        let feed = h.store.ws.messages(&Place::Channel(c));
        assert!(
            feed.last()
                .unwrap()
                .text
                .ends_with("hoocode is not installed")
        );
    }

    #[test]
    fn splits_blocks_from_words() {
        let task = |t: &str, b: &str| Block::Task {
            title: t.into(),
            brief: b.into(),
        };
        let (w, b) = split_blocks(
            "Sure.\n<task title=\"A\">do a</task>\nAnd <task title='B'>do b</task> too.",
        );
        assert_eq!(w, "Sure.\n\nAnd  too.");
        assert_eq!(b, vec![task("A", "do a"), task("B", "do b")]);
        let (w, b) = split_blocks("No tags, <tasks> or <replying> are words.");
        assert_eq!(
            (w.as_str(), b.len()),
            ("No tags, <tasks> or <replying> are words.", 0)
        );
        let (w, b) = split_blocks("<task>unclosed brief");
        assert_eq!(w, "");
        assert_eq!(b, vec![task("", "unclosed brief")]);
        let (w, b) = split_blocks(
            "Passing it on.\n<reply task=\"t3\">Also check parking.</reply>\n<task title=\"C\">do c</task>",
        );
        assert_eq!(w, "Passing it on.");
        assert_eq!(
            b,
            vec![
                Block::Reply {
                    task: "t3".into(),
                    text: "Also check parking.".into()
                },
                task("C", "do c")
            ]
        );
        assert_eq!(attr("subtitle=\"x\" title=y", "title"), "y");
    }

    #[test]
    fn a_task_waits_is_answered_finishes_and_is_reviewed() {
        let (mut h, eng) = host();
        let c = home(&h);
        ask(&mut h, &c, "/task Plan the trip");
        let id = h.store.ws.tasks()[0].id.clone();
        let _ = eng.try_recv();
        h.engine_event(EngineEvent::Started {
            task_id: id.clone(),
            session: session("s1", "th1"),
        });
        h.engine_event(EngineEvent::Asks {
            task_id: id.clone(),
            ask: Ask {
                id: "ask1".into(),
                kind: AskKind::Approval,
                question: "Change these files?".into(),
                detail: String::new(),
                options: hoomate_engine::approval_options(),
            },
        });
        let t = h.store.ws.task(&id).unwrap();
        assert_eq!(t.state, TaskState::NeedsYou);
        assert_eq!(t.session.as_ref().unwrap().id, "s1");
        assert_eq!(h.store.ws.needs_you(), 1);

        // A wrong ask id (answered elsewhere) does nothing.
        h.client(ClientMessage::Answer {
            task_id: id.clone(),
            ask_id: "old".into(),
            option_id: "approve".into(),
        });
        assert!(eng.try_recv().is_err());
        // A reply does not settle an approval.
        h.client(ClientMessage::Reply {
            task_id: id.clone(),
            text: "only sea-facing".into(),
        });
        assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::NeedsYou);
        let _ = eng.try_recv();

        h.client(ClientMessage::Answer {
            task_id: id.clone(),
            ask_id: "ask1".into(),
            option_id: "approve".into(),
        });
        assert_eq!(
            eng.try_recv().unwrap(),
            EngineCmd::Answer {
                task_id: id.clone(),
                ask_id: "ask1".into(),
                option_id: "approve".into()
            }
        );
        assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::Working);

        h.engine_event(EngineEvent::Said {
            task_id: id.clone(),
            text: "Found 3 homestays.\n\nDetails follow.".into(),
        });
        h.engine_event(EngineEvent::Finished {
            task_id: id.clone(),
            result: Ok(()),
        });
        let t = h.store.ws.task(&id).unwrap().clone();
        assert_eq!(t.summary, "Found 3 homestays.");
        assert_eq!(t.state, TaskState::NeedsYou);
        let ask = t.ask.unwrap();
        assert_eq!(ask.kind, AskKind::Review);
        h.client(ClientMessage::Answer {
            task_id: id.clone(),
            ask_id: ask.id,
            option_id: MARK_DONE.into(),
        });
        assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::Done);
        assert_eq!(h.store.ws.needs_you(), 0);
    }

    #[test]
    fn a_reply_after_a_restart_reopens_the_same_session() {
        let (mut h, eng) = host();
        let c = home(&h);
        ask(&mut h, &c, "/task x");
        let id = h.store.ws.tasks()[0].id.clone();
        let _ = turn(&eng);
        h.engine_event(EngineEvent::Started {
            task_id: id.clone(),
            session: session("s1", "th1"),
        });
        h.boot("laptop");
        assert_eq!(h.store.ws.tasks()[0].state, TaskState::Stopped);
        h.client(ClientMessage::Reply {
            task_id: id.clone(),
            text: "go on".into(),
        });
        let b = turn(&eng);
        assert_eq!(
            (b.task_id.as_str(), b.prompt.as_str(), b.resume.as_deref()),
            (id.as_str(), "go on", Some("th1"))
        );
        assert_eq!(h.store.ws.tasks()[0].state, TaskState::Working);
    }

    #[test]
    fn channels_join_groups_by_name() {
        let (mut h, _) = host();
        h.client(ClientMessage::AddChannel {
            group: "Family".into(),
            name: "Konkan trip".into(),
            folder: None,
        });
        h.client(ClientMessage::AddChannel {
            group: "family".into(),
            name: "School".into(),
            folder: None,
        });
        h.client(ClientMessage::AddChannel {
            group: "Family".into(),
            name: "konkan trip".into(),
            folder: None,
        });
        assert_eq!(h.store.ws.groups.len(), 1);
        assert_eq!(h.store.ws.channels.len(), 3);
        assert!(
            h.store.ws.channels[1]
                .folder
                .ends_with("family-konkan-trip")
        );
    }

    #[test]
    fn titles_and_slugs() {
        assert_eq!(title_of("\n  hello  \nworld"), "hello");
        let long =
            "Book a table for six on Saturday evening somewhere quiet near Bandra with parking";
        let t = title_of(long);
        assert!(t.chars().count() <= 61 && t.ends_with('…'), "{t}");
        assert_eq!(slug("Work / Inkuno!"), "work-inkuno");
        assert_eq!(slug("!!"), "channel");
    }
}

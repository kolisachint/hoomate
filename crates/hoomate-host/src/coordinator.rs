//! What the host does with what people say and what workers do.
//!
//! Every channel has its own conversation, the channel agent: one hoocode session, kept for the
//! channel's life, that answers in the channel and works through hoomate's own tools
//! ([`hoomate_engine::channel_tools`]): `task_start` hands real work to a task, `task_message`
//! passes a follow-up to a task already open, `task_stop` and `task_rename` act on one, and
//! `channel_post` posts a note. Every task has its own worker session, kept for the task's life.
//! A message never starts a session of its own: it goes into the conversation's session, which
//! the engine opens the first time and reopens after a restart (see `docs/sessions.md`).
//!
//! Each channel agent turn carries a short context block with the channel's open tasks and where
//! they stand. In a channel, `/task …` (or the composer's Task mode) starts a task without asking
//! the agent, and `/new` starts a fresh agent session.
//!
//! What a task does reaches the channel's feed as one item per event, never as progress
//! chatter: a question (Needs you, with its buttons), a result (Done, with the files it wrote and
//! a Close action) or a stop (Stopped, or Failed with the reason). An item settles in place, on
//! the same message id, once the person acts on it. The channel agent's own questions are the
//! channel's ask, shown the same way.
//!
//! At most [`Settings::max_running`] tasks run at once on this machine; the rest wait in line,
//! shown as Working with "Queued". A task that waits on the person, has stopped or is
//! done frees its place. Channel agents don't count.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use hoomate_core::attach;
use hoomate_engine::{
    ANSWER_ONLY, ASK_FIRST, DECLINE, EngineEvent, Role, TaskBrief, channel_key, channel_of, tools,
};
use hoomate_protocol::{
    Ask, AskKind, AskMode, Attachment, Author, Change, Channel, ClientMessage, Document, FeedItem,
    HostMessage, ItemKind, Message, Place, StartedBy, Task, TaskState, Workstation,
};
use serde_json::Value;

use crate::alert::Alerts;

/// This host's version, shown on the workstation card.
pub const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");
use crate::store::Store;

/// The line a close leaves on the task's item in its channel's feed.
const CLOSED: &str = "Closed.";

/// Work for the engine thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineCmd {
    /// One turn for a conversation (a task's worker or a channel's agent).
    Turn(TaskBrief),
    Answer {
        task_id: String,
        ask_id: String,
        option_id: String,
    },
    /// A question answered in the person's own words.
    AnswerText {
        task_id: String,
        ask_id: String,
        text: String,
    },
    /// What one of hoomate's tools did, for the channel agent that called it.
    ToolResult {
        task_id: String,
        call_id: String,
        text: String,
        success: bool,
    },
    Stop {
        task_id: String,
    },
    /// Let go of a conversation's session (`/new`, Restart).
    Forget {
        task_id: String,
    },
    /// Close idle sessions after this long (Settings > Agents).
    IdleAfter(std::time::Duration),
    /// Ask hoocode for its models, running in `folder`; the answer comes back as
    /// `Input::Models`.
    ListModels {
        folder: String,
    },
}

/// The host's settings (config.json).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// The most tasks that run at once on this machine; the rest wait in line.
    pub max_running: usize,
    /// The channel agent starts tasks on its own; when off, it asks first.
    pub start_tasks_without_asking: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            max_running: 4,
            start_tasks_without_asking: true,
        }
    }
}

#[derive(Default)]
struct Made {
    chosen: Vec<Document>,
    wrote: Vec<Document>,
}

/// A task's summary while it waits in line.
pub const WAITING_IN_LINE: &str = "Queued.";
const STARTING: &str = "Starting.";

pub struct Host {
    pub store: Store,
    pub(crate) engine: Sender<EngineCmd>,
    alerts: Box<dyn Alerts>,
    clock: Box<dyn Fn() -> i64 + Send>,
    /// Where channels made without a folder get one, and where the task mirror goes.
    channels_dir: Option<PathBuf>,
    tasks_dir: Option<PathBuf>,
    pub(crate) settings: Settings,
    /// Worker turns waiting for a place, oldest first.
    queue: VecDeque<TaskBrief>,
    /// channel id -> tasks the agent started or messaged in its running turn, with the line
    /// that carries each one's card if the agent says nothing.
    cards: HashMap<String, Vec<(String, String)>>,
    /// Tasks started over whose new session has not reported yet. The old session's last
    /// events can still be on their way, so the task's events wait for its new `Started`.
    restarting: std::collections::HashSet<String>,
    /// task id -> files it made since its last result: the ones hoocode named as results, else
    /// the ones it wrote.
    written: HashMap<String, Made>,
    /// The turn each task's last plan came from, so a plan from a new turn keeps the old one.
    plan_turns: HashMap<String, String>,
    /// Where Settings are kept (`settings.json`), and the old `ntfy` from config.json to copy
    /// into them once.
    pub(crate) settings_file: Option<PathBuf>,
    pub(crate) legacy_ntfy: Option<crate::config::Ntfy>,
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
            settings: Settings::default(),
            queue: VecDeque::new(),
            cards: HashMap::new(),
            restarting: Default::default(),
            written: HashMap::new(),
            plan_turns: HashMap::new(),
            settings_file: None,
            legacy_ntfy: None,
        }
    }

    pub fn with_dirs(mut self, channels: PathBuf, tasks: PathBuf) -> Host {
        self.channels_dir = Some(channels);
        self.tasks_dir = Some(tasks);
        self
    }

    pub fn with_settings(mut self, settings: Settings) -> Host {
        self.settings = Settings {
            max_running: settings.max_running.max(1),
            ..settings
        };
        self
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    /// First run: the workstation and the home channel. After a restart: tasks whose turn or
    /// question was lost are marked stopped (a reply reopens the same session and goes on),
    /// tasks that waited in line wait again, and state from before v0.2 is brought up to date.
    pub fn boot(&mut self, name: &str) {
        self.load_settings();
        match &self.store.ws.workstation {
            None => self.store.commit(Change::Workstation {
                workstation: Workstation {
                    id: "w1".into(),
                    name: name.into(),
                    host_version: HOST_VERSION.into(),
                    hoocode_version: String::new(),
                },
            }),
            Some(w) if w.host_version != HOST_VERSION => {
                let workstation = Workstation {
                    host_version: HOST_VERSION.into(),
                    ..w.clone()
                };
                self.store.commit(Change::Workstation { workstation });
            }
            Some(_) => {}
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
                    emoji: "🏠".into(),
                    description: "What comes back from every channel".into(),
                    ask: None,
                    ..Default::default()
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
        // A channel agent's question died with its turn.
        let asked: Vec<Channel> = self
            .store
            .ws
            .channels
            .iter()
            .filter(|c| c.ask.is_some())
            .cloned()
            .collect();
        for mut c in asked {
            c.ask = None;
            let id = c.id.clone();
            self.store.commit(Change::Channel { channel: c });
            self.settle(
                &Place::Channel(id),
                None,
                "The host restarted, so this question was dropped.",
            );
        }
        let tasks: Vec<Task> = self.store.ws.tasks().to_vec();
        let mut requeue = Vec::new();
        for mut t in tasks {
            // Before v0.1.12 the checklist was the agent's commands and file changes; it is
            // now the agent's own plan, so those old lines go.
            if t.steps.iter().any(|s| is_old_activity_step(&s.text)) {
                t.steps.retain(|s| !is_old_activity_step(&s.text));
                self.put_as_is(t.clone());
            }
            match (&t.state, t.ask.as_ref().map(|a| a.kind)) {
                // Before v0.2 a finished task asked for a review: now it is done.
                (_, Some(AskKind::Review)) => {
                    t.state = TaskState::Done;
                    t.ask = None;
                    self.put(t);
                }
                (TaskState::Working, _) if t.queued => requeue.push(t),
                (TaskState::Working, _) | (TaskState::NeedsYou, Some(_)) => {
                    t.state = TaskState::Stopped;
                    t.ask = None;
                    t.queued = false;
                    self.settle_task_item(&t, "The host restarted.");
                    self.activity(
                        &t.id,
                        "The host restarted, so this worker stopped. Reply and it goes on in the same session.",
                    );
                    self.put(t);
                }
                _ => {}
            }
        }
        for t in requeue {
            let brief = self.first_brief(&t);
            self.queue.push_back(brief);
        }
        self.pump();
    }

    /// Where a channel called `name` keeps its folder, made if missing.
    pub(crate) fn folder_for(&self, name: &str) -> String {
        let path = self.folder_path(name);
        if self.channels_dir.is_some() {
            let _ = std::fs::create_dir_all(&path);
        }
        path
    }

    /// Where a channel called `name` would keep its folder.
    fn folder_path(&self, name: &str) -> String {
        match &self.channels_dir {
            Some(dir) => dir.join(slug(name)).to_string_lossy().into_owned(),
            None => format!("/tmp/hoomate/{}", slug(name)),
        }
    }

    // ---- writes -------------------------------------------------------------------------

    fn say(&mut self, place: Place, author: Author, text: &str, task_id: Option<&str>) -> String {
        self.post(place, author, text, task_id, None)
    }

    /// The person's words with the files they sent (saved, relative to the channel folder).
    fn say_with_files(&mut self, place: Place, text: &str, files: &[String]) -> String {
        let id = self.store.id("m");
        let message = Message {
            id: id.clone(),
            author: Author::You,
            text: text.into(),
            at: self.now(),
            task_id: None,
            item: None,
            attachments: files.to_vec(),
            step: false,
            documents: Vec::new(),
        };
        self.store.commit(Change::Message { place, message });
        id
    }

    /// Saves the files sent with a message in the channel's folder, under `attachments/`, and
    /// returns where each went (relative to the folder), or the reason in plain words.
    fn save_files(&self, channel_id: &str, files: &[Attachment]) -> Result<Vec<String>, String> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let folder = self.folder_of(channel_id);
        if folder.is_empty() {
            return Err("This channel has no folder to keep files in.".into());
        }
        let decoded = attach::decode(files)?;
        let root = Path::new(&folder);
        let dir = root.join(attach::FOLDER);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("The files could not be saved in {}: {e}", dir.display()))?;
        let mut saved: Vec<String> = Vec::with_capacity(decoded.len());
        for (name, bytes) in decoded {
            let rel = attach::place(&name, |p| {
                saved.iter().any(|s| s == p) || root.join(p).exists()
            });
            std::fs::write(root.join(&rel), bytes)
                .map_err(|e| format!("{name} could not be saved: {e}"))?;
            saved.push(rel);
        }
        Ok(saved)
    }

    fn post(
        &mut self,
        place: Place,
        author: Author,
        text: &str,
        task_id: Option<&str>,
        item: Option<FeedItem>,
    ) -> String {
        self.commit_message(place, author, text, task_id, item, false)
    }

    fn commit_message(
        &mut self,
        place: Place,
        author: Author,
        text: &str,
        task_id: Option<&str>,
        item: Option<FeedItem>,
        step: bool,
    ) -> String {
        let id = self.store.id("m");
        let message = Message {
            id: id.clone(),
            author,
            text: text.into(),
            at: self.now(),
            task_id: task_id.map(str::to_string),
            item,
            attachments: Vec::new(),
            step,
            documents: Vec::new(),
        };
        self.store.commit(Change::Message { place, message });
        id
    }

    /// A line in the task about what happened, in plain words ("You approved.", "Stopped: …").
    /// It shows whatever Settings › Agents › Show says.
    fn activity(&mut self, task_id: &str, text: &str) {
        self.say(Place::Task(task_id.into()), Author::Activity, text, None);
    }

    /// A line about the agent's tool work ("Ran cargo test", "Changed plan.md"), or a plan step
    /// posted to the channel: shown only with Show › Every step.
    fn step_line(&mut self, place: Place, text: &str, task_id: Option<&str>) {
        self.commit_message(place, Author::Activity, text, task_id, None, true);
    }

    /// Posts a task's item in its channel's feed. An item of the task that is still open is
    /// settled first, so a task has one open item at most.
    fn item(
        &mut self,
        t: &Task,
        kind: ItemKind,
        text: &str,
        ask_id: Option<&str>,
        docs: Vec<Document>,
    ) {
        self.settle_task_item(t, "Moved on.");
        self.post(
            Place::Channel(t.channel_id.clone()),
            Author::Coordinator,
            text,
            Some(&t.id),
            Some(FeedItem {
                kind,
                ask_id: ask_id.map(str::to_string),
                documents: docs,
                settled: None,
            }),
        );
    }

    /// Puts the files a task made on its worker's last words in the task's thread, so they show
    /// as attachments where the agent said it made them. Only words of this turn: when the
    /// worker said nothing since the person or the coordinator last spoke, the result card alone
    /// shows the files.
    fn attach_to_last_word(&mut self, task_id: &str, docs: &[Document]) {
        if docs.is_empty() {
            return;
        }
        let place = Place::Task(task_id.into());
        let last = self
            .store
            .ws
            .messages(&place)
            .iter()
            .rev()
            .find(|m| matches!(m.author, Author::Worker | Author::You | Author::Coordinator))
            .filter(|m| m.author == Author::Worker)
            .cloned();
        if let Some(mut m) = last {
            for d in docs {
                m.documents.retain(|o| o.path != d.path);
                m.documents.push(d.clone());
            }
            self.store.commit(Change::Message { place, message: m });
        }
    }

    fn settle_task_item(&mut self, t: &Task, how: &str) {
        self.settle(&Place::Channel(t.channel_id.clone()), Some(&t.id), how);
    }

    /// Clears the line that `settle_task_item` left on the task's newest result, so a reopened
    /// task's result is live again: its Close button comes back and the feed stops saying Closed.
    /// Only a result is un-settled: an ask or a stop that a close settled stays as it is.
    fn unsettle_task_item(&mut self, t: &Task, how: &str) {
        let place = Place::Channel(t.channel_id.clone());
        let closed = self
            .store
            .ws
            .messages(&place)
            .iter()
            .rev()
            .find(|m| {
                m.task_id.as_deref() == Some(t.id.as_str())
                    && m.item.as_ref().is_some_and(|i| {
                        i.kind == ItemKind::Result && i.settled.as_deref() == Some(how)
                    })
            })
            .cloned();
        if let Some(mut m) = closed {
            if let Some(i) = m.item.as_mut() {
                i.settled = None;
            }
            self.store.commit(Change::Message { place, message: m });
        }
    }

    /// Settles the newest open item in `place` that belongs to `task_id` (or to no task: the
    /// channel agent's own question), in place: same message, `settled` set.
    fn settle(&mut self, place: &Place, task_id: Option<&str>, how: &str) {
        let open = self
            .store
            .ws
            .messages(place)
            .iter()
            .rev()
            .find(|m| {
                m.task_id.as_deref() == task_id
                    && m.item.as_ref().is_some_and(|i| i.settled.is_none())
            })
            .cloned();
        if let Some(mut m) = open {
            if let Some(i) = m.item.as_mut() {
                i.settled = Some(how.to_string());
            }
            self.store.commit(Change::Message {
                place: place.clone(),
                message: m,
            });
        }
    }

    fn put(&mut self, mut task: Task) {
        task.updated_at = self.now();
        self.put_as_is(task);
    }

    /// Like `put`, but the task keeps its time, so it keeps its place in the list.
    fn put_as_is(&mut self, task: Task) {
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

    pub(crate) fn engine(&self, cmd: EngineCmd) {
        let _ = self.engine.send(cmd);
    }

    fn task(&self, id: &str) -> Option<Task> {
        self.store.ws.task(id).cloned()
    }

    fn folder_of(&self, channel_id: &str) -> String {
        self.store
            .ws
            .channel(channel_id)
            .map(|c| c.folder.clone())
            .unwrap_or_default()
    }

    /// Where a task's agent works: the folder the task was started in, else its channel's.
    fn task_folder(&self, t: &Task) -> String {
        if t.folder.is_empty() {
            self.folder_of(&t.channel_id)
        } else {
            t.folder.clone()
        }
    }

    // ---- the queue ----------------------------------------------------------------------

    /// Tasks whose worker runs now (not waiting in line, not waiting on the person).
    fn running(&self) -> usize {
        self.store
            .ws
            .tasks()
            .iter()
            .filter(|t| t.state == TaskState::Working && !t.queued)
            .count()
    }

    /// Sends a worker turn now, or puts the task in line when the machine is full. The task
    /// must already be Working.
    fn worker_turn(&mut self, brief: TaskBrief) {
        let Some(mut t) = self.task(&brief.task_id) else {
            return;
        };
        if self.running() > self.settings.max_running {
            t.queued = true;
            t.summary = WAITING_IN_LINE.into();
            self.put(t);
            self.queue.push_back(brief);
            return;
        }
        self.engine(EngineCmd::Turn(brief));
    }

    /// Starts tasks from the line while there is room.
    pub(crate) fn pump(&mut self) {
        while self.running() < self.settings.max_running {
            let Some(brief) = self.queue.pop_front() else {
                return;
            };
            let Some(mut t) = self.task(&brief.task_id) else {
                continue;
            };
            if !t.queued || t.state != TaskState::Working {
                continue;
            }
            t.queued = false;
            t.summary = if t.session.is_none() {
                STARTING.into()
            } else {
                "Working on it.".into()
            };
            self.put(t);
            self.engine(EngineCmd::Turn(brief));
        }
    }

    /// The turn that started a task: its first message, for a restart or a requeue.
    fn first_brief(&self, t: &Task) -> TaskBrief {
        let prompt = self
            .store
            .ws
            .messages(&Place::Task(t.id.clone()))
            .iter()
            .find(|m| m.author != Author::Activity)
            .map(|m| m.text.clone())
            .unwrap_or_else(|| t.title.clone());
        TaskBrief {
            task_id: t.id.clone(),
            title: t.title.clone(),
            folder: self.task_folder(t),
            prompt,
            role: Role::Worker,
            resume: t
                .session
                .as_ref()
                .map(|s| s.thread.clone())
                .filter(|th| !th.is_empty()),
            settings: self.settings_for(&t.channel_id),
        }
    }

    /// Settings as they apply in one channel (its own model and approvals, else the host's).
    fn settings_for(&self, channel_id: &str) -> hoomate_protocol::Resolved {
        self.store
            .ws
            .channel(channel_id)
            .map(|c| self.store.ws.settings.for_channel(c))
            .unwrap_or_default()
    }

    // ---- from clients -------------------------------------------------------------------

    /// Handles one request. The answer, if any, is for the client that sent it alone (a
    /// refusal, or what it asked to read).
    pub fn client(&mut self, m: ClientMessage) -> Option<HostMessage> {
        if let Some(reason) = self.archived_target(&m) {
            return Some(HostMessage::Refused { reason });
        }
        match m {
            ClientMessage::Ask {
                channel_id,
                text,
                task_id: None,
                mode,
                attachments,
            } => match self.save_files(&channel_id, &attachments) {
                Ok(files) => self.ask(&channel_id, &text, mode, &files),
                Err(reason) => return Some(HostMessage::Refused { reason }),
            },
            ClientMessage::Ask {
                text,
                task_id: Some(task_id),
                attachments,
                ..
            } => {
                // Reply on a task's item in the channel: the words show there, "↳ to" the
                // task, and go on to its agent.
                let t = self.task(&task_id)?;
                if t.ask.as_ref().is_some_and(|a| a.kind == AskKind::Approval) {
                    return Some(HostMessage::Refused {
                        reason: format!(
                            "{} is waiting for your approval. Answer it first, then reply.",
                            t.title
                        ),
                    });
                }
                match self.save_files(&t.channel_id, &attachments) {
                    Ok(files) => {
                        if !text.trim().is_empty() {
                            self.say(
                                Place::Channel(t.channel_id.clone()),
                                Author::You,
                                text.trim(),
                                Some(&task_id),
                            );
                        }
                        self.reply(&task_id, &text, Author::You, &files)
                    }
                    Err(reason) => return Some(HostMessage::Refused { reason }),
                }
            }
            ClientMessage::Reply {
                task_id,
                text,
                attachments,
            } => {
                let channel_id = self
                    .task(&task_id)
                    .map(|t| t.channel_id)
                    .unwrap_or_default();
                match self.save_files(&channel_id, &attachments) {
                    Ok(files) => self.reply(&task_id, &text, Author::You, &files),
                    Err(reason) => return Some(HostMessage::Refused { reason }),
                }
            }
            ClientMessage::Answer {
                task_id,
                ask_id,
                option_id,
            } => self.answer(&task_id, &ask_id, &option_id),
            ClientMessage::AnswerChannel {
                channel_id,
                ask_id,
                option_id,
            } => self.answer_channel(&channel_id, &ask_id, &option_id),
            ClientMessage::Close { task_id } => self.close(&task_id),
            ClientMessage::Reopen { task_id } => {
                if let Some(mut t) = self.task(&task_id)
                    && t.closed
                {
                    t.closed = false;
                    self.unsettle_task_item(&t, CLOSED);
                    self.activity(&task_id, "You reopened this task.");
                    self.put(t);
                }
            }
            ClientMessage::Stop { task_id } => {
                self.stop(&task_id, "You stopped this task.");
            }
            ClientMessage::Resume { task_id } => {
                if self
                    .task(&task_id)
                    .is_some_and(|t| t.state == TaskState::Stopped)
                {
                    self.reply(&task_id, "Go on.", Author::You, &[]);
                }
            }
            ClientMessage::Restart { task_id } => self.restart(&task_id),
            m @ (ClientMessage::AddChannel { .. }
            | ClientMessage::MoveGroup { .. }
            | ClientMessage::MoveChannel { .. }
            | ClientMessage::RenameTask { .. }) => {
                return self
                    .reorganise(m)
                    .map(|reason| HostMessage::Refused { reason });
            }
            m @ (ClientMessage::SetSettings { .. }
            | ClientMessage::AddGroup { .. }
            | ClientMessage::EditGroup { .. }
            | ClientMessage::EditChannel { .. }
            | ClientMessage::ReadInstructions { .. }
            | ClientMessage::WriteInstructions { .. }) => return self.settings_message(m),
            // The connection answers these itself (a document goes to one client only).
            ClientMessage::Hello { .. }
            | ClientMessage::Ping
            | ClientMessage::OpenDocument { .. } => {}
        }
        None
    }

    fn ask(&mut self, channel_id: &str, text: &str, mode: AskMode, files: &[String]) {
        let text = text.trim();
        let Some(channel) = self.store.ws.channel(channel_id).cloned() else {
            return;
        };
        if text.is_empty() && files.is_empty() {
            return;
        }
        self.say_with_files(Place::Channel(channel.id.clone()), text, files);
        if text == "/new" {
            self.engine(EngineCmd::Forget {
                task_id: channel_key(&channel.id),
            });
            let id = channel.id.clone();
            let dropped = channel.ask.is_some();
            self.store.commit(Change::Channel {
                channel: Channel {
                    session: None,
                    ask: None,
                    ..channel
                },
            });
            if dropped {
                self.settle(
                    &Place::Channel(id.clone()),
                    None,
                    "Dropped for a fresh conversation.",
                );
            }
            self.say(
                Place::Channel(id),
                Author::Activity,
                "Started a fresh conversation. Tasks keep their own sessions.",
                None,
            );
            return;
        }
        let slash = text.strip_prefix("/task").map(str::trim);
        if let Some(rest) = slash.or((mode == AskMode::Task).then_some(text)) {
            if !rest.is_empty() || !files.is_empty() {
                let title = if rest.is_empty() {
                    format!("Look at {}", attach::shown_name(&files[0]))
                } else {
                    title_of(rest)
                };
                let id = self.start_task(&channel, &title, rest, Author::You, files, None);
                self.say(
                    Place::Channel(channel.id.clone()),
                    Author::Coordinator,
                    "On it. Running this as a task.",
                    Some(&id),
                );
            }
            return;
        }
        // Words typed while the agent waits on its own question answer it.
        if let Some(ask) = channel.ask.clone() {
            if ask.kind == AskKind::Approval {
                return;
            }
            self.store.commit(Change::Channel {
                channel: Channel {
                    ask: None,
                    ..channel.clone()
                },
            });
            self.settle(&Place::Channel(channel.id.clone()), None, "You answered.");
            self.engine(EngineCmd::AnswerText {
                task_id: channel_key(&channel.id),
                ask_id: ask.id,
                text: attach::with_note(text, files),
            });
            return;
        }
        let words = attach::with_note(text, files);
        let prompt = format!("{}\n\n{words}", self.context(&channel.id, mode));
        self.engine(EngineCmd::Turn(TaskBrief {
            task_id: channel_key(&channel.id),
            title: channel.name.clone(),
            folder: channel.folder.clone(),
            prompt,
            role: Role::Coordinator,
            resume: channel.session.as_ref().map(|s| s.thread.clone()),
            settings: self.store.ws.settings.for_channel(&channel),
        }));
    }

    /// What the channel agent should know before each turn: the channel's open tasks, and how
    /// free it is to start new ones.
    fn context(&self, channel_id: &str, mode: AskMode) -> String {
        let mut tasks: Vec<&Task> = self
            .store
            .ws
            .tasks()
            .iter()
            .filter(|t| t.channel_id == channel_id && t.is_open())
            .collect();
        tasks.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
        let mut out = String::from("<context>\n");
        if tasks.is_empty() {
            out.push_str("This channel has no open tasks.\n");
        } else {
            out.push_str("Open tasks in this channel, newest first:\n");
            for t in tasks.iter().take(15) {
                let state = if t.queued { "Queued" } else { t.state.label() };
                out.push_str(&format!("- [{}] {} ({state})", t.id, t.title));
                if let Some(f) = &t.failure {
                    out.push_str(&format!(": Failed: {f}"));
                } else if !t.summary.is_empty() {
                    out.push_str(&format!(": {}", t.summary));
                }
                out.push('\n');
            }
            out.push_str(REPLY_HINT);
            out.push('\n');
        }
        match mode {
            AskMode::Answer => {
                out.push_str(ANSWER_ONLY);
                out.push('\n');
            }
            _ if !self.settings.start_tasks_without_asking => {
                out.push_str(ASK_FIRST);
                out.push('\n');
            }
            _ => {}
        }
        out.push_str("</context>");
        out
    }

    /// Makes a task with its own worker session in `channel`, started with `prompt` (the
    /// person's words, or the agent's brief), and returns its id. The caller posts the line
    /// that carries the task's card.
    fn start_task(
        &mut self,
        channel: &Channel,
        title: &str,
        prompt: &str,
        author: Author,
        files: &[String],
        folder: Option<String>,
    ) -> String {
        let task_id = self.store.id("t");
        let folder = folder.unwrap_or_default();
        let now = self.now();
        let task = Task {
            id: task_id.clone(),
            channel_id: channel.id.clone(),
            title: title.to_string(),
            state: TaskState::Working,
            summary: STARTING.into(),
            ask: None,
            steps: Vec::new(),
            session: None,
            created_at: now,
            updated_at: now,
            closed: false,
            queued: false,
            failure: None,
            named_by_you: false,
            past_plans: Vec::new(),
            started_by: Some(if author == Author::You {
                StartedBy::You
            } else {
                StartedBy::Agent
            }),
            folder: folder.clone(),
        };
        if files.is_empty() {
            self.say(Place::Task(task_id.clone()), author, prompt, None);
        } else {
            self.say_with_files(Place::Task(task_id.clone()), prompt, files);
        }
        self.put(task);
        self.worker_turn(TaskBrief {
            task_id: task_id.clone(),
            title: title.to_string(),
            prompt: attach::with_note(prompt, &files_for(&folder, &channel.folder, files)),
            folder: if folder.is_empty() {
                channel.folder.clone()
            } else {
                folder
            },
            role: Role::Worker,
            resume: None,
            settings: self.store.ws.settings.for_channel(channel),
        });
        task_id
    }

    /// Words for a task's session: the person's reply, or a follow-up the agent passes on. A
    /// reply to a finished task asks for a change: it opens again.
    fn reply(&mut self, task_id: &str, text: &str, author: Author, files: &[String]) {
        let text = text.trim();
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        if text.is_empty() && files.is_empty() {
            return;
        }
        if files.is_empty() {
            self.say(Place::Task(t.id.clone()), author, text, None);
        } else {
            self.say_with_files(Place::Task(t.id.clone()), text, files);
        }
        let base = self.folder_of(&t.channel_id);
        let words = attach::with_note(text, &files_for(&t.folder, &base, files));
        // Waiting in line: the words go with the turn that starts it.
        if t.queued {
            if let Some(b) = self.queue.iter_mut().find(|b| b.task_id == t.id) {
                b.prompt.push_str("\n\n");
                b.prompt.push_str(&words);
            }
            return;
        }
        // A reply answers a question; an approval still needs its buttons.
        if let Some(a) = t.ask.clone() {
            if a.kind == AskKind::Approval {
                return;
            }
            t.ask = None;
            t.state = TaskState::Working;
            self.settle_task_item(&t, "Answered in the task.");
            self.put(t);
            self.engine(EngineCmd::AnswerText {
                task_id: task_id.into(),
                ask_id: a.id,
                text: words.clone(),
            });
            return;
        }
        let was = t.state;
        match was {
            TaskState::Done => self.settle_task_item(&t, "You asked for a change."),
            TaskState::Stopped => self.settle_task_item(&t, "Going on."),
            _ => {}
        }
        t.state = TaskState::Working;
        t.closed = false;
        t.failure = None;
        let settings = self.settings_for(&t.channel_id);
        let brief = TaskBrief {
            task_id: t.id.clone(),
            title: t.title.clone(),
            folder: self.task_folder(&t),
            prompt: words,
            role: Role::Worker,
            resume: t
                .session
                .as_ref()
                .map(|s| s.thread.clone())
                .filter(|th| !th.is_empty()),
            settings,
        };
        self.put(t);
        if was == TaskState::Working {
            // It runs: the words steer its turn.
            self.engine(EngineCmd::Turn(brief));
        } else {
            self.worker_turn(brief);
        }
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
        let chose = chose(&ask, option);
        self.activity(task_id, &chose);
        self.settle_task_item(&t, &chose);
        t.ask = None;
        t.state = TaskState::Working;
        self.put(t);
        self.engine(EngineCmd::Answer {
            task_id: task_id.into(),
            ask_id: ask_id.into(),
            option_id: option_id.into(),
        });
    }

    fn answer_channel(&mut self, channel_id: &str, ask_id: &str, option_id: &str) {
        let Some(channel) = self.store.ws.channel(channel_id).cloned() else {
            return;
        };
        let Some(ask) = channel.ask.clone().filter(|a| a.id == ask_id) else {
            return;
        };
        let Some(option) = ask.options.iter().find(|o| o.id == option_id) else {
            return;
        };
        let chose = chose(&ask, option);
        let id = channel.id.clone();
        self.store.commit(Change::Channel {
            channel: Channel {
                ask: None,
                ..channel
            },
        });
        self.settle(&Place::Channel(id.clone()), None, &chose);
        self.engine(EngineCmd::Answer {
            task_id: channel_key(&id),
            ask_id: ask_id.into(),
            option_id: option_id.into(),
        });
    }

    fn stop(&mut self, task_id: &str, note: &str) -> bool {
        let Some(mut t) = self.task(task_id) else {
            return false;
        };
        if matches!(t.state, TaskState::Done | TaskState::Stopped) {
            return false;
        }
        if t.queued {
            self.queue.retain(|b| b.task_id != task_id);
            t.queued = false;
        } else {
            self.engine(EngineCmd::Stop {
                task_id: task_id.into(),
            });
        }
        t.state = TaskState::Stopped;
        t.ask = None;
        t.failure = None;
        if t.summary == STARTING || t.summary == "Working on it." {
            t.summary = "Stopped.".into();
        }
        self.activity(task_id, note);
        self.item(
            &t,
            ItemKind::Stop,
            &format!("{} stopped.", t.title),
            None,
            Vec::new(),
        );
        self.put(t);
        self.pump();
        true
    }

    /// Closes a task: done and put away. A task that is not done yet stops first.
    fn close(&mut self, task_id: &str) {
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        if t.closed {
            return;
        }
        if t.state != TaskState::Done {
            if t.queued {
                self.queue.retain(|b| b.task_id != task_id);
                t.queued = false;
            } else if matches!(t.state, TaskState::Working | TaskState::NeedsYou) {
                // Its agent stops too, so no approval or turn is left behind it.
                self.engine(EngineCmd::Stop {
                    task_id: task_id.into(),
                });
            }
            t.state = TaskState::Done;
            t.ask = None;
        }
        t.closed = true;
        self.settle_task_item(&t, CLOSED);
        self.activity(task_id, "You closed this task.");
        self.put(t);
        self.pump();
    }

    /// Starts an open task over in a new session, from its first brief. A task that still runs
    /// or waits on you stops first; one waiting in line leaves the line.
    fn restart(&mut self, task_id: &str) {
        let Some(mut t) = self.task(task_id).filter(|t| !t.closed) else {
            return;
        };
        if t.queued {
            self.queue.retain(|b| b.task_id != task_id);
            t.queued = false;
        } else if matches!(t.state, TaskState::Working | TaskState::NeedsYou) {
            self.engine(EngineCmd::Stop {
                task_id: task_id.into(),
            });
        }
        self.engine(EngineCmd::Forget {
            task_id: task_id.into(),
        });
        self.restarting.insert(task_id.to_string());
        t.session = None;
        let mut brief = self.first_brief(&t);
        brief.resume = None;
        t.state = TaskState::Working;
        t.failure = None;
        t.closed = false;
        t.summary = STARTING.into();
        // The old session's plan stays in the history; the new session starts its own list.
        if !t.steps.is_empty() {
            t.past_plans.push(std::mem::take(&mut t.steps));
            trim_plans(&mut t);
        }
        self.plan_turns.remove(task_id);
        t.ask = None;
        self.settle_task_item(&t, "Started over.");
        self.activity(task_id, "You started this task over in a new session.");
        self.put(t);
        self.worker_turn(brief);
    }

    // ---- from workers -------------------------------------------------------------------

    pub fn engine_event(&mut self, e: EngineEvent) {
        let key = match &e {
            EngineEvent::Started { task_id, .. }
            | EngineEvent::Said { task_id, .. }
            | EngineEvent::Did { task_id, .. }
            | EngineEvent::Note { task_id, .. }
            | EngineEvent::Plan { task_id, .. }
            | EngineEvent::Wrote { task_id, .. }
            | EngineEvent::Asks { task_id, .. }
            | EngineEvent::ToolCall { task_id, .. }
            | EngineEvent::AskSettled { task_id, .. }
            | EngineEvent::Finished { task_id, .. } => task_id.clone(),
        };
        if let Some(channel) = channel_of(&key) {
            let channel = channel.to_string();
            self.agent_event(&channel, e);
            return;
        }
        if self.restarting.contains(&key) {
            if matches!(e, EngineEvent::Started { .. }) {
                self.restarting.remove(&key);
            } else {
                // The old session's last words: the task has started over without them.
                return;
            }
        }
        match e {
            EngineEvent::Started { task_id, session } => {
                if let Some(mut t) = self.task(&task_id) {
                    t.session = Some(session);
                    if t.summary == STARTING {
                        t.summary = "Working on it.".into();
                    }
                    self.put(t);
                }
            }
            EngineEvent::Said { task_id, text } => {
                if let Some(mut t) = self.task(&task_id) {
                    self.say(Place::Task(task_id.clone()), Author::Worker, &text, None);
                    // Words that were only code leave no summary, so a result made of them reads
                    // "<title> is done." rather than older in-between words.
                    t.summary = summary_of(&text).unwrap_or_else(|| "Working on it.".into());
                    self.put(t);
                }
            }
            EngineEvent::Did { task_id, text } => {
                if self.task(&task_id).is_some() {
                    // Commands and file changes are the task's activity. Its checklist is the
                    // agent's own plan, in plain words.
                    self.step_line(Place::Task(task_id.clone()), &text, None);
                }
            }
            EngineEvent::Note { task_id, text } => {
                if self.task(&task_id).is_some() {
                    self.activity(&task_id, &text);
                }
            }
            EngineEvent::Plan {
                task_id,
                steps,
                turn,
                replay,
            } => {
                // A plan matters while the task runs; a late one must not change a finished task.
                if let Some(mut t) = self.task(&task_id).filter(|t| {
                    !t.closed && matches!(t.state, TaskState::Working | TaskState::NeedsYou)
                }) {
                    let every = self.store.ws.settings.agents.post
                        == hoomate_protocol::PostToChannel::Everything;
                    if every {
                        let newly: Vec<String> = steps
                            .iter()
                            .filter(|s| s.done)
                            .filter(|s| !t.steps.iter().any(|o| o.done && o.text == s.text))
                            .map(|s| s.text.clone())
                            .collect();
                        for step in newly {
                            self.step_line(
                                Place::Channel(t.channel_id.clone()),
                                &format!("{step} · {}", t.title),
                                Some(&task_id),
                            );
                        }
                    }
                    let last = if replay {
                        self.plan_turns.get(&task_id).cloned()
                    } else {
                        self.plan_turns.insert(task_id.clone(), turn.clone())
                    };
                    let before = t.past_plans.len();
                    if keep_old_plan(&mut t, &steps, last.as_deref(), &turn, replay) {
                        t.steps = steps;
                        self.put(t);
                    } else if t.past_plans.len() != before {
                        self.put(t);
                    }
                }
            }
            EngineEvent::Wrote {
                task_id,
                files,
                chosen,
            } => {
                let Some(t) = self.task(&task_id) else {
                    return;
                };
                let folder = self.folder_of(&t.channel_id);
                let made = self.written.entry(task_id).or_default();
                let list = if chosen {
                    &mut made.chosen
                } else {
                    &mut made.wrote
                };
                for mut d in files {
                    d.path = relative(&d.path, &folder);
                    list.retain(|o| o.path != d.path);
                    list.push(d);
                }
            }
            EngineEvent::ToolCall {
                task_id, call_id, ..
            } => {
                // hoomate's tools are for channel agents only.
                self.engine(EngineCmd::ToolResult {
                    task_id,
                    call_id,
                    text: "This tool is only for channel agents.".into(),
                    success: false,
                });
            }
            EngineEvent::Asks { task_id, ask } => {
                if let Some(t) = self.task(&task_id)
                    && t.state != TaskState::Done
                {
                    self.waits(t, ask);
                    self.pump();
                }
            }
            EngineEvent::AskSettled { task_id, ask_id } => {
                if let Some(mut t) = self.task(&task_id)
                    && t.ask.as_ref().is_some_and(|a| a.id == ask_id)
                {
                    t.ask = None;
                    t.state = TaskState::Working;
                    self.settle_task_item(&t, "Settled.");
                    self.put(t);
                }
            }
            EngineEvent::Finished { task_id, result } => {
                self.finished(&task_id, result);
                self.pump();
            }
        }
    }

    fn finished(&mut self, task_id: &str, result: Result<(), String>) {
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        if matches!(t.state, TaskState::Done | TaskState::Stopped) {
            return;
        }
        // A task waiting on an approval when its turn ends (hoocode stopped) can't be answered.
        t.ask = None;
        match result {
            Ok(()) => {
                let made = self.written.remove(task_id).unwrap_or_default();
                let docs = if made.chosen.is_empty() {
                    made.wrote
                } else {
                    made.chosen
                };
                t.state = TaskState::Done;
                t.closed = false;
                t.failure = None;
                let text = if t.summary.is_empty() || t.summary == "Working on it." {
                    format!("{} is done.", t.title)
                } else {
                    t.summary.clone()
                };
                self.alerts.needs_you(
                    &self.store.ws.settings.alerts,
                    &t.title,
                    &format!("Done: {text}"),
                );
                self.attach_to_last_word(task_id, &docs);
                self.item(&t, ItemKind::Result, &text, None, docs);
                self.put(t);
            }
            Err(reason) => {
                t.state = TaskState::Stopped;
                let text = if reason == "stopped" {
                    t.failure = None;
                    format!("{} stopped.", t.title)
                } else {
                    t.failure = Some(reason.clone());
                    format!("{} failed: {reason}.", t.title)
                };
                self.activity(task_id, &format!("Stopped: {reason}."));
                self.alerts
                    .needs_you(&self.store.ws.settings.alerts, &t.title, &text);
                self.item(&t, ItemKind::Stop, &text, None, Vec::new());
                self.put(t);
            }
        }
    }

    /// What a channel's agent did: its words go to the channel, its tool calls act.
    fn agent_event(&mut self, channel_id: &str, e: EngineEvent) {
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
                // One hand-over: the agent's words carry the task's card, so the channel gets
                // one line, not two that say the same.
                let cards = self.cards.remove(&channel.id).unwrap_or_default();
                match cards.as_slice() {
                    [(task_id, _)] => {
                        self.say(place, Author::Coordinator, &text, Some(task_id));
                    }
                    _ => {
                        self.say(place.clone(), Author::Coordinator, &text, None);
                        for (task_id, line) in cards {
                            self.say(place.clone(), Author::Coordinator, &line, Some(&task_id));
                        }
                    }
                }
            }
            EngineEvent::ToolCall {
                task_id,
                call_id,
                tool,
                arguments,
            } => {
                let (text, success) = self.tool(&channel, &tool, &arguments);
                self.engine(EngineCmd::ToolResult {
                    task_id,
                    call_id,
                    text,
                    success,
                });
            }
            // The agent's reading is noise in the channel; its trouble is not.
            EngineEvent::Did { .. } => {}
            EngineEvent::Note { text, .. } => {
                self.say(place, Author::Activity, &text, None);
            }
            EngineEvent::Wrote { .. } | EngineEvent::Plan { .. } => {}
            EngineEvent::Asks { task_id, ask } => {
                if ask.kind == AskKind::Approval {
                    // The agent only reads: changes are a task's work.
                    self.engine(EngineCmd::Answer {
                        task_id,
                        ask_id: ask.id,
                        option_id: DECLINE.into(),
                    });
                    // Quietly: the person needs no line about a request they never saw.
                    let _ = place;
                    return;
                }
                self.alerts
                    .needs_you(&self.store.ws.settings.alerts, &channel.name, &ask.question);
                self.settle(&place, None, "Moved on.");
                let ask_id = ask.id.clone();
                let text = ask.question.clone();
                self.store.commit(Change::Channel {
                    channel: Channel {
                        ask: Some(ask),
                        ..channel
                    },
                });
                self.post(
                    place,
                    Author::Coordinator,
                    &text,
                    None,
                    Some(FeedItem {
                        kind: ItemKind::Ask,
                        ask_id: Some(ask_id),
                        documents: Vec::new(),
                        settled: None,
                    }),
                );
            }
            EngineEvent::AskSettled { ask_id, .. } => {
                if channel.ask.as_ref().is_some_and(|a| a.id == ask_id) {
                    self.store.commit(Change::Channel {
                        channel: Channel {
                            ask: None,
                            ..channel
                        },
                    });
                    self.settle(&place, None, "Settled.");
                }
            }
            EngineEvent::Finished { result, .. } => {
                // Tasks it started but said nothing about still get their card.
                for (task_id, line) in self.cards.remove(&channel.id).unwrap_or_default() {
                    self.say(place.clone(), Author::Coordinator, &line, Some(&task_id));
                }
                if channel.ask.is_some() {
                    self.store.commit(Change::Channel {
                        channel: Channel {
                            ask: None,
                            ..channel
                        },
                    });
                    self.settle(&place, None, "The question ended.");
                }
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

    /// Runs one of hoomate's tools for a channel's agent. Returns what it did, for the agent.
    fn tool(&mut self, channel: &Channel, tool: &str, args: &Value) -> (String, bool) {
        let arg = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_string()
        };
        // A task the agent names must be one of this channel's.
        let own = |h: &Host, id: &str| h.task(id).filter(|t| t.channel_id == channel.id);
        match tool {
            tools::TASK_START => {
                let brief = arg("brief");
                if brief.is_empty() {
                    return ("task_start needs a brief.".into(), false);
                }
                let title = match arg("title") {
                    t if t.is_empty() => title_of(&brief),
                    t => cut(&t, 60),
                };
                let folder = match arg("folder") {
                    f if f.is_empty() => None,
                    f => match task_folder_arg(&f, std::env::var_os("HOME")) {
                        Ok(path) if path == channel.folder.trim_end_matches('/') => None,
                        Ok(path) => Some(path),
                        Err(why) => return (why, false),
                    },
                };
                let id = self.start_task(channel, &title, &brief, Author::Coordinator, &[], folder);
                let line = "On it. Running this as a task.".to_string();
                self.cards
                    .entry(channel.id.clone())
                    .or_default()
                    .push((id.clone(), line));
                let queued = self.task(&id).is_some_and(|t| t.queued);
                let note = if queued {
                    " It waits in line for a free place."
                } else {
                    ""
                };
                (format!("Started task {id}: {title}.{note}"), true)
            }
            tools::TASK_MESSAGE => {
                let (id, text) = (arg("task_id"), arg("text"));
                let Some(t) = own(self, &id) else {
                    return (format!("There is no task {id} in this channel."), false);
                };
                if text.is_empty() {
                    return ("task_message needs text.".into(), false);
                }
                self.reply(&t.id, &text, Author::Coordinator, &[]);
                let line = format!("I passed that to the task: {}.", t.title);
                self.cards
                    .entry(channel.id.clone())
                    .or_default()
                    .push((t.id.clone(), line));
                (format!("Passed on to {}.", t.id), true)
            }
            tools::TASK_STOP => {
                let id = arg("task_id");
                let Some(t) = own(self, &id) else {
                    return (format!("There is no task {id} in this channel."), false);
                };
                if self.stop(&t.id, "The channel agent stopped this task, as you asked.") {
                    (format!("Stopped {}.", t.id), true)
                } else {
                    (
                        format!("{} was not running ({}).", t.id, t.state.label()),
                        false,
                    )
                }
            }
            tools::TASK_RENAME => {
                let (id, title) = (arg("task_id"), arg("title"));
                let Some(mut t) = own(self, &id) else {
                    return (format!("There is no task {id} in this channel."), false);
                };
                if title.is_empty() {
                    return ("task_rename needs a title.".into(), false);
                }
                if t.named_by_you {
                    return (
                        "This task was named by the person; leave its name.".into(),
                        false,
                    );
                }
                t.title = cut(&title, 60);
                let msg = format!("Renamed {} to {}.", t.id, t.title);
                self.put(t);
                (msg, true)
            }
            tools::CHANNEL_POST => {
                let text = arg("text");
                if text.is_empty() {
                    return ("channel_post needs text.".into(), false);
                }
                self.say(
                    Place::Channel(channel.id.clone()),
                    Author::Coordinator,
                    &text,
                    None,
                );
                ("Posted.".into(), true)
            }
            other => (format!("hoomate has no tool {other}."), false),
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
        self.restarting.remove(task_id);
        if let Some(mut t) = self.task(task_id) {
            if t.state != TaskState::Working {
                // An answer or a stop that came too late changes nothing.
                self.activity(task_id, &format!("hoocode said: {error}"));
                return;
            }
            self.activity(task_id, &format!("The worker could not go on: {error}"));
            t.state = TaskState::Stopped;
            t.ask = None;
            t.failure = Some(error.to_string());
            let text = format!("{} failed: {error}", t.title);
            self.item(&t, ItemKind::Stop, &text, None, Vec::new());
            self.put(t);
            self.pump();
        }
    }

    fn waits(&mut self, mut t: Task, ask: Ask) {
        let text = format!("{} needs you: {}", t.title, ask.question);
        self.alerts
            .needs_you(&self.store.ws.settings.alerts, &t.title, &ask.question);
        let ask_id = ask.id.clone();
        t.ask = Some(ask);
        t.state = TaskState::NeedsYou;
        self.item(&t, ItemKind::Ask, &text, Some(&ask_id), Vec::new());
        self.put(t);
    }
}

/// Told to the channel agent, with the open tasks, before each ask.
const REPLY_HINT: &str = "To add to one of these tasks, call task_message with its id instead of \
starting a new task.";

/// A task's title: the first line of what was asked, cut at a word near 60 characters.
pub fn title_of(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    cut(line, 60)
}

/// The folder `task_start` names, made absolute (`~` is `home`), when it is an existing folder;
/// else what to tell the channel agent.
fn task_folder_arg(arg: &str, home: Option<std::ffi::OsString>) -> Result<String, String> {
    let raw = arg.trim();
    let path = match raw.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => match home {
            Some(h) => {
                let mut p = PathBuf::from(h);
                p.push(rest.trim_start_matches('/'));
                p
            }
            None => return Err("task_start: ~ is unknown here; give the full path.".into()),
        },
        _ => PathBuf::from(raw),
    };
    if !path.is_absolute() {
        return Err(format!(
            "task_start: folder must be an absolute path, not {raw}. Ask the person where the work is if you do not know."
        ));
    }
    if !path.is_dir() {
        return Err(format!(
            "task_start: there is no folder {}. Ask the person where the work is; do not search the disk.",
            path.display()
        ));
    }
    let shown = path.to_string_lossy();
    Ok(shown.trim_end_matches('/').to_string())
}

/// The line an answered ask settles to: "You approved for this task." for an approval,
/// "You chose Start a task." for a question.
fn chose(ask: &hoomate_protocol::Ask, option: &hoomate_protocol::AskOption) -> String {
    if ask.kind == AskKind::Approval {
        match option.id.as_str() {
            hoomate_engine::APPROVE => return "You approved.".into(),
            hoomate_engine::APPROVE_TASK => return "You approved for this task.".into(),
            hoomate_engine::DECLINE => return "You declined.".into(),
            _ => {}
        }
    }
    format!("You chose {}.", option.label)
}

/// The paths to tell a worker of the files saved in its channel's folder: full paths when it
/// works in another folder (`task_folder`), which does not know the channel's.
fn files_for(task_folder: &str, channel_folder: &str, files: &[String]) -> Vec<String> {
    if task_folder.is_empty() {
        return files.to_vec();
    }
    let base = channel_folder.trim_end_matches('/');
    files.iter().map(|f| format!("{base}/{f}")).collect()
}

fn relative(path: &str, folder: &str) -> String {
    let folder = folder.trim_end_matches('/');
    match path.strip_prefix(folder).and_then(|r| r.strip_prefix('/')) {
        Some(rest) if !folder.is_empty() && !rest.is_empty() => rest.to_string(),
        _ => path.to_string(),
    }
}

/// A task's one-line summary from the agent's words: plain words only, never its code.
/// A task's one-line summary from its worker's words: the first paragraph, without code or
/// commands, cut short. None when nothing but code is left.
fn summary_of(text: &str) -> Option<String> {
    let text = hoomate_core::shown::prose(text);
    let para = text
        .split("\n\n")
        .map(|p| p.replace('\n', " "))
        .find(|p| !p.trim().is_empty())?;
    Some(cut(para.trim(), 160))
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

mod reorganise;

/// A checklist line that came from an agent's command or file change before v0.1.12.
fn is_old_activity_step(text: &str) -> bool {
    ["Ran ", "Changed ", "Error: ", "Declined:"]
        .iter()
        .any(|p| text.starts_with(p))
}

#[cfg(test)]
mod tests;

/// The most earlier plans a task keeps.
pub const KEPT_PLANS: usize = 20;

/// Before `t.steps` becomes `new`: keeps the old list in `t.past_plans` when the new one starts
/// a fresh plan, and returns whether `new` becomes the checklist. A plan from the turn that runs
/// is fresh when it comes from another turn than the last one; when the last turn is not known
/// (after a restart), when it shares no step with the old list. The same steps with new ticks are
/// the same plan. A replayed plan (an earlier turn's, sent again when hoocode resumes) only goes
/// into the history, once, unless it is the list the task shows.
fn keep_old_plan(
    t: &mut Task,
    new: &[hoomate_protocol::Step],
    last: Option<&str>,
    turn: &str,
    replay: bool,
) -> bool {
    let texts = |s: &[hoomate_protocol::Step]| s.iter().map(|x| x.text.clone()).collect::<Vec<_>>();
    let same_steps = texts(&t.steps) == texts(new);
    let kept = t.past_plans.iter().any(|p| texts(p) == texts(new));
    if replay {
        if same_steps {
            return true;
        }
        if !kept {
            t.past_plans.push(new.to_vec());
            trim_plans(t);
        }
        return false;
    }
    if t.steps.is_empty() || same_steps {
        return true;
    }
    let fresh = match last {
        Some(last) if !turn.is_empty() && !last.is_empty() => last != turn,
        _ => {
            // Not known which turn came last: a list already kept is a replay.
            if kept {
                return false;
            }
            !new.iter().any(|s| t.steps.iter().any(|o| o.text == s.text))
        }
    };
    if fresh {
        t.past_plans.push(std::mem::take(&mut t.steps));
        trim_plans(t);
    }
    true
}

/// Keeps the newest [`KEPT_PLANS`] earlier plans.
fn trim_plans(t: &mut Task) {
    let over = t.past_plans.len().saturating_sub(KEPT_PLANS);
    t.past_plans.drain(..over);
}

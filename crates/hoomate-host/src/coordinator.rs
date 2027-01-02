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
//! done frees its place. Channel agents don't count. Tasks run side by side; only one that the
//! agent started `after` another waits for it, and says so.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use hoomate_core::when::Zone;
use hoomate_core::{attach, board, context, feed, shown, told};
use hoomate_engine::hoocode::RUN_A_COMMAND;
use hoomate_engine::{
    ANSWER_ONLY, APPROVE_TASK, ASK_FIRST, DECLINE, EngineEvent, Role, TaskBrief, channel_key,
    channel_of, tools,
};
use hoomate_protocol::{
    Ask, AskKind, AskMode, Attachment, Author, Change, Channel, ClientMessage, ContextKind,
    Document, FeedItem, HostMessage, ItemKind, Message, Note, Place, StartedBy, Task, TaskState,
    Workstation,
};
use serde_json::Value;

use crate::alert::Alerts;

/// This host's version, shown on the workstation card.
pub const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");
use crate::store::Store;

/// The line a close leaves on the task's item in its channel's feed.
const CLOSED: &str = "Closed.";
/// The same for a stopped task that the person dropped.
const DROPPED: &str = "Dropped.";
/// The channel that is always there: where work goes that fits no other channel.
const GENERAL: &str = "General";
const GENERAL_EMOJI: &str = "📥";
const GENERAL_ABOUT: &str = "Work that fits no other channel";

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
    /// Try to open a folder that the system guards; the answer comes as `Input::Tried`.
    TryFolder {
        folder: String,
        place: String,
    },
    /// Ask hoocode how a running task is.
    Check {
        task_id: String,
    },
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

/// Where a new task comes from.
struct Origin<'a> {
    author: Author,
    files: &'a [String],
    /// Another folder than its channel's.
    folder: Option<String>,
    schedule_id: Option<&'a str>,
    /// Tasks that have to be done first.
    after: Vec<String>,
}

impl Default for Origin<'_> {
    fn default() -> Self {
        Origin {
            author: Author::You,
            files: &[],
            folder: None,
            schedule_id: None,
            after: Vec::new(),
        }
    }
}

#[derive(Default)]
struct Made {
    /// hoocode's list at the end of the turn, with titles.
    chosen: Vec<Document>,
    /// What each step said it wrote: the Image tool's pictures and the shell's copies too.
    wrote: Vec<Document>,
}

/// An approval whose agent gave no reason says what the command would do, where that is known.
fn in_plain_words(mut ask: Ask) -> Ask {
    if ask.question == RUN_A_COMMAND
        && let Some(cmd) = ask.detail.strip_prefix("$ ")
        && let Some(does) = shown::would_do(cmd.rsplit_once("\nin ").map_or(cmd, |(c, _)| c))
    {
        ask.question = format!("OK to {does}?");
    }
    ask
}

/// A task's summary while it waits in line.
pub const WAITING_IN_LINE: &str = "Queued.";
const STARTING: &str = "Starting.";
/// Why a task stopped that ran, or waited for an answer, when the host ended.
const RESTARTED: &str = "hoomate restarted while this was going on";
/// What an agent hears when the person stopped the step that looked stuck.
const RETRY: &str = "The person stopped the step you were on, because it looked stuck. See what it \
left behind, then go on from there. If the same step may hang again, do it another way.";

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
    /// task or channel key -> when its running turn began, by the disk's clock.
    began: HashMap<String, std::time::SystemTime>,
    /// task or channel key -> what its agent asks while another question is open. One shows at a
    /// time; the next one follows its answer.
    asks_next: HashMap<String, VecDeque<Ask>>,
    /// The turn each task's last plan came from, so a plan from a new turn keeps the old one.
    plan_turns: HashMap<String, String>,
    /// channel id -> the person's message its agent answers now.
    asked: HashMap<String, String>,
    /// Chats whose agent offered a channel in its running turn: its words add nothing then.
    offered: std::collections::HashSet<String>,
    /// channel id -> its context before the last change, for Undo.
    before: HashMap<String, memory::Before>,
    /// The time zone schedules run in: the laptop's.
    pub(crate) zone: Zone,
    /// Where Settings are kept (`settings.json`), and the old `ntfy` from config.json to copy
    /// into them once.
    pub(crate) settings_file: Option<PathBuf>,
    pub(crate) legacy_ntfy: Option<crate::config::Ntfy>,
    /// task id -> how its running agent is.
    live: HashMap<String, live::Live>,
    /// When the running agents were last looked at.
    looked_at: i64,
    /// The folders the system guards.
    access: access::Access,
    /// conversation key -> the turn it was sent last, for work that has to wait for its folder.
    turns_sent: HashMap<String, TaskBrief>,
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
            began: HashMap::new(),
            asks_next: HashMap::new(),
            plan_turns: HashMap::new(),
            asked: HashMap::new(),
            offered: Default::default(),
            before: HashMap::new(),
            zone: Zone::system(),
            settings_file: None,
            legacy_ntfy: None,
            live: HashMap::new(),
            looked_at: 0,
            access: Default::default(),
            turns_sent: HashMap::new(),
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

    pub(crate) fn now(&self) -> i64 {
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
                    hoocode_trouble: String::new(),
                    mac: false,
                    folders: Vec::new(),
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
            let folder = self.folder_for(GENERAL);
            self.store.commit(Change::Channel {
                channel: Channel {
                    id: id.clone(),
                    group_id: String::new(),
                    name: GENERAL.into(),
                    folder,
                    home: true,
                    emoji: GENERAL_EMOJI.into(),
                    description: GENERAL_ABOUT.into(),
                    ..Default::default()
                },
            });
            self.say(
                Place::Channel(id),
                Author::Coordinator,
                "Hi, I'm hoomate. Ask me for anything. Bigger work becomes a task, and its result \
                 shows here.",
                None,
            );
        }
        self.bring_up_to_date();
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
                "hoomate restarted, so this question was dropped.",
            );
        }
        // Nor does an agent answer now.
        let answering: Vec<String> = self
            .store
            .ws
            .channels
            .iter()
            .filter(|c| c.work.is_some())
            .map(|c| c.id.clone())
            .collect();
        for id in answering {
            self.change_channel(&id, |c| c.work = None);
        }
        let tasks: Vec<Task> = self.store.ws.tasks().to_vec();
        let mut requeue = Vec::new();
        let mut folders = Vec::new();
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
                // It waits for a folder, not for an agent's question: it still does.
                (TaskState::NeedsYou, Some(_))
                    if t.ask.as_ref().is_some_and(|a| a.needs_place().is_some()) =>
                {
                    folders.push(t);
                }
                (TaskState::Working, _) | (TaskState::NeedsYou, Some(_)) => {
                    t.state = TaskState::Stopped;
                    t.ask = None;
                    t.queued = false;
                    t.failure = Some(RESTARTED.into());
                    self.settle_task_item(&t, "hoomate restarted.");
                    self.activity(&t.id, "hoomate restarted, so this stopped.");
                    self.put(t);
                }
                _ => {}
            }
        }
        for t in folders {
            self.keep_waiting(&t);
        }
        self.show_folders();
        for t in requeue {
            let brief = self.first_brief(&t);
            self.queue.push_back(brief);
        }
        self.pump();
    }

    /// State from before v0.1.19: Home becomes General, and the messages give the artefacts, what
    /// each agent remembers, and when each channel was last used.
    fn bring_up_to_date(&mut self) {
        let old_home = self
            .store
            .ws
            .home()
            .filter(|c| c.name == "Home")
            .map(|c| c.id.clone());
        if let Some(id) = old_home {
            self.change_channel(&id, |c| {
                c.name = GENERAL.into();
                c.description = GENERAL_ABOUT.into();
                if matches!(c.emoji.as_str(), "" | "🏠") {
                    c.emoji = GENERAL_EMOJI.into();
                }
            });
        }
        if !std::mem::take(&mut self.store.before_artefacts) {
            return;
        }
        self.collect_artefacts();
        let now = self.now();
        let done: Vec<Task> = self
            .store
            .ws
            .tasks()
            .iter()
            .filter(|t| t.state == TaskState::Done && !t.closed)
            .filter(|t| now - t.updated_at > 24 * 3_600_000)
            .cloned()
            .collect();
        for mut t in done {
            t.seen = true;
            self.put_as_is(t);
        }
        let channels: Vec<Channel> = self.store.ws.channels.clone();
        for c in channels {
            let list = self
                .store
                .ws
                .messages(&Place::Channel(c.id.clone()))
                .to_vec();
            let used = list.last().map_or(0, |m| m.at);
            // Only what its session still holds: since the last fresh conversation.
            let since = list
                .iter()
                .rposition(|m| {
                    m.author == Author::Activity && m.text.starts_with("Started a fresh")
                })
                .map_or(0, |i| i + 1);
            let mut items = Vec::new();
            if c.session.is_some() {
                for m in &list[since..] {
                    let item = match (&m.task_id, m.author) {
                        (Some(t), _) => (ContextKind::Task, t),
                        (None, Author::You) if !m.text.is_empty() => (ContextKind::Talk, &m.id),
                        _ => continue,
                    };
                    if items.contains(&item) {
                        continue;
                    }
                    // A task takes the place of the words it was started from.
                    if item.0 == ContextKind::Task
                        && items.last().is_some_and(|i| i.0 == ContextKind::Talk)
                    {
                        items.pop();
                    }
                    items.push(item);
                }
            }
            let items: Vec<_> = items
                .into_iter()
                .filter_map(|(kind, id)| context::item_for(&self.store.ws, &c.id, kind, id))
                .collect();
            self.change_channel(&c.id, |c| {
                c.used_at = used;
                for i in items {
                    context::add(&mut c.context, i);
                }
            });
        }
    }

    /// Now and then: what is due runs, unused chats archive themselves, deleted channels go.
    pub fn tick(&mut self) {
        self.judge_all();
        self.look_at_places();
        self.run_due();
        self.tidy_channels();
    }

    /// The person wrote here.
    fn used(&mut self, channel_id: &str) {
        let now = self.now();
        self.change_channel(channel_id, |c| c.used_at = now);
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
    fn say_with_files(
        &mut self,
        place: Place,
        text: &str,
        files: &[String],
        note: Option<Note>,
    ) -> String {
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
            note,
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
            note: None,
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
    /// The same line twice in a row stays one, with the newer time.
    fn step_line(&mut self, place: Place, text: &str, task_id: Option<&str>) {
        if let Some(mut last) = self
            .store
            .ws
            .messages(&place)
            .last()
            .filter(|m| m.step && m.text == text && m.task_id.as_deref() == task_id)
            .cloned()
        {
            last.at = self.now();
            self.store.commit(Change::Message {
                place,
                message: last,
            });
            return;
        }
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

    /// Drops a channel's open ask and settles its item: the session behind it is going
    /// (forgotten, archived, deleted…), so the ask can no longer be answered and must not
    /// stay open, locking the person's typing behind a dead question.
    pub(crate) fn drop_channel_ask(&mut self, channel_id: &str, settled: &str) {
        if !self
            .store
            .ws
            .channel(channel_id)
            .is_some_and(|c| c.ask.is_some())
        {
            return;
        }
        self.change_channel(channel_id, |c| c.ask = None);
        self.settle(&Place::Channel(channel_id.into()), None, settled);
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
    fn put_as_is(&mut self, mut task: Task) {
        self.with_work(&mut task);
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

    pub(crate) fn engine(&mut self, cmd: EngineCmd) {
        let cmd = match cmd {
            EngineCmd::Turn(brief) => match self.hold(brief) {
                Some(brief) => {
                    self.turns_sent.insert(brief.task_id.clone(), brief.clone());
                    EngineCmd::Turn(brief)
                }
                None => return,
            },
            cmd => cmd,
        };
        match &cmd {
            EngineCmd::Turn(brief) => {
                self.answers(&brief.task_id.clone());
                self.began
                    .entry(brief.task_id.clone())
                    .or_insert_with(std::time::SystemTime::now);
            }
            // The turn ends, and what it asked can't be answered any more.
            EngineCmd::Stop { task_id } | EngineCmd::Forget { task_id } => {
                self.answered_all(&task_id.clone());
                self.asks_next.remove(task_id);
                self.began.remove(task_id);
            }
            _ => {}
        }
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

    /// Whether the host can end now with nothing lost: no agent is at work, and none waits for an
    /// answer (its question would go with its session).
    pub(crate) fn at_rest(&self) -> bool {
        self.began.is_empty()
            && self.running() == 0
            && self
                .store
                .ws
                .tasks()
                .iter()
                // Work that waits for a folder waits on after a restart.
                .all(|t| t.ask.as_ref().is_none_or(|a| a.needs_place().is_some()))
            && self.store.ws.channels.iter().all(|c| c.ask.is_none())
    }

    /// Sends a worker turn now, or puts the task in line when the machine is full or a task it
    /// comes after is not done. The task must already be Working.
    fn worker_turn(&mut self, mut brief: TaskBrief) {
        let Some(mut t) = self.task(&brief.task_id) else {
            return;
        };
        if self.running() > self.settings.max_running
            || board::waits_for(&self.store.ws, &t).is_some()
        {
            t.queued = true;
            t.summary = WAITING_IN_LINE.into();
            self.put(t);
            self.queue.push_back(brief);
            return;
        }
        self.tell_neighbours(&mut brief);
        self.engine(EngineCmd::Turn(brief));
    }

    /// Starts tasks from the line while there is room: the first one that waits for no other.
    pub(crate) fn pump(&mut self) {
        while self.running() < self.settings.max_running {
            let ws = &self.store.ws;
            let next = self.queue.iter().position(|b| {
                ws.task(&b.task_id)
                    .is_none_or(|t| board::waits_for(ws, t).is_none())
            });
            let Some(mut brief) = next.and_then(|i| self.queue.remove(i)) else {
                return;
            };
            let Some(mut t) = self.task(&brief.task_id) else {
                continue;
            };
            if !t.queued || t.state != TaskState::Working {
                continue;
            }
            // Once it runs it waits for nobody, also when one of them is opened again.
            let before = std::mem::take(&mut t.after);
            for d in before.iter().filter_map(|id| self.store.ws.task(id)) {
                let made = told::files(&self.store.ws, d);
                brief.prompt.push_str(&format!(
                    "\n\nThe task before this one, “{}”, is done: {}{made}",
                    d.title,
                    feed::result_words(&self.store.ws, d),
                ));
            }
            self.tell_neighbours(&mut brief);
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

    /// Tells a worker which tasks are at work in its folder already, so they keep out of each
    /// other's way: two builds in one folder wait for the same lock, and look stuck.
    fn tell_neighbours(&self, brief: &mut TaskBrief) {
        let others: Vec<String> = self
            .store
            .ws
            .tasks()
            .iter()
            .filter(|t| t.id != brief.task_id && t.state == TaskState::Working && !t.queued)
            .filter(|t| {
                self.task_folder(t).trim_end_matches('/') == brief.folder.trim_end_matches('/')
            })
            .map(|t| format!("“{}”", t.title))
            .collect();
        if !others.is_empty() {
            brief.prompt.push_str(&format!(
                "\n\n<context>\nAlso at work in this folder now: {}. Leave the files of that work \
                 alone. A command that needs the same lock (a build, an install) waits until the \
                 other one ends: do other work first, or build in a place of your own.\n</context>",
                others.join(", ")
            ));
        }
    }

    /// The turn that started a task: its first message, for a restart or a requeue.
    fn first_brief(&self, t: &Task) -> TaskBrief {
        let base = self.folder_of(&t.channel_id);
        let prompt = self
            .store
            .ws
            .messages(&Place::Task(t.id.clone()))
            .iter()
            .find(|m| m.author != Author::Activity)
            .map(|m| attach::with_note(&m.text, &files_for(&t.folder, &base, &m.attachments)))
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
            instead: false,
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
            } => {
                if let Some(reason) = self.store.ws.cant_write(&channel_id, None, &text) {
                    return Some(HostMessage::Refused { reason });
                }
                match self.save_files(&channel_id, &attachments) {
                    Ok(files) => self.ask(&channel_id, &text, mode, &files, None),
                    Err(reason) => return Some(HostMessage::Refused { reason }),
                }
            }
            ClientMessage::Ask {
                text,
                task_id: Some(task_id),
                attachments,
                ..
            } => {
                // Reply on a task's item in the channel: the words show there, "↳ to" the
                // task, and go on to its agent.
                let t = self.task(&task_id)?;
                if let Some(reason) = self.store.ws.cant_write("", Some(&task_id), &text) {
                    return Some(HostMessage::Refused { reason });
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
                        self.used(&t.channel_id);
                        self.reply(&task_id, &text, Author::You, &files, None)
                    }
                    Err(reason) => return Some(HostMessage::Refused { reason }),
                }
            }
            ClientMessage::Reply {
                task_id,
                text,
                attachments,
            } => {
                if let Some(reason) = self.store.ws.cant_write("", Some(&task_id), &text) {
                    return Some(HostMessage::Refused { reason });
                }
                let channel_id = self
                    .task(&task_id)
                    .map(|t| t.channel_id)
                    .unwrap_or_default();
                match self.save_files(&channel_id, &attachments) {
                    Ok(files) => {
                        self.used(&channel_id);
                        self.reply(&task_id, &text, Author::You, &files, None)
                    }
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
                    self.unsettle_task_item(&t, DROPPED);
                    self.activity(&task_id, "You reopened this task.");
                    self.put(t);
                }
            }
            ClientMessage::Stop { task_id } => {
                self.stop(&task_id, "You stopped this task.");
            }
            ClientMessage::Resume { task_id } => match self.task(&task_id) {
                Some(t) if t.state == TaskState::Stopped => {
                    self.reply(&task_id, "Go on.", Author::You, &[], None);
                }
                Some(t) if t.state == TaskState::Working && !t.queued => self.retry(&t),
                _ => {}
            },
            ClientMessage::AllowFolder { place } => self.try_place(&place),
            ClientMessage::Check { task_id } => {
                if self
                    .task(&task_id)
                    .is_some_and(|t| t.state == TaskState::Working && !t.queued)
                {
                    self.engine(EngineCmd::Check { task_id });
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
            ClientMessage::Seen { task_ids } => {
                for id in task_ids {
                    if let Some(mut t) = self.task(&id)
                        && t.state == TaskState::Done
                        && !t.seen
                    {
                        t.seen = true;
                        self.put_as_is(t);
                    }
                }
            }
            m @ (ClientMessage::NewChat { .. }
            | ClientMessage::BranchChat { .. }
            | ClientMessage::MakeChannel { .. }
            | ClientMessage::Delete { .. }
            | ClientMessage::Undelete { .. }
            | ClientMessage::TakeOffer { .. }) => return refusal(self.chats(m)),
            m @ (ClientMessage::StartFresh { .. }
            | ClientMessage::SaveCheckpoint { .. }
            | ClientMessage::GoBack { .. }
            | ClientMessage::RenameCheckpoint { .. }
            | ClientMessage::DeleteCheckpoint { .. }
            | ClientMessage::Pin { .. }
            | ClientMessage::Remember { .. }
            | ClientMessage::UndoContext { .. }) => return refusal(self.memory(m)),
            m @ (ClientMessage::SetSchedule { .. }
            | ClientMessage::TurnSchedule { .. }
            | ClientMessage::RunSchedule { .. }
            | ClientMessage::DeleteSchedule { .. }) => return refusal(self.schedules(m)),
            m @ (ClientMessage::RenameArtefact { .. }
            | ClientMessage::MoveArtefact { .. }
            | ClientMessage::RemoveArtefact { .. }
            | ClientMessage::RestoreArtefact { .. }
            | ClientMessage::AddArtefacts { .. }
            | ClientMessage::AskArtefact { .. }) => return refusal(self.artefacts(m)),
            m @ (ClientMessage::SetSettings { .. }
            | ClientMessage::AddGroup { .. }
            | ClientMessage::EditGroup { .. }
            | ClientMessage::EditChannel { .. }
            | ClientMessage::ReadInstructions { .. }
            | ClientMessage::WriteInstructions { .. }) => return self.settings_message(m),
            // The connection answers these itself (a document goes to one client only).
            ClientMessage::Hello { .. }
            | ClientMessage::Ping
            | ClientMessage::OpenDocument { .. }
            | ClientMessage::ReadPageFile { .. } => {}
        }
        None
    }

    /// The person's words in a channel or a chat. `note`: they are about an artefact.
    fn ask(
        &mut self,
        channel_id: &str,
        text: &str,
        mode: AskMode,
        files: &[String],
        note: Option<Note>,
    ) {
        let text = text.trim();
        let Some(channel) = self.store.ws.channel(channel_id).cloned() else {
            return;
        };
        if text.is_empty() && files.is_empty() {
            return;
        }
        if context::asks_fresh(text) {
            if let Err(why) = self.start_fresh(channel_id) {
                self.say(Place::Channel(channel.id), Author::Activity, &why, None);
            }
            return;
        }
        // A chat's approval needs its buttons: words typed meanwhile go nowhere. Client
        // routes refuse them before anything is posted; this keeps any other caller
        // (a note on an artefact goes through its own refusal) from posting into the void.
        if channel.chat && channel.ask.as_ref().is_some_and(Ask::only_buttons) {
            return;
        }
        let place = Place::Channel(channel.id.clone());
        let message = self.say_with_files(place.clone(), text, files, note.clone());
        self.used(&channel.id);
        self.sent_by_you(&channel.id, files);
        let slash = text.strip_prefix("/task").map(str::trim);
        if let Some(rest) = slash
            .or((mode == AskMode::Task).then_some(text))
            .filter(|_| !channel.chat)
        {
            if !rest.is_empty() || !files.is_empty() {
                let title = if rest.is_empty() {
                    format!("Look at {}", attach::shown_name(&files[0]))
                } else {
                    title_of(rest)
                };
                let id = self.start_task(
                    &channel,
                    &title,
                    rest,
                    Origin {
                        files,
                        ..Default::default()
                    },
                );
                self.asked.remove(&channel.id);
                self.became_task(&channel.id, &id);
                self.say(place, Author::Coordinator, "", Some(&id));
            }
            return;
        }
        // Words typed while the agent waits on its own question answer it.
        let waits = channel.ask.clone();
        if let Some(ask) = waits.filter(|a| a.needs_place().is_none()) {
            if ask.kind == AskKind::Approval {
                return;
            }
            self.change_channel(&channel.id, |c| c.ask = None);
            self.settle(&place, None, "You answered.");
            self.engine(EngineCmd::AnswerText {
                task_id: channel_key(&channel.id),
                ask_id: ask.id,
                text: attach::with_note(text, files),
            });
            self.ask_next(&channel_key(&channel.id));
            return;
        }
        let title = if text.is_empty() {
            attach::shown_name(&files[0])
        } else {
            text
        };
        if channel.chat
            && files.is_empty()
            && let Some(rule) = self.repeats(text, true)
        {
            // The agent never hears this, so it isn't in what it remembers.
            self.offer(&channel.id, text, Some(rule));
            return;
        }
        self.heard(&channel.id, &message, title);
        let words = attach::with_note(&self.words_about(note.as_ref(), text), files);
        let remembered = self.take_hand_over(&channel.id, &message);
        let mut prompt = self.context(&channel, mode, &remembered);
        if !prompt.is_empty() {
            prompt.push_str("\n\n");
        }
        prompt.push_str(&words);
        // The hand-over may have dropped its session: read it as it stands now.
        let resume = self
            .store
            .ws
            .channel(&channel.id)
            .and_then(|c| c.session.as_ref())
            .map(|s| s.thread.clone());
        self.engine(EngineCmd::Turn(TaskBrief {
            task_id: channel_key(&channel.id),
            title: channel.name.clone(),
            folder: channel.folder.clone(),
            prompt,
            role: if channel.chat {
                Role::Chat
            } else {
                Role::Coordinator
            },
            resume,
            settings: self.store.ws.settings.for_channel(&channel),
            instead: false,
        }));
    }

    /// What the agent should know before each turn: what it is to remember (once, for a new
    /// session), and in a channel the open tasks and how free it is to start new ones. A chat has
    /// no tasks, so its context is empty most times.
    fn context(&self, channel: &Channel, mode: AskMode, remembered: &str) -> String {
        if channel.chat {
            return match remembered {
                "" => String::new(),
                r => format!("<context>\n{r}\n</context>"),
            };
        }
        let tasks = told::tasks(&self.store.ws, &channel.id, self.now());
        let mut out = String::from("<context>\n");
        if !remembered.is_empty() {
            out.push_str(remembered);
            out.push_str("\n\n");
        }
        if tasks.is_empty() {
            out.push_str("This channel has no open tasks.\n");
        } else {
            out.push_str("Open tasks in this channel, as they stand now, newest first:\n");
            for line in tasks {
                out.push_str(&line);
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
        origin: Origin<'_>,
    ) -> String {
        let Origin {
            author,
            files,
            folder,
            schedule_id,
            after,
        } = origin;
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
            seen: false,
            schedule_id: schedule_id.map(str::to_string),
            started_by: Some(if author == Author::You {
                StartedBy::You
            } else {
                StartedBy::Agent
            }),
            folder: folder.clone(),
            after,
            work: None,
            took: None,
        };
        if files.is_empty() {
            self.say(Place::Task(task_id.clone()), author, prompt, None);
        } else {
            self.say_with_files(Place::Task(task_id.clone()), prompt, files, None);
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
            instead: false,
        });
        task_id
    }

    /// Words for a task's session: the person's reply, or a follow-up the agent passes on. A
    /// reply to a finished task asks for a change: it opens again.
    fn reply(
        &mut self,
        task_id: &str,
        text: &str,
        author: Author,
        files: &[String],
        note: Option<Note>,
    ) {
        let text = text.trim();
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        if text.is_empty() && files.is_empty() {
            return;
        }
        if files.is_empty() && note.is_none() {
            self.say(Place::Task(t.id.clone()), author, text, None);
        } else {
            self.say_with_files(Place::Task(t.id.clone()), text, files, note.clone());
            self.sent_by_you(&t.channel_id, files);
        }
        let base = self.folder_of(&t.channel_id);
        let words = attach::with_note(
            &self.words_about(note.as_ref(), text),
            &files_for(&t.folder, &base, files),
        );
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
                if let Some(place) = a.needs_place() {
                    self.add_to_held(place, task_id, &words);
                }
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
            self.ask_next(task_id);
            return;
        }
        // Stopped before it had a session: its agent has not heard what the task is yet.
        let words = if t.state == TaskState::Stopped && t.session.is_none() {
            format!("{}\n\n{words}", self.first_brief(&t).prompt)
        } else {
            words
        };
        let was = t.state;
        if was == TaskState::Stopped {
            // Picked up again by hand: it waits for no other task.
            t.after.clear();
        }
        match was {
            TaskState::Done => self.settle_task_item(&t, "You asked for a change."),
            TaskState::Stopped => self.settle_task_item(&t, "Going on."),
            _ => {}
        }
        t.state = TaskState::Working;
        t.closed = false;
        t.seen = false;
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
            instead: false,
        };
        self.put(t);
        if was == TaskState::Working {
            // It runs: the words steer its turn.
            self.engine(EngineCmd::Turn(brief));
        } else {
            self.worker_turn(brief);
        }
    }

    /// Stops the step a running task is on and lets its agent go on from there: for one that looks
    /// stuck.
    fn retry(&mut self, t: &Task) {
        self.activity(
            &t.id,
            "You stopped the step it was on, and it goes on from there.",
        );
        let brief = TaskBrief {
            task_id: t.id.clone(),
            title: t.title.clone(),
            folder: self.task_folder(t),
            prompt: RETRY.into(),
            resume: t
                .session
                .as_ref()
                .map(|s| s.thread.clone())
                .filter(|th| !th.is_empty()),
            settings: self.settings_for(&t.channel_id),
            instead: true,
            ..Default::default()
        };
        self.live.remove(&t.id);
        self.put(Task {
            work: None,
            ..t.clone()
        });
        self.engine(EngineCmd::Turn(brief));
    }

    fn answer(&mut self, task_id: &str, ask_id: &str, option_id: &str) {
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        let Some(ask) = t.ask.clone().filter(|a| a.id == ask_id) else {
            return; // Answered already, maybe from another device.
        };
        if let Some(place) = ask.needs_place() {
            self.try_place(place);
            return;
        }
        let Some(option) = ask.options.iter().find(|o| o.id == option_id) else {
            return;
        };
        let chose = chose(&ask, option, false);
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
        self.ask_next(task_id);
    }

    fn answer_channel(&mut self, channel_id: &str, ask_id: &str, option_id: &str) {
        let Some(channel) = self.store.ws.channel(channel_id).cloned() else {
            return;
        };
        let Some(ask) = channel.ask.clone().filter(|a| a.id == ask_id) else {
            return;
        };
        if let Some(place) = ask.needs_place() {
            self.try_place(place);
            return;
        }
        let Some(option) = ask.options.iter().find(|o| o.id == option_id) else {
            return;
        };
        let chose = chose(&ask, option, channel.chat);
        let id = channel.id.clone();
        self.change_channel(&id, |c| c.ask = None);
        self.settle(&Place::Channel(id.clone()), None, &chose);
        self.engine(EngineCmd::Answer {
            task_id: channel_key(&id),
            ask_id: ask_id.into(),
            option_id: option_id.into(),
        });
        self.ask_next(&channel_key(&id));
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

    /// Puts a task away. One that is not done is dropped: it stops first, and can be picked up
    /// again.
    fn close(&mut self, task_id: &str) {
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        if t.closed {
            return;
        }
        let dropped = t.state != TaskState::Done;
        if dropped {
            if t.queued {
                self.queue.retain(|b| b.task_id != task_id);
                t.queued = false;
            } else if matches!(t.state, TaskState::Working | TaskState::NeedsYou) {
                // Its agent stops too, so no approval or turn is left behind it.
                self.engine(EngineCmd::Stop {
                    task_id: task_id.into(),
                });
            }
            t.state = TaskState::Stopped;
            t.ask = None;
        }
        t.closed = true;
        self.settle_task_item(&t, if dropped { DROPPED } else { CLOSED });
        self.activity(
            task_id,
            if dropped {
                "You dropped this task."
            } else {
                "You closed this task."
            },
        );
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
        if t.state == TaskState::Stopped {
            t.after.clear();
        }
        let mut brief = self.first_brief(&t);
        brief.resume = None;
        t.state = TaskState::Working;
        t.failure = None;
        t.closed = false;
        t.seen = false;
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
            | EngineEvent::Doing { task_id, .. }
            | EngineEvent::Heard { task_id }
            | EngineEvent::Checked { task_id, .. }
            | EngineEvent::Note { task_id, .. }
            | EngineEvent::Plan { task_id, .. }
            | EngineEvent::Wrote { task_id, .. }
            | EngineEvent::Asks { task_id, .. }
            | EngineEvent::ToolCall { task_id, .. }
            | EngineEvent::NoAccess { task_id, .. }
            | EngineEvent::AskSettled { task_id, .. }
            | EngineEvent::Finished { task_id, .. } => task_id.clone(),
        };
        if let EngineEvent::NoAccess {
            task_id,
            folder,
            ran,
        } = &e
        {
            self.began.remove(task_id);
            self.no_access(task_id, folder, *ran);
            return;
        }
        if matches!(e, EngineEvent::Finished { .. }) {
            self.turns_sent.remove(&key);
        }
        let e = match e {
            EngineEvent::Asks { task_id, ask } => EngineEvent::Asks {
                task_id,
                ask: in_plain_words(ask),
            },
            e => e,
        };
        if let Some(channel) = channel_of(&key) {
            let channel = channel.to_string();
            if !self.hear(&key, &e) {
                self.agent_event(&channel, e);
            }
            return;
        }
        if !self.restarting.contains(&key) && self.hear(&key, &e) {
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
                    let text = by_name(&text, &self.task_folder(&t), !t.folder.is_empty());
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
            // Taken in above.
            EngineEvent::Doing { .. }
            | EngineEvent::Heard { .. }
            | EngineEvent::Checked { .. }
            | EngineEvent::NoAccess { .. } => {}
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
                self.wrote(&folder, task_id, files, chosen);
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
                    if t.ask.is_some() {
                        self.asks_next.entry(task_id).or_default().push_back(ask);
                        return;
                    }
                    self.waits(t, ask);
                    self.pump();
                }
            }
            EngineEvent::AskSettled { task_id, ask_id } => {
                self.not_asked(&task_id, &ask_id);
                if let Some(mut t) = self.task(&task_id)
                    && t.ask.as_ref().is_some_and(|a| a.id == ask_id)
                {
                    t.ask = None;
                    t.state = TaskState::Working;
                    self.settle_task_item(&t, "Settled.");
                    self.put(t);
                    self.ask_next(&task_id);
                }
            }
            EngineEvent::Finished { task_id, result } => {
                self.asks_next.remove(&task_id);
                self.finished(&task_id, result);
                self.began.remove(&task_id);
                self.pump();
            }
        }
    }

    /// Files a conversation made in its running turn.
    fn wrote(&mut self, folder: &str, key: String, files: Vec<Document>, chosen: bool) {
        let made = self.written.entry(key).or_default();
        let list = if chosen {
            &mut made.chosen
        } else {
            &mut made.wrote
        };
        for mut d in files {
            d.path = relative(&d.path, folder);
            list.retain(|o| o.path != d.path);
            list.push(d);
        }
    }

    /// The files a chat's turn made go under its last words.
    fn chat_made(&mut self, channel: &Channel) {
        let key = channel_key(&channel.id);
        let made = self.written.remove(&key).unwrap_or_default();
        let docs = self.results(&key, Some(&channel.folder), made);
        let docs = self.made(&channel.id, None, docs);
        if docs.is_empty() {
            return;
        }
        let names: Vec<String> = docs
            .iter()
            .map(|d| hoomate_core::document::file_name(&d.path))
            .collect();
        self.answered(&channel.id, &format!("Wrote {}", names.join(", ")));
        let place = Place::Channel(channel.id.clone());
        let last = self
            .store
            .ws
            .messages(&place)
            .last()
            .filter(|m| m.author == Author::Coordinator && m.note.is_none())
            .cloned();
        let mut m = last.unwrap_or_else(|| Message {
            id: String::new(),
            author: Author::Coordinator,
            text: "Here it is.".into(),
            at: self.now(),
            ..Default::default()
        });
        if m.id.is_empty() {
            m.id = self.store.id("m");
        }
        m.documents = docs;
        self.store.commit(Change::Message { place, message: m });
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
                let own = t.folder.is_empty().then(|| self.folder_of(&t.channel_id));
                let docs = self.results(task_id, own.as_deref(), made);
                let docs = self.made(&t.channel_id, Some(task_id), docs);
                t.state = TaskState::Done;
                t.closed = false;
                t.seen = false;
                t.failure = None;
                let text = if t.summary.is_empty() || t.summary == "Working on it." {
                    format!("{} is done.", t.title)
                } else {
                    t.summary.clone()
                };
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
            EngineEvent::Doing { .. }
            | EngineEvent::Heard { .. }
            | EngineEvent::Checked { .. }
            | EngineEvent::NoAccess { .. } => {}
            EngineEvent::Started { session, .. } => {
                self.change_channel(&channel.id, |c| c.session = Some(session));
            }
            EngineEvent::Said { .. } if self.offered.contains(&channel.id) => {}
            EngineEvent::Said { text, .. } => {
                let text = by_name(&text, &channel.folder, false);
                self.answered(&channel.id, &text);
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
            EngineEvent::Wrote {
                task_id,
                files,
                chosen,
            } if channel.chat => self.wrote(&channel.folder, task_id, files, chosen),
            EngineEvent::Wrote { .. } | EngineEvent::Plan { .. } => {}
            EngineEvent::Asks { task_id, ask } => {
                if ask.kind == AskKind::Approval && !channel.chat {
                    // A channel's agent only reads: changes are a task's work, so its
                    // approvals are declined. A chat's agent may write in the chat's
                    // folder, so its approval goes to the person like any other ask.
                    self.engine(EngineCmd::Answer {
                        task_id,
                        ask_id: ask.id,
                        option_id: DECLINE.into(),
                    });
                    // Quietly: the person needs no line about a request they never saw.
                    return;
                }
                if channel.ask.is_some() {
                    self.asks_next.entry(task_id).or_default().push_back(ask);
                    return;
                }
                self.channel_waits(&channel, ask);
            }
            EngineEvent::AskSettled { task_id, ask_id } => {
                self.not_asked(&task_id, &ask_id);
                if channel.ask.as_ref().is_some_and(|a| a.id == ask_id) {
                    self.change_channel(&channel.id, |c| c.ask = None);
                    self.settle(&place, None, "Settled.");
                    self.ask_next(&task_id);
                }
            }
            EngineEvent::Finished { task_id, result } => {
                self.offered.remove(&channel.id);
                self.asks_next.remove(&task_id);
                if channel.chat {
                    self.chat_made(&channel);
                }
                self.began.remove(&task_id);
                self.answered_all(&task_id);
                // Tasks it started but said nothing about still get their card.
                for (task_id, line) in self.cards.remove(&channel.id).unwrap_or_default() {
                    self.say(place.clone(), Author::Coordinator, &line, Some(&task_id));
                }
                if channel.ask.is_some() {
                    self.change_channel(&channel.id, |c| c.ask = None);
                    self.settle(&place, None, "The question ended.");
                }
                if let Err(reason) = result
                    && reason != "stopped"
                {
                    self.say(
                        place,
                        Author::Activity,
                        &format!("I could not answer: {}.", shown::reason(&reason)),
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
            tools::OFFER_CHANNEL if channel.chat => {
                let (said, files) = self
                    .asked
                    .get(&channel.id)
                    .and_then(|id| {
                        self.store
                            .ws
                            .messages(&Place::Channel(channel.id.clone()))
                            .iter()
                            .find(|m| m.id == *id)
                    })
                    .map(|m| (m.text.clone(), !m.attachments.is_empty()))
                    .unwrap_or_default();
                let words = if said.is_empty() { arg("work") } else { said };
                if words.is_empty() {
                    return ("offer_channel needs work.".into(), false);
                }
                // A schedule keeps words only: with a file, the work is done once.
                let rule = self.repeats(&words, false).filter(|_| !files);
                self.offer(&channel.id, &words, rule);
                self.answered(&channel.id, "Offered to a channel.");
                self.offered.insert(channel.id.clone());
                (
                    "The person sees a button that hands this to a channel. End your turn now."
                        .into(),
                    true,
                )
            }
            _ if channel.chat => (format!("A chat has no tool {tool}."), false),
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
                let mut after = Vec::new();
                for id in args
                    .get("after")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let id = id.as_str().unwrap_or_default().trim();
                    match own(self, id) {
                        Some(t) if t.state == TaskState::Done => {}
                        Some(t) => after.push(t.id),
                        None => {
                            return (format!("There is no task {id} in this channel."), false);
                        }
                    }
                }
                let id = self.start_task(
                    channel,
                    &title,
                    &brief,
                    Origin {
                        author: Author::Coordinator,
                        folder,
                        after,
                        ..Default::default()
                    },
                );
                self.became_task(&channel.id, &id);
                let line = String::new();
                self.cards
                    .entry(channel.id.clone())
                    .or_default()
                    .push((id.clone(), line));
                let note = match self.store.ws.task(&id).filter(|t| t.queued) {
                    Some(t) => format!(" {}.", board::line(&self.store.ws, t)),
                    None => String::new(),
                };
                (format!("Started task {id}: {title}.{note}"), true)
            }
            tools::TASK_LOOK => {
                let id = arg("task_id");
                match own(self, &id) {
                    Some(t) => (told::look(&self.store.ws, &t, self.now()), true),
                    None => (format!("There is no task {id} in this channel."), false),
                }
            }
            tools::TASK_MESSAGE => {
                let (id, text) = (arg("task_id"), arg("text"));
                let Some(t) = own(self, &id) else {
                    return (format!("There is no task {id} in this channel."), false);
                };
                if text.is_empty() {
                    return ("task_message needs text.".into(), false);
                }
                self.reply(&t.id, &text, Author::Coordinator, &[], None);
                self.became_task(&channel.id, &t.id);
                let line = String::new();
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

    /// An engine call failed (hoocode missing, a crashed server). `ask_id` is the ask
    /// a failed Answer/AnswerText concerned, if the failure was one.
    pub fn engine_failed(&mut self, task_id: &str, error: &str, ask_id: Option<&str>) {
        if ask_id.is_none() {
            // The turn is over, or never began: the next one has its own start.
            self.began.remove(task_id);
            self.answered_all(task_id);
        }
        if let Some(channel) = channel_of(task_id) {
            self.offered.remove(channel);
            if self.store.ws.channel(channel).is_some() {
                // What it was to remember may not have reached it: say it again next time.
                self.change_channel(channel, |c| {
                    c.context.hand_over = c.session.is_none() && !c.context.items.is_empty();
                });
                // Drop the channel's ask only when the failed call was the answer to
                // that very ask: a failed answer has already taken it off the engine's
                // book (or hoocode is unreachable), so it can no longer be answered.
                // Any other failure (a Turn steered just before the Asks event landed)
                // leaves hoocode blocked on the open ask, which stays.
                let open_ask = self
                    .store
                    .ws
                    .channel(channel)
                    .and_then(|c| c.ask.as_ref().map(|a| a.id.clone()));
                if open_ask.is_some() && open_ask.as_deref() == ask_id {
                    self.drop_channel_ask(channel, "The question ended.");
                    self.ask_next(task_id);
                }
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

    /// Shows what an agent asked while the question before it was open.
    fn ask_next(&mut self, key: &str) {
        let Some(next) = self.asks_next.get_mut(key).and_then(VecDeque::pop_front) else {
            return;
        };
        if let Some(channel) = channel_of(key) {
            if let Some(c) = self.store.ws.channel(channel).cloned() {
                self.channel_waits(&c, next);
            }
        } else if let Some(t) = self.task(key) {
            self.waits(t, next);
        }
    }

    /// A question that waited its turn was settled some other way.
    fn not_asked(&mut self, key: &str, ask_id: &str) {
        if let Some(asks) = self.asks_next.get_mut(key) {
            asks.retain(|a| a.id != ask_id);
        }
    }

    /// The channel's or chat's own agent waits on the person.
    fn channel_waits(&mut self, channel: &Channel, mut ask: Ask) {
        let place = Place::Channel(channel.id.clone());
        if channel.chat {
            // "Approve for this task" is wrong in a chat; the id stays the same.
            for option in &mut ask.options {
                if option.id == APPROVE_TASK {
                    option.label = "Approve for this chat".into();
                }
            }
        }
        self.alerts
            .needs_you(&self.store.ws.settings.alerts, &channel.name, &ask.question);
        self.settle(&place, None, "Moved on.");
        let ask_id = ask.id.clone();
        let text = ask.question.clone();
        self.change_channel(&channel.id, |c| c.ask = Some(ask));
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

fn refusal(done: Result<(), String>) -> Option<HostMessage> {
    done.err().map(|reason| HostMessage::Refused { reason })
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

/// The line an answered ask settles to: "You approved for this task." (or "…for this
/// chat." in a chat) for an approval, "You chose Start a task." for a question.
fn chose(ask: &hoomate_protocol::Ask, option: &hoomate_protocol::AskOption, chat: bool) -> String {
    if ask.kind == AskKind::Approval {
        match option.id.as_str() {
            hoomate_engine::APPROVE => return "You approved.".into(),
            hoomate_engine::APPROVE_TASK => {
                return if chat {
                    "You approved for this chat.".into()
                } else {
                    "You approved for this task.".into()
                };
            }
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

/// A folder's path, and its path without links where that is another one: on a Mac an agent in
/// `/var/x` also says `/private/var/x`.
fn paths_of(folder: &str) -> Vec<String> {
    let folder = folder.trim_end_matches('/');
    if folder.len() < 2 {
        return Vec::new();
    }
    let real = std::fs::canonicalize(folder)
        .ok()
        .and_then(|p| p.to_str().map(str::to_string))
        .filter(|real| real != folder);
    [Some(folder.to_string()), real]
        .into_iter()
        .flatten()
        .collect()
}

fn relative(path: &str, folder: &str) -> String {
    paths_of(folder)
        .iter()
        .find_map(|f| path.strip_prefix(f.as_str())?.strip_prefix('/'))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// `text` with `to` for each `from` that begins a path, never one inside a longer path.
fn swap_path(text: &str, from: &str, to: &str) -> String {
    let inside = |c: char| c.is_alphanumeric() || "/_-.~%".contains(c);
    let mut out = String::new();
    let mut at = 0;
    for (i, _) in text.match_indices(from) {
        if i < at || text[..i].chars().next_back().is_some_and(inside) {
            continue;
        }
        out.push_str(&text[at..i]);
        out.push_str(to);
        at = i + from.len();
    }
    out + &text[at..]
}

/// An agent's words with the files of its folder by their own names: "Saved to owl.png", not "Saved
/// to /Users/ann/hoomate/channels/birds/owl.png". The apps open a link by its path in the channel's
/// folder; `elsewhere`, a task in a folder of its own, it keeps its whole path.
fn by_name(text: &str, folder: &str, elsewhere: bool) -> String {
    let paths = paths_of(folder);
    let Some(whole) = paths.first().map(|f| format!("{f}/")) else {
        return text.to_string();
    };
    let mut text = text.to_string();
    for f in &paths {
        for from in [
            format!("file://{}/", f.replace(' ', "%20")),
            format!("file://{f}/"),
            format!("{f}/"),
        ] {
            text = swap_path(&text, &from, &whole);
        }
    }
    // The folder itself keeps its path.
    let short = |text: &str| -> String {
        let mut out = String::new();
        for (i, part) in text.split(&whole).enumerate() {
            let named = part.starts_with(|c: char| c.is_alphanumeric() || c == '_');
            let inside = out.ends_with(|c: char| c.is_alphanumeric() || "/_-.~%".contains(c));
            if i > 0 && (!named || inside) {
                out.push_str(&whole);
            }
            out.push_str(part);
        }
        out
    };
    let parts: Vec<String> = text
        .split("](")
        .enumerate()
        .map(|(i, part)| match part.strip_prefix(&whole) {
            Some(rest) if i > 0 && elsewhere => format!("{whole}{}", short(rest)),
            _ => short(part),
        })
        .collect();
    parts.join("](")
}

/// `text` without "Status: complete" in front: that a task is done is said beside its words.
fn without_status(text: &str) -> &str {
    let plain = text.trim_start_matches(['*', '_', ' ']);
    let Some(head) = plain.get(..7).filter(|h| h.eq_ignore_ascii_case("status:")) else {
        return text;
    };
    let rest = plain[head.len()..].trim_start_matches(['*', '_', ' ']);
    let word = rest
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default();
    let good = ["complete", "completed", "done", "success", "successful"];
    let after = &rest[word.len()..];
    let ends = after
        .trim_start_matches(['*', '_', ' '])
        .starts_with(['.', '\n', '—', '–', ',', ';', '!']);
    if good.contains(&word.to_lowercase().as_str()) && (ends || after.trim_matches('*').is_empty())
    {
        after.trim_start_matches(|c: char| !c.is_alphanumeric() && !"[`\"“(/~$".contains(c))
    } else {
        text
    }
}

/// A task's one-line summary from its worker's words: the first paragraph, without code or
/// commands, cut short. Of a list, its first point. Words that only lead to what follows ("The
/// report:") are left out when something does. It ends with "…" when the task's page has more. None
/// when nothing but code is left.
fn summary_of(text: &str) -> Option<String> {
    let text = hoomate_core::shown::prose(text);
    let mark = |l: &str| {
        ["- ", "* ", "• "]
            .iter()
            .any(|m| l.trim_start().starts_with(m))
    };
    let mut parts: Vec<String> = Vec::new();
    for p in text.split("\n\n") {
        let p = without_status(p.trim());
        if mark(p) {
            parts.extend(p.lines().filter_map(|l| {
                let l = l.trim_start();
                let l = l.strip_prefix(['-', '*', '•']).unwrap_or(l).trim();
                // A point about the status is no result.
                (without_status(l).len() == l.len()).then(|| l.to_string())
            }));
        } else {
            parts.push(p.replace('\n', " ").trim().to_string());
        }
    }
    parts.retain(|p| !p.is_empty());
    let leads = |p: &String| p.trim_end_matches(['*', '_']).ends_with(':');
    let at = parts.iter().position(|p| !leads(p)).unwrap_or(0);
    let short = cut(parts.get(at)?.trim_start_matches("> "), 160);
    if at + 1 < parts.len() && !short.ends_with('…') {
        return Some(format!("{short} …"));
    }
    Some(short)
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

pub mod access;
mod artefacts;
mod chats;
mod live;
mod memory;
mod reorganise;
mod schedules;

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

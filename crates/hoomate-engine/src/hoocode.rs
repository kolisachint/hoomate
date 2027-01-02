//! The real engine: hoocode's app-server.
//!
//! One `hoocode app-server` process per channel folder, started on first use with the folder
//! as its working directory (so the folder's AGENTS.md and `.hoocode/` settings apply). Each
//! conversation (a task's worker, a channel's coordinator) is one app-server thread in it, kept
//! for the conversation's life: a new message steers the running turn or starts the next turn in
//! the same thread, and after a restart the thread is reopened with `thread/resume`. The thread's
//! `sessionId` is what `hoocode --session` opens. Approval requests become the task's ask with
//! three buttons; the answer goes back as the request's result (`accept`, `acceptForSession` or
//! `decline`). The model's questions (`item/tool/requestUserInput`, asked for with
//! `capabilities.requestUserInput` at `initialize`) become one ask per question, its options as
//! buttons. A channel agent's thread gets hoomate's own tools ([`crate::channel_tools`]) as
//! `dynamicTools`, a read-only sandbox, and each call comes back as [`EngineEvent::ToolCall`].
//!
//! A session that has been idle for a while (no running turn, no open question; 30 minutes by
//! default) is closed with `thread/unsubscribe`, and a folder's app-server stops once none of its
//! sessions is open. The next message reopens the session with `thread/resume`, as after a
//! restart, so nothing is lost but the memory and the process.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use hoomate_protocol::{
    Ask, AskKind, AskOption, AskWhen, Document, ModelChoice, OptionStyle, PostToChannel, SessionRef,
};
use serde_json::{Value, json};

use crate::appserver::{Connection, Incoming};
use crate::procs::Procs;
use crate::{
    APPROVE, APPROVE_TASK, Alive, DECLINE, Engine, EngineError, EngineEvent, REOPEN_FAILED, Role,
    TaskBrief, approval_options, channel_tools, chat_tools,
};

/// An ask the person has not answered yet.
struct Open {
    task: String,
    /// The server request's id: answered when the ask settles.
    request: Value,
    what: Pending,
}

enum Pending {
    Approval,
    /// One question of a `requestUserInput` request. The questions go one at a time; the
    /// request is answered after the last.
    Question {
        questions: Vec<Question>,
        at: usize,
        answers: serde_json::Map<String, Value>,
    },
}

struct Question {
    id: String,
    header: String,
    text: String,
    /// (label, description, recommended)
    options: Vec<(String, String, bool)>,
}

impl Question {
    fn parse(v: &Value) -> Option<Question> {
        let str_of = |k: &str| {
            v.get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let options = v
            .get("options")
            .and_then(Value::as_array)
            .map(|o| {
                o.iter()
                    .filter_map(|o| {
                        let label = o.get("label").and_then(Value::as_str)?.to_string();
                        let desc = o.get("description").and_then(Value::as_str).unwrap_or("");
                        let rec = o.get("recommended").and_then(Value::as_bool) == Some(true);
                        Some((label, desc.trim().to_string(), rec))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Question {
            id: v.get("id").and_then(Value::as_str)?.to_string(),
            header: str_of("header"),
            text: str_of("question"),
            options,
        })
    }

    fn ask(&self, id: String) -> Ask {
        let (question, mut detail) = match (self.header.is_empty(), self.text.is_empty()) {
            (false, false) if self.header != self.text => (self.header.clone(), self.text.clone()),
            (true, _) => (self.text.clone(), String::new()),
            _ => (self.header.clone(), String::new()),
        };
        for (label, desc, _) in &self.options {
            if !desc.is_empty() {
                if !detail.is_empty() {
                    detail.push('\n');
                }
                detail.push_str(&format!("{label}: {desc}"));
            }
        }
        Ask {
            id,
            kind: AskKind::Input,
            question,
            detail,
            options: self
                .options
                .iter()
                .enumerate()
                .map(|(i, (label, _, rec))| AskOption {
                    id: format!("o{i}"),
                    label: label.clone(),
                    style: if *rec {
                        OptionStyle::Primary
                    } else {
                        OptionStyle::Default
                    },
                })
                .collect(),
        }
    }
}

/// Where a task's work stands, as the reader thread and the engine both see it.
#[derive(Default)]
struct Book {
    /// app-server thread id -> task id.
    tasks_by_thread: HashMap<String, String>,
    /// task id -> (thread id, folder).
    threads: HashMap<String, (String, String)>,
    /// task id -> the running turn's id.
    turns: HashMap<String, String>,
    /// ask id -> what it answers.
    asks: HashMap<String, Open>,
    next_ask: u64,
    /// tool call id -> (task id, the server request's id).
    calls: HashMap<String, (String, Value)>,
    /// task id -> when its session last did something.
    used: HashMap<String, Instant>,
    /// task id -> when its running turn last sent an event.
    heard: HashMap<String, Instant>,
    /// task id -> when the host last heard of a sign of life ([`EngineEvent::Heard`]).
    told: HashMap<String, Instant>,
    /// task id -> the steps that run now, oldest first: the item's id and its words.
    steps: HashMap<String, Vec<(String, String)>>,
    /// task id -> how many helpers (hoocode's subagents) its running turn sent off to work beside
    /// it. hoocode holds the turn open until they are back, and says nothing of them meanwhile.
    helpers: HashMap<String, usize>,
    /// Tasks whose running turn was interrupted because a new one takes over at once.
    replaced: HashSet<String>,
    /// Turns given up on without their end (they would not stop): task id -> turn ids. Their
    /// late end is not news, whatever runs by then.
    let_go: HashMap<String, HashSet<String>>,
    /// Pictures and videos that hoocode still makes, by task id. hoocode makes them in the background
    /// (1.0.26): the turn can end first, and hoocode starts another one when a picture is there.
    /// Until then the work is not finished.
    drawing: HashMap<String, Drawing>,
    /// folder -> which of its hoocodes serves it now. The end of an earlier one is no news.
    serving: HashMap<String, u64>,
    /// Folders whose hoocode ended by itself: the next message starts another one.
    dead: HashSet<String>,
    /// folder -> what its hoocode's commands were at the last look.
    procs: HashMap<String, Procs>,
    /// folder -> the process of the hoocode that serves it.
    pids: HashMap<String, u32>,
}

/// How long a command runs before its process is looked up. Most are over by then.
const SETTLED: Duration = Duration::from_millis(1500);

/// Notes the processes of a command that just began, so that they can be ended if hoocode dies
/// before the next regular look.
fn note_processes(book: &Arc<Mutex<Book>>, folder: &str, task_id: &str, step: &str) {
    let (book, folder) = (book.clone(), folder.to_string());
    let (task_id, step) = (task_id.to_string(), step.to_string());
    let _ = std::thread::Builder::new()
        .name("hoomate-processes".into())
        .spawn(move || {
            std::thread::sleep(SETTLED);
            let pid = {
                let b = lock(&book);
                let runs = b
                    .steps
                    .get(&task_id)
                    .is_some_and(|s| s.iter().any(|(id, _)| *id == step));
                b.pids.get(&folder).copied().filter(|_| runs)
            };
            if let Some(now) = pid.and_then(Procs::under) {
                let mut b = lock(&book);
                if b.pids.get(&folder).copied() == pid {
                    b.procs.insert(folder, now);
                }
            }
        });
}

/// The pictures on their way for one task.
#[derive(Default)]
struct Drawing {
    /// Where each one will be, and what it shows.
    to_come: Vec<(String, String)>,
    /// Turns that have to end before the work can: the one that asked, and one for each picture,
    /// which hoocode starts when it is there or failed.
    turns: usize,
    /// When the last turn ended, with nothing else running.
    since: Option<Instant>,
}

/// How long a picture may take after its turn: hoocode gives one up after 4 minutes, and a video
/// after 10.
const DRAWING: Duration = Duration::from_secs(270);
const FILMING: Duration = Duration::from_secs(630);

fn is_video_name(path: &str) -> bool {
    let name = path.to_ascii_lowercase();
    [".mp4", ".mov", ".m4v", ".webm"]
        .iter()
        .any(|e| name.ends_with(e))
}

/// The kind of a file that hoocode made.
fn made_kind(path: &str) -> String {
    if is_video_name(path) {
        "video".into()
    } else {
        "image".into()
    }
}

/// A picture's or video's file, once it is there. A picture's provider decides its ending.
fn drawn(path: &str) -> Option<String> {
    let stem = path.rsplit_once('.').map_or(path, |(stem, _)| stem);
    let ends = ["png", "jpg", "jpeg", "webp", "gif"];
    let mut paths = std::iter::once(path.to_string()).chain(ends.map(|e| format!("{stem}.{e}")));
    paths.find(|p| std::path::Path::new(p).is_file())
}

impl Book {
    /// The task's pictures that are there now.
    fn take_drawn(&mut self, task_id: &str) -> Vec<Document> {
        let mut found = Vec::new();
        if let Some(d) = self.drawing.get_mut(task_id) {
            d.to_come.retain(|(path, shows)| match drawn(path) {
                Some(path) => {
                    found.push(Document {
                        kind: made_kind(&path),
                        path,
                        title: shows.clone(),
                    });
                    false
                }
                None => true,
            });
        }
        found
    }

    /// A picture is on its way.
    fn draws(&mut self, task_id: &str, picture: (String, String)) {
        let d = self.drawing.entry(task_id.to_string()).or_insert(Drawing {
            turns: 1,
            ..Default::default()
        });
        d.to_come.push(picture);
        d.turns += 1;
    }

    /// Whether the turn that just ended leaves pictures to wait for.
    fn still_draws(&mut self, task_id: &str, now: Instant) -> bool {
        let Some(d) = self.drawing.get_mut(task_id) else {
            return false;
        };
        d.turns = d.turns.saturating_sub(1);
        d.since = Some(now);
        if d.to_come.is_empty() || d.turns == 0 {
            self.drawing.remove(task_id);
            return false;
        }
        true
    }

    /// Tasks whose pictures did not come in time.
    fn gave_up_drawing(&mut self, now: Instant) -> Vec<String> {
        let late: Vec<String> = self
            .drawing
            .iter()
            .filter(|(t, _)| !self.turns.contains_key(*t))
            .filter(|(_, d)| {
                let film = d.to_come.iter().any(|(path, _)| is_video_name(path));
                let most = if film { FILMING } else { DRAWING };
                d.since
                    .is_some_and(|at| now.saturating_duration_since(at) >= most)
            })
            .map(|(t, _)| t.clone())
            .collect();
        for t in &late {
            self.drawing.remove(t);
        }
        late
    }

    /// What a task's agent does right now, in the past tense of an activity line: its newest step,
    /// else the helpers it gave parts to. Empty: it thinks. How many of them are back is not
    /// known, so the words hold for the whole turn.
    fn doing(&self, task_id: &str) -> String {
        let steps = self.steps.get(task_id).map_or(&[][..], Vec::as_slice);
        let helps = |w: &str| w.starts_with(GAVE_A_PART);
        if let Some((_, words)) = steps.iter().rev().find(|(_, w)| !helps(w)) {
            return words.clone();
        }
        let waited_for = steps.iter().filter(|(_, w)| helps(w)).count();
        match waited_for + self.helpers.get(task_id).copied().unwrap_or(0) {
            0 => String::new(),
            1 => "Worked with a helper".into(),
            n => format!("Worked with {n} helpers"),
        }
    }

    fn touch(&mut self, task_id: &str) {
        self.used.insert(task_id.to_string(), Instant::now());
    }

    /// How long a task's running turn has said nothing, or `None` when nothing runs or the turn
    /// rightly waits (on the person's answer, or on one of hoomate's own tools).
    fn silent_for(&self, task_id: &str, now: Instant) -> Option<Duration> {
        if !self.turns.contains_key(task_id)
            || self.asks.values().any(|o| o.task == task_id)
            || self.calls.values().any(|(owner, _)| owner == task_id)
        {
            return None;
        }
        // The later of the turn's last event and the last thing sent to it (an answer, a steer):
        // a turn that just got its answer is not silent.
        let since = match (self.heard.get(task_id), self.used.get(task_id)) {
            (Some(h), Some(u)) => (*h).max(*u),
            (Some(t), None) | (None, Some(t)) => *t,
            (None, None) => return None,
        };
        Some(now.saturating_duration_since(since))
    }

    /// Forgets a running turn without waiting for its end.
    fn let_go(&mut self, task_id: &str) {
        if let Some(turn) = self.turns.remove(task_id) {
            self.let_go
                .entry(task_id.to_string())
                .or_default()
                .insert(turn);
        }
        self.heard.remove(task_id);
        self.steps.remove(task_id);
        self.helpers.remove(task_id);
    }

    /// Open sessions with nothing running or waiting that were last used before `before`.
    fn idle(&self, before: Instant) -> Vec<String> {
        self.threads
            .keys()
            .filter(|t| !self.turns.contains_key(*t) && !self.drawing.contains_key(*t))
            .filter(|t| !self.asks.values().any(|o| o.task == **t))
            .filter(|t| !self.calls.values().any(|(owner, _)| owner == *t))
            .filter(|t| self.used.get(*t).is_none_or(|at| *at <= before))
            .cloned()
            .collect()
    }

    fn drop_task(&mut self, task_id: &str) -> Option<(String, String)> {
        let gone = self.threads.remove(task_id);
        if let Some((thread, _)) = &gone {
            self.tasks_by_thread.remove(thread);
        }
        self.turns.remove(task_id);
        self.used.remove(task_id);
        self.heard.remove(task_id);
        self.told.remove(task_id);
        self.steps.remove(task_id);
        self.helpers.remove(task_id);
        self.replaced.remove(task_id);
        self.let_go.remove(task_id);
        self.drawing.remove(task_id);
        // Its open asks and tool calls belong to the old thread: nothing can answer them now.
        self.asks.retain(|_, o| o.task != task_id);
        self.calls.retain(|_, (owner, _)| owner != task_id);
        gone
    }

    fn new_ask_id(&mut self) -> String {
        self.next_ask += 1;
        format!("ask{}", self.next_ask)
    }
}

/// How long a session may sit idle before it is closed.
pub const IDLE_AFTER: Duration = Duration::from_secs(30 * 60);

/// A running turn that says nothing for this long is asked about: a long command says nothing, and
/// so does a hoocode that hangs. No turn is ever stopped for it.
pub const ASK_AFTER: Duration = Duration::from_secs(45);

/// How long hoocode may take to answer whether a turn runs, or to take an interrupt.
const ANSWER: Duration = Duration::from_secs(10);

/// At most one [`EngineEvent::Heard`] in this time for each task.
const TELL_EVERY: Duration = Duration::from_secs(15);

/// Whether the system refuses to open a folder.
fn refused(folder: &str) -> bool {
    std::fs::read_dir(folder).is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The oldest hoocode with everything hoomate uses: client tools, questions, thread run
/// states and per-thread sandbox and approval settings.
pub const HOOCODE_MIN: (u32, u32, u32) = (1, 0, 12);

/// The first hoocode with the `on-first-request` approval policy (Settings' "Ask once per
/// task"). An older one gets `on-request` instead.
pub const HOOCODE_ONCE: (u32, u32, u32) = (1, 0, 14);
/// The first hoocode that gives a session's `developerInstructions` to the model. An older one
/// takes them and drops them, so the first message carries them.
pub const HOOCODE_INSTRUCTIONS: (u32, u32, u32) = (1, 0, 15);

/// A hoocode's version, read from its `userAgent` ("hoocode/1.0.12 …"): the text and its
/// numbers. `None` when the user agent carries no version.
fn version_of(agent: &str) -> Option<(String, (u32, u32, u32))> {
    let version = agent
        .strip_prefix("hoocode/")
        .and_then(|v| v.split_whitespace().next())?;
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u32>().ok());
    let (Some(Some(a)), Some(Some(b)), Some(Some(c))) = (parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    Some((version.to_string(), (a, b, c)))
}

/// Refuses a hoocode older than [`HOOCODE_MIN`], read from its `userAgent`. A user agent
/// without a version is let through.
fn check_version(agent: &str) -> Result<(), EngineError> {
    let Some((version, v)) = version_of(agent) else {
        return Ok(());
    };
    if v < HOOCODE_MIN {
        let (x, y, z) = HOOCODE_MIN;
        return Err(EngineError(format!(
            "hoomate needs hoocode {x}.{y}.{z} or newer, and this laptop has {version}. Update hoocode and try again."
        )));
    }
    Ok(())
}

struct Server {
    conn: Arc<Connection>,
    child: Option<Child>,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(c) = self.child.as_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Starts a connection to an app-server for a folder (a real process, or a fake in tests).
pub type Spawner = Box<
    dyn FnMut(&str, Box<dyn Fn(Incoming) + Send>) -> io::Result<(Arc<Connection>, Option<Child>)>
        + Send,
>;

pub struct HoocodeEngine {
    events: Sender<EngineEvent>,
    book: Arc<Mutex<Book>>,
    /// folder -> its server.
    servers: HashMap<String, Server>,
    spawner: Spawner,
    idle_after: Duration,
    /// [`ASK_AFTER`], and how long a replaced turn may take to end (shorter in tests).
    ask_after: Duration,
    interrupt_wait: Duration,
    looked: Option<Instant>,
    /// Why hoocode did not start the last time.
    trouble: Option<String>,
    /// The version the last hoocode started reported, if it said.
    hoocode: Option<(String, (u32, u32, u32))>,
}

impl HoocodeEngine {
    /// Whether the hoocode last started takes `on-first-request`. Unknown: yes.
    fn uses_instructions(&self) -> bool {
        self.hoocode
            .as_ref()
            .is_some_and(|(_, v)| *v >= HOOCODE_INSTRUCTIONS)
    }

    fn supports_once(&self) -> bool {
        self.hoocode
            .as_ref()
            .is_none_or(|(_, v)| *v >= HOOCODE_ONCE)
    }

    /// Runs `bin app-server` (normally `hoocode`) in each channel folder.
    pub fn new(bin: impl Into<PathBuf>, events: Sender<EngineEvent>) -> Self {
        let bin = bin.into();
        let spawner: Spawner = Box::new(move |folder, handler| {
            if !std::path::Path::new(folder).exists() {
                return Err(io::Error::other(format!(
                    "the folder {folder} is not there any more"
                )));
            }
            let mut child = Command::new(&bin)
                .arg("app-server")
                .current_dir(folder)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| {
                    let why = match e.kind() {
                        io::ErrorKind::NotFound => {
                            "hoocode isn't installed on this computer, or hoomate can't find it"
                                .to_string()
                        }
                        _ => format!("hoocode can't start on this computer: {e}"),
                    };
                    io::Error::new(e.kind(), why)
                })?;
            let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
                return Err(io::Error::other("hoocode's pipes are missing"));
            };
            let conn = Connection::new(stdout, stdin, handler)?;
            Ok((conn, Some(child)))
        });
        Self::with_spawner(spawner, events)
    }

    pub fn with_spawner(spawner: Spawner, events: Sender<EngineEvent>) -> Self {
        HoocodeEngine {
            events,
            book: Arc::default(),
            servers: HashMap::new(),
            spawner,
            idle_after: IDLE_AFTER,
            ask_after: ASK_AFTER,
            interrupt_wait: Duration::from_secs(5),
            looked: None,
            trouble: None,
            hoocode: None,
        }
    }

    /// Asks about silent turns after `ask` instead of [`ASK_AFTER`] (tests).
    pub fn ask_after(mut self, ask: Duration) -> Self {
        self.ask_after = ask;
        self.interrupt_wait = Duration::from_millis(500);
        self
    }

    /// Closes sessions after `idle` instead of [`IDLE_AFTER`].
    pub fn idle_after(mut self, idle: Duration) -> Self {
        self.idle_after = idle;
        self
    }

    /// Lets go of the hoocodes that ended by themselves, with their sessions: the next message
    /// reopens a session in a new one. Before, every message went to the dead one.
    fn clear_dead(&mut self) {
        let mut b = lock(&self.book);
        for folder in std::mem::take(&mut b.dead) {
            self.servers.remove(&folder);
            let gone: Vec<String> = b
                .threads
                .iter()
                .filter(|(_, (_, f))| *f == folder)
                .map(|(t, _)| t.clone())
                .collect();
            for t in gone {
                b.drop_task(&t);
            }
        }
    }

    fn server(&mut self, folder: &str) -> Result<Arc<Connection>, EngineError> {
        let made = self.serve(folder);
        // A folder that is gone is the task's trouble, not hoocode's.
        self.trouble = match &made {
            Err(e) if std::path::Path::new(folder).is_dir() => Some(e.0.clone()),
            _ => None,
        };
        made
    }

    fn serve(&mut self, folder: &str) -> Result<Arc<Connection>, EngineError> {
        if let Some(s) = self.servers.get(folder) {
            return Ok(s.conn.clone());
        }
        let book = self.book.clone();
        let events = self.events.clone();
        let folder_key = folder.to_string();
        let turn = {
            let mut b = lock(&self.book);
            let turn = b.serving.get(folder).map_or(1, |n| n + 1);
            b.serving.insert(folder_key.clone(), turn);
            turn
        };
        let handler: Box<dyn Fn(Incoming) + Send> = Box::new(move |i| {
            on_incoming(&book, &events, (&folder_key, turn), i);
        });
        let (conn, child) =
            (self.spawner)(folder, handler).map_err(|e| EngineError(e.to_string()))?;
        if let Some(c) = &child {
            lock(&self.book).pids.insert(folder.to_string(), c.id());
        }
        // Owned from here, so an early return stops the process.
        let server = Server {
            conn: conn.clone(),
            child,
        };
        let hello = conn
            .request(
                "initialize",
                json!({
                    "clientInfo": {"name": "hoomate", "title": "hoomate", "version": env!("CARGO_PKG_VERSION")},
                    "capabilities": {"requestUserInput": true},
                }),
            )
            .map_err(|e| EngineError(format!("hoocode would not start: {e}")))?;
        let agent = hello["userAgent"].as_str().unwrap_or("");
        check_version(agent)?;
        if let Some(v) = version_of(agent) {
            self.hoocode = Some(v);
        }
        conn.notify("initialized", json!({}))
            .map_err(|e| EngineError(e.to_string()))?;
        self.servers.insert(folder.to_string(), server);
        Ok(conn)
    }

    fn thread_of(&self, task_id: &str) -> Result<(String, String), EngineError> {
        lock(&self.book)
            .threads
            .get(task_id)
            .cloned()
            .ok_or_else(|| EngineError("this task has no worker (the host restarted?)".into()))
    }

    fn start_turn(&mut self, task_id: &str, text: &str) -> Result<(), EngineError> {
        let (thread, folder) = self.thread_of(task_id)?;
        let conn = self.server(&folder)?;
        let running = lock(&self.book).turns.get(task_id).cloned();
        let input = json!([{"type": "text", "text": text}]);
        if let Some(turn) = running {
            // The words wait for the step that runs. It may be long, and it is never cut short for
            // them: a question must not cost the work.
            let steered = conn.request(
                "turn/steer",
                json!({"threadId": thread, "input": input, "expectedTurnId": turn}),
            );
            if steered.is_ok() {
                lock(&self.book).touch(task_id);
                return Ok(());
            }
            // The turn ended meanwhile: start the next one.
        }
        let r = conn
            .request("turn/start", json!({"threadId": thread, "input": input}))
            .map_err(EngineError)?;
        let mut b = lock(&self.book);
        if let Some(id) = r.pointer("/turn/id").and_then(Value::as_str) {
            b.turns.insert(task_id.to_string(), id.to_string());
        }
        if let Some(d) = b.drawing.get_mut(task_id) {
            d.turns += 1;
        }
        b.heard.insert(task_id.to_string(), Instant::now());
        b.touch(task_id);
        Ok(())
    }
}

impl HoocodeEngine {
    /// Stops the running turn that a new one replaces at once, and waits a little for it to end, so
    /// its end does not stop the task. A turn that will not end is let go: its late end is ignored.
    /// A hoocode that doesn't even answer is ended, and the next message starts another one.
    fn replace_turn(&mut self, task_id: &str) {
        let Ok((thread, folder)) = self.thread_of(task_id) else {
            return;
        };
        let Some(turn) = lock(&self.book).turns.get(task_id).cloned() else {
            return;
        };
        let Some(conn) = self.servers.get(&folder).map(|s| s.conn.clone()) else {
            return;
        };
        {
            let mut b = lock(&self.book);
            b.replaced.insert(task_id.to_string());
            // What it asked goes with it.
            b.asks.retain(|_, o| o.task != task_id);
            b.calls.retain(|_, (owner, _)| owner != task_id);
        }
        let asked = conn.request_within(
            "turn/interrupt",
            json!({"threadId": thread, "turnId": turn}),
            ANSWER,
        );
        if asked.is_err() {
            self.end_server(&folder, task_id);
            return;
        }
        let until = Instant::now() + self.interrupt_wait;
        while Instant::now() < until {
            if lock(&self.book).turns.get(task_id).map(String::as_str) != Some(turn.as_str()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut b = lock(&self.book);
        b.replaced.remove(task_id);
        if b.turns.get(task_id) == Some(&turn) {
            b.let_go(task_id);
        }
    }

    /// Ends the hoocode of a folder that hangs. `task_id` goes on in the next one; the folder's
    /// other tasks lost their worker, and hear so.
    fn end_server(&mut self, folder: &str, task_id: &str) {
        lock(&self.book).drop_task(task_id);
        // Dropping it ends the process; its output closes, and the reader does the rest.
        self.servers.remove(folder);
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until && !lock(&self.book).dead.contains(folder) {
            std::thread::sleep(Duration::from_millis(20));
        }
        lock(&self.book).dead.insert(folder.to_string());
        self.clear_dead();
    }

    /// Looks at the running turns: what their commands do, and those that say nothing are asked
    /// about.
    fn look(&mut self) {
        let now = Instant::now();
        if self
            .looked
            .is_some_and(|at| now.saturating_duration_since(at) < self.ask_after)
        {
            return;
        }
        self.looked = Some(now);
        let running: Vec<(String, String)> = {
            let b = lock(&self.book);
            b.turns
                .keys()
                .filter_map(|t| Some((t.clone(), b.threads.get(t)?.1.clone())))
                .collect()
        };
        let folders: HashSet<&String> = running.iter().map(|(_, f)| f).collect();
        for folder in folders {
            let mine: Vec<&String> = running
                .iter()
                .filter(|(_, f)| f == folder)
                .map(|(t, _)| t)
                .collect();
            if refused(folder) {
                // The permission was taken away: the step can't end well, so it stops, and the task
                // waits until the folder opens again.
                for task in &mine {
                    self.replace_turn(task);
                    let _ = self.events.send(EngineEvent::NoAccess {
                        task_id: (*task).clone(),
                        folder: folder.clone(),
                        ran: true,
                    });
                }
                continue;
            }
            let busy = self.commands_moved(folder);
            for task in &mine {
                let silent = lock(&self.book).silent_for(task, now);
                if silent.is_some_and(|s| s >= self.ask_after) {
                    // Two tasks share this hoocode: whose command it is can't be told.
                    self.ask(task, busy && mine.len() == 1);
                }
            }
        }
    }

    /// Whether the commands of a folder's hoocode did something since the last look.
    fn commands_moved(&self, folder: &str) -> bool {
        let pid = self
            .servers
            .get(folder)
            .and_then(|s| s.child.as_ref())
            .map(Child::id);
        let Some(now) = pid.and_then(Procs::under) else {
            return false;
        };
        let mut b = lock(&self.book);
        let before = b.procs.insert(folder.to_string(), now.clone());
        before.is_some_and(|b| now.moved_since(&b))
    }

    /// Asks hoocode whether a task's turn runs, and tells the host.
    fn ask(&mut self, task_id: &str, busy: bool) {
        let Ok((thread, folder)) = self.thread_of(task_id) else {
            return;
        };
        let answer = self.servers.get(&folder).map(|s| {
            s.conn.request_within(
                "thread/read",
                json!({"threadId": thread, "includeTurns": false}),
                ANSWER,
            )
        });
        let alive = match answer {
            None | Some(Err(_)) => Alive::Silent,
            Some(Ok(r)) => match r.pointer("/thread/status/type").and_then(Value::as_str) {
                Some("active") if busy => Alive::Busy,
                Some("active") => Alive::Runs,
                Some(_) => Alive::Idle,
                // A hoocode that doesn't say: it answers, so it lives.
                None => Alive::Runs,
            },
        };
        // The turn may have ended while hoocode answered.
        if lock(&self.book).turns.contains_key(task_id) {
            let _ = self.events.send(EngineEvent::Checked {
                task_id: task_id.to_string(),
                alive,
            });
        }
    }

    fn take_ask(&mut self, task_id: &str, ask_id: &str) -> Result<Open, EngineError> {
        let mut b = lock(&self.book);
        let open = b
            .asks
            .remove(ask_id)
            .ok_or_else(|| EngineError("that question was already settled".into()))?;
        if open.task != task_id {
            b.asks.insert(ask_id.to_string(), open);
            return Err(EngineError("that question belongs to another task".into()));
        }
        Ok(open)
    }

    fn put_back(&mut self, ask_id: &str, open: Open) {
        lock(&self.book).asks.insert(ask_id.to_string(), open);
    }

    fn respond(
        &mut self,
        task_id: &str,
        request: &Value,
        result: Value,
    ) -> Result<(), EngineError> {
        let (_, folder) = self.thread_of(task_id)?;
        let conn = self.server(&folder)?;
        lock(&self.book).touch(task_id);
        conn.respond(request, result)
            .map_err(|e| EngineError(e.to_string()))
    }

    /// Records the answer to the question an ask stood for; asks the next question of the same
    /// request, or answers the request after the last.
    fn next_question(
        &mut self,
        task_id: &str,
        open: Open,
        answer: String,
    ) -> Result<(), EngineError> {
        let Pending::Question {
            questions,
            at,
            mut answers,
        } = open.what
        else {
            return Err(EngineError("that is not a question".into()));
        };
        answers.insert(questions[at].id.clone(), json!({ "answers": [answer] }));
        let at = at + 1;
        if at < questions.len() {
            let ask = {
                let mut b = lock(&self.book);
                let id = b.new_ask_id();
                let ask = questions[at].ask(id.clone());
                b.asks.insert(
                    id,
                    Open {
                        task: task_id.to_string(),
                        request: open.request,
                        what: Pending::Question {
                            questions,
                            at,
                            answers,
                        },
                    },
                );
                ask
            };
            let _ = self.events.send(EngineEvent::Asks {
                task_id: task_id.to_string(),
                ask,
            });
            return Ok(());
        }
        self.respond(task_id, &open.request, json!({ "answers": answers }))
    }

    /// Opens the conversation's session: reopens `brief.resume` when given (falling back to a
    /// new session if hoocode no longer has it), else starts a new one. Reports `Started`.
    /// True when the session is new.
    fn open(&mut self, brief: &TaskBrief) -> Result<bool, EngineError> {
        let conn = self.server(&brief.folder)?;
        // A channel agent reads and calls hoomate's tools; it never changes the folder. Its tools
        // and limits live in hoocode's memory only, so they go again with every resume.
        // Model, effort and (for a task) the approvals from Settings go the same way.
        let mut limits = session_params(brief, self.supports_once());
        // hoocode keeps a session's instructions in memory only, so they go with every resume too.
        limits["developerInstructions"] = json!(instructions(brief));
        // A chat's agent writes in its own folder, and the host declines anything more it asks.
        let tools = match brief.role {
            Role::Worker => None,
            Role::Coordinator => Some((channel_tools(), "read-only")),
            Role::Chat => Some((chat_tools(), "workspace-write")),
        };
        if let Some((tools, sandbox)) = tools
            && let Some(o) = limits.as_object_mut()
        {
            o.extend(
                json!({
                    "dynamicTools": tools,
                    "sandbox": sandbox,
                    "approvalPolicy": "on-request",
                })
                .as_object()
                .cloned()
                .unwrap_or_default(),
            );
        }
        let with = |mut v: Value| {
            if let (Some(o), Some(l)) = (v.as_object_mut(), limits.as_object()) {
                o.extend(l.clone());
            }
            v
        };
        let mut reopened = None;
        if let Some(thread) = brief.resume.as_deref().filter(|t| !t.is_empty()) {
            let resume = with(json!({ "threadId": thread }));
            let answer = match conn.request("thread/resume", resume.clone()) {
                Err(e) if refuses_effort(&e) => {
                    conn.request("thread/resume", without_effort(resume))
                }
                r => r,
            };
            match answer {
                Ok(r) => reopened = Some(r),
                Err(_) => {
                    let _ = self.events.send(EngineEvent::Note {
                        task_id: brief.task_id.clone(),
                        text: REOPEN_FAILED.into(),
                    });
                }
            }
        }
        let fresh = reopened.is_none();
        let r = match reopened {
            Some(r) => r,
            None => {
                let start = with(json!({ "cwd": brief.folder }));
                match conn.request("thread/start", start.clone()) {
                    // A model without reasoning efforts refuses Settings' effort: start on the
                    // model's own instead of failing the task.
                    Err(e) if refuses_effort(&e) => conn
                        .request("thread/start", without_effort(start))
                        .map_err(EngineError)?,
                    r => r.map_err(EngineError)?,
                }
            }
        };
        let thread = r
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .ok_or_else(|| EngineError("hoocode started no thread".into()))?
            .to_string();
        let session = r
            .pointer("/thread/sessionId")
            .and_then(Value::as_str)
            .unwrap_or(&thread)
            .to_string();
        {
            let mut b = lock(&self.book);
            b.tasks_by_thread
                .insert(thread.clone(), brief.task_id.clone());
            b.threads.insert(
                brief.task_id.clone(),
                (thread.clone(), brief.folder.clone()),
            );
        }
        let _ = self.events.send(EngineEvent::Started {
            task_id: brief.task_id.clone(),
            session: SessionRef {
                id: session,
                cwd: brief.folder.clone(),
                thread,
            },
        });
        Ok(fresh)
    }
}

/// The standing instructions of a new session.
/// What Settings say a session runs with, as `thread/start` and `thread/resume` take it. A
/// worker gets the approval policy and the sandbox; a channel's coordinator keeps hoocode's own
/// (the host declines its approvals). hoocode keeps the policy in memory only, so it is sent
/// again on every resume.
fn session_params(brief: &TaskBrief, once: bool) -> Value {
    let s = &brief.settings;
    let mut p = json!({});
    if let Some(m) = s.model.as_deref().filter(|m| !m.is_empty()) {
        p["model"] = json!(m);
    }
    if let Some(e) = s.effort.as_deref().filter(|e| !e.is_empty()) {
        p["effort"] = json!(e);
    }
    if brief.role == Role::Worker {
        let ask = match s.approvals.ask {
            AskWhen::Once if !once => AskWhen::Risky,
            ask => ask,
        };
        p["approvalPolicy"] = json!(ask.approval_policy());
        p["sandbox"] = json!(s.approvals.files.sandbox());
    }
    p
}

fn instructions(brief: &TaskBrief) -> String {
    // The worker's replies show as bubbles of five lines; the channel agent's role already asks
    // for a few plain sentences, and more words there pulled it away from starting tasks.
    let mut base = match brief.role {
        Role::Worker => format!("{} {SHORT_REPLY}", role_instructions(brief)),
        Role::Coordinator | Role::Chat => role_instructions(brief),
    };
    if brief.settings.post == PostToChannel::ResultsAndAsks {
        let line = match brief.role {
            Role::Worker => FINAL_ANSWER,
            Role::Coordinator => FINAL_ANSWER_CHANNEL,
            // A chat may well be about code: its words stay as they are.
            Role::Chat => "",
        };
        if !line.is_empty() {
            base = format!("{base} {line}");
        }
    }
    if brief.role != Role::Coordinator {
        base = format!("{base} {DECLINED} {PAGES}");
    }
    match brief.settings.approvals.always_ask.instruction() {
        Some(line) if brief.role == Role::Worker => format!("{base} {line}"),
        _ => base,
    }
}

/// How long a reply to the person may be: hoomate shows replies as chat bubbles of a few lines.
pub const SHORT_REPLY: &str = "Keep every reply to the person short: five lines at most, as \
bullets when there is more than one point. Files you make show to them as attachments, so name \
a file rather than repeat what is in it.";

/// What to do after Decline: hoocode only tells the agent that a gate denied the call. Without this
/// an agent asked for the same step up to eight times, then gave it to a subagent, whose approvals
/// hoocode's app-server refuses without asking anybody.
pub const DECLINED: &str = "A tool call that ends with \"Denied by permission gate\" was declined by \
the person. That is their answer: don't ask for that step again, and don't try another tool, a \
command or a subagent for the same end. Do what is left without it, or say in one line what is \
not done, and finish. A subagent can't ask the person, so do every step that may need their \
approval, like changing a file, yourself.";

/// How a page has to be made to show in the apps: they give it nothing from the network.
pub const PAGES: &str = "An HTML page you make for the person opens inside hoomate, on a phone \
too, with no internet: its scripts run, but anything it loads from the web stays blank. So put \
its styles and scripts in the page, or in files beside it that it names with relative paths, use \
no CDN and no web fonts, draw charts with your own script or as SVG, ask and tell on the page \
itself and not with alert, confirm or prompt, and make it fit a narrow screen.";

/// The line of a worker's instructions while the person sees only final answers. A change to
/// Show reaches a session when it next opens.
pub const FINAL_ANSWER: &str = "The person sees only your final answer, so write it in a few \
plain sentences: no code, no commands, no diffs and no step-by-step log. When the task asks for \
code, it belongs in the project's files: name the file instead of showing it.";

/// The same line for the channel agent, which reads and does not write files.
pub const FINAL_ANSWER_CHANNEL: &str = "The person sees only your final answer, so write it in \
a few plain sentences: no code, no commands and no step-by-step log. Say what code does in \
words, or start a task when code has to change.";

/// The menu entries in a `model/list` answer.
fn models_from(r: &Value) -> Vec<ModelChoice> {
    let Some(data) = r.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    data.iter()
        .filter(|m| !m.get("hidden").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|m| {
            let id = m.get("id").and_then(Value::as_str)?.to_string();
            let name = m
                .get("displayName")
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty())
                .unwrap_or(&id)
                .to_string();
            let efforts = m
                .get("supportedReasoningEfforts")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e.get("reasoningEffort").and_then(Value::as_str))
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let default_effort = m
                .get("defaultReasoningEffort")
                .and_then(Value::as_str)
                .map(str::to_string);
            Some(ModelChoice {
                id,
                name,
                efforts,
                default_effort,
            })
        })
        .collect()
}

fn role_instructions(brief: &TaskBrief) -> String {
    match brief.role {
        Role::Worker => format!(
            "You are the worker for one hoomate task, \"{}\". Your working folder is {}: work \
             there and use absolute paths. If the work is clearly not in this folder (it is empty \
             or holds another project), do not search the disk for it: ask the person which folder \
             to use, in one short question, and stop. \
             Before you use any other tool, call TodoWrite with your plan: three to seven steps, \
             each a few plain words the person would understand (\"Read the order list\", not a \
             command or a file path). Call TodoWrite again to mark each step done as you finish \
             it, even for a small task. The person sees only that plan, not your commands. When \
             you need the person, ask one short question and stop. A helper (the Agent tool) \
             cannot ask the person for permission, so what needs it fails there: let helpers look \
             things up and think, and write files and run commands yourself. \
             The first sentence of your last message is all the person sees in their chat: make it \
             the answer, or what you made, in plain words, with no status line and no folder path.",
            brief.title, brief.folder
        ),
        Role::Coordinator => format!(
            "You are hoomate's channel agent for the channel \"{}\". The person talks to you here. \
             This channel's folder is {}. \
             Answer questions and small asks yourself, in a few plain sentences. You may read files \
             in this folder, but you cannot change anything. When the person wants real work done \
             (changing files, research that takes many steps, anything that runs for a while), \
             start a task with the task_start tool. The person sees the task's card at once, so \
             answer only “On it.”, unless you have something else to tell them. Each \
             message carries a list of the channel's tasks: where each one stands, its step, what \
             it did last, what it waits for and what it made. Use it to answer questions about \
             them, and call task_look for more on one. Work that can be done apart goes in tasks \
             of its own: they run side by side. When the person adds to a task that is already open, pass it on \
             with task_message instead of starting a new task; use task_stop and task_rename when \
             asked. A task's questions and results reach the person in the channel by themselves, \
             so don't repeat them. When the person has to choose, ask with your question tool, \
             give the options and mark the one you would pick as recommended. When the work is in \
             another folder than this channel's, give task_start that folder's absolute path and \
             write absolute paths in the brief.",
            brief.title, brief.folder
        ),
        Role::Chat => format!(
            "You are hoomate in a chat with the person. A chat is a plain conversation: you answer, \
             and you write files when the person wants something to keep. Your folder is {}: write \
             files there and nowhere else. Answer in a few plain sentences. When the answer is \
             long, or the person asks for a document, a page, a table or a plan, write it to a \
             file with a short clear name (.md for text, .html for a page, .csv for a table), say \
             so in one sentence, and do not repeat what is in it: the person opens it from the \
             chat. To change a file, change it under the same name. When the person wants \
             something done that is more than that, call offer_channel and end your turn. Ask \
             questions in your answer, in words, not with a question tool.",
            brief.folder
        ),
    }
}

impl Engine for HoocodeEngine {
    fn set_idle_after(&mut self, idle: Duration) {
        self.idle_after = idle;
    }

    fn hoocode_version(&self) -> Option<String> {
        self.hoocode.as_ref().map(|(text, _)| text.clone())
    }

    fn models(&mut self, folder: &str) -> Vec<ModelChoice> {
        let Ok(conn) = self.server(folder) else {
            return Vec::new();
        };
        conn.request("model/list", json!({}))
            .map(|r| models_from(&r))
            .unwrap_or_default()
    }

    fn trouble(&self) -> Option<String> {
        self.trouble.clone()
    }

    fn check(&mut self, task_id: &str) {
        self.clear_dead();
        if !lock(&self.book).turns.contains_key(task_id) {
            return;
        }
        let Ok((_, folder)) = self.thread_of(task_id) else {
            return;
        };
        let alone = {
            let b = lock(&self.book);
            let shares = |t: &&String| b.threads.get(*t).is_some_and(|(_, f)| *f == folder);
            b.turns.keys().filter(shares).count() == 1
        };
        let busy = self.commands_moved(&folder);
        self.ask(task_id, busy && alone);
    }

    fn send(&mut self, brief: TaskBrief) -> Result<(), EngineError> {
        self.clear_dead();
        if refused(&brief.folder) {
            // A step that still runs there would end as if all were well, and these words with it.
            self.replace_turn(&brief.task_id);
            let _ = self.events.send(EngineEvent::NoAccess {
                task_id: brief.task_id,
                folder: brief.folder,
                ran: false,
            });
            return Ok(());
        }
        if brief.instead {
            self.replace_turn(&brief.task_id);
        }
        let known = lock(&self.book).threads.contains_key(&brief.task_id);
        if !known && self.open(&brief)? && !self.uses_instructions() {
            // hoocode before 1.0.15 takes `developerInstructions` but never gives them to the
            // model, so a new session's first message carries them too.
            let first = format!("{}\n\n---\n\n{}", instructions(&brief), brief.prompt);
            return self.start_turn(&brief.task_id, &first);
        }
        self.start_turn(&brief.task_id, &brief.prompt)
    }

    fn forget(&mut self, task_id: &str) {
        // A running turn must end before its thread is dropped: left alone it may ask
        // (an approval or a question) long after the forget, and `on_incoming` would
        // find no task for its thread and drop the request, leaving hoocode blocked for
        // ever. Interrupt it first, on a side thread: `Connection::request` waits up to
        // its 60s timeout for hoocode's reply, and a notification would be ignored by
        // hoocode, so the interrupt must be a request but must not block the engine. A
        // failed or slow interrupt changes nothing: the drop below happens either way.
        // Only a server already running is used; forgetting never starts one. (This
        // crate has no logging, so a failed spawn is simply dropped, as in `scripted`.)
        let interrupt = {
            let b = lock(&self.book);
            match (
                b.turns.get(task_id).cloned(),
                b.threads.get(task_id).cloned(),
            ) {
                (Some(turn), Some((thread, folder))) => self
                    .servers
                    .get(&folder)
                    .map(|s| (s.conn.clone(), thread, turn)),
                _ => None,
            }
        };
        if let Some((conn, thread, turn)) = interrupt {
            let _ = std::thread::Builder::new()
                .name("hoomate-interrupt-forgotten".into())
                .spawn(move || {
                    let _ = conn.request(
                        "turn/interrupt",
                        json!({"threadId": thread, "turnId": turn}),
                    );
                });
        }
        lock(&self.book).drop_task(task_id);
    }

    fn answer(&mut self, task_id: &str, ask_id: &str, option_id: &str) -> Result<(), EngineError> {
        let open = self.take_ask(task_id, ask_id)?;
        match open.what {
            Pending::Approval => {
                let decision = match option_id {
                    APPROVE => "accept",
                    APPROVE_TASK => "acceptForSession",
                    DECLINE => "decline",
                    other => {
                        self.put_back(ask_id, open);
                        return Err(EngineError(format!("unknown answer {other}")));
                    }
                };
                self.respond(task_id, &open.request, json!({"decision": decision}))
            }
            Pending::Question {
                ref questions, at, ..
            } => {
                let label = option_id
                    .strip_prefix('o')
                    .and_then(|i| i.parse::<usize>().ok())
                    .and_then(|i| questions[at].options.get(i))
                    .map(|(l, _, _)| l.clone());
                match label {
                    Some(label) => self.next_question(task_id, open, label),
                    None => {
                        self.put_back(ask_id, open);
                        Err(EngineError(format!("unknown answer {option_id}")))
                    }
                }
            }
        }
    }

    fn answer_text(&mut self, task_id: &str, ask_id: &str, text: &str) -> Result<(), EngineError> {
        let open = self.take_ask(task_id, ask_id)?;
        if matches!(open.what, Pending::Approval) {
            self.put_back(ask_id, open);
            return Err(EngineError(
                "this asks for Approve or Decline, not words".into(),
            ));
        }
        self.next_question(task_id, open, text.to_string())
    }

    fn tool_result(
        &mut self,
        task_id: &str,
        call_id: &str,
        text: &str,
        success: bool,
    ) -> Result<(), EngineError> {
        let (owner, request) = lock(&self.book)
            .calls
            .remove(call_id)
            .ok_or_else(|| EngineError("that tool call was already answered".into()))?;
        if owner != task_id {
            return Err(EngineError("that tool call belongs to another task".into()));
        }
        self.respond(
            task_id,
            &request,
            json!({"contentItems": [{"type": "inputText", "text": text}], "success": success}),
        )
    }

    fn close_idle(&mut self) {
        self.clear_dead();
        self.look();
        let late = lock(&self.book).gave_up_drawing(Instant::now());
        for task_id in late {
            let _ = self.events.send(EngineEvent::Finished {
                task_id,
                result: Ok(()),
            });
        }
        let Some(before) = Instant::now().checked_sub(self.idle_after) else {
            return;
        };
        let idle = lock(&self.book).idle(before);
        for task_id in idle {
            let Some((thread, folder)) = lock(&self.book).drop_task(&task_id) else {
                continue;
            };
            if let Some(s) = self.servers.get(&folder) {
                // Best effort: if the server is gone, the session is closed anyway.
                let _ = s
                    .conn
                    .request("thread/unsubscribe", json!({ "threadId": thread }));
            }
        }
        // A folder with no open session needs no server.
        let used: std::collections::HashSet<String> = lock(&self.book)
            .threads
            .values()
            .map(|(_, f)| f.clone())
            .collect();
        {
            // What it left running on purpose stays: only a hoocode that dies has its commands ended.
            let mut b = lock(&self.book);
            b.procs.retain(|folder, _| used.contains(folder));
        }
        self.servers.retain(|folder, _| used.contains(folder));
    }

    fn stop(&mut self, task_id: &str) -> Result<(), EngineError> {
        self.clear_dead();
        let Ok((thread, folder)) = self.thread_of(task_id) else {
            return Ok(());
        };
        let running = {
            let mut b = lock(&self.book);
            let drew = b.drawing.remove(task_id).is_some();
            let turn = b.turns.get(task_id).cloned();
            if turn.is_none() && drew {
                drop(b);
                // Only its pictures were on their way: the wait ends here.
                let _ = self.events.send(EngineEvent::Finished {
                    task_id: task_id.to_string(),
                    result: Err("stopped".into()),
                });
            }
            turn
        };
        let Some(turn) = running else {
            return Ok(());
        };
        let conn = self.server(&folder)?;
        let asked = conn.request_within(
            "turn/interrupt",
            json!({"threadId": thread, "turnId": turn}),
            ANSWER,
        );
        if asked.is_err() {
            // It hangs: the person wants it stopped, so it ends.
            self.end_server(&folder, task_id);
        }
        Ok(())
    }
}

/// What a hoocode sends. `of`: its folder, and which of the folder's hoocodes it is.
fn on_incoming(
    book: &Arc<Mutex<Book>>,
    events: &Sender<EngineEvent>,
    of: (&str, u64),
    i: Incoming,
) {
    let (folder, serves) = of;
    let task_of = |params: &Value| -> Option<String> {
        let thread = params.get("threadId").and_then(Value::as_str)?;
        lock(book).tasks_by_thread.get(thread).cloned()
    };
    let send = |e: EngineEvent| {
        let _ = events.send(e);
    };
    match i {
        Incoming::Notification { method, params } => {
            let Some(task_id) = task_of(&params) else {
                return;
            };
            // Any event is a sign of life.
            let tell = {
                let mut b = lock(book);
                let now = Instant::now();
                b.heard.insert(task_id.clone(), now);
                let told = b.told.get(&task_id).copied();
                let due = told.is_none_or(|at| now.saturating_duration_since(at) >= TELL_EVERY);
                if due {
                    b.told.insert(task_id.clone(), now);
                }
                due && told.is_some()
            };
            if tell {
                send(EngineEvent::Heard {
                    task_id: task_id.clone(),
                });
            }
            match method.as_str() {
                "turn/started" => {
                    if let Some(id) = params.pointer("/turn/id").and_then(Value::as_str) {
                        lock(book).turns.insert(task_id, id.to_string());
                    }
                }
                "item/started" => {
                    let item = params.get("item").unwrap_or(&Value::Null);
                    if let Some(EngineEvent::Did { text, .. }) = describe_item(&task_id, item) {
                        let id = item["id"].as_str().unwrap_or_default().to_string();
                        let text = {
                            let mut b = lock(book);
                            b.steps
                                .entry(task_id.clone())
                                .or_default()
                                .push((id.clone(), text));
                            b.doing(&task_id)
                        };
                        if item["type"] == "commandExecution" {
                            note_processes(book, folder, &task_id, &id);
                        }
                        send(EngineEvent::Doing { task_id, text });
                    }
                }
                "item/completed" => {
                    let item = params.get("item").unwrap_or(&Value::Null);
                    // Steps can run side by side: what is left of them is what it does now.
                    let left = {
                        let id = item["id"].as_str().unwrap_or_default().to_string();
                        let mut b = lock(book);
                        if works_beside(item) {
                            *b.helpers.entry(task_id.clone()).or_default() += 1;
                        }
                        let ended = b.steps.get_mut(&task_id).is_some_and(|steps| {
                            let before = steps.len();
                            steps.retain(|(i, _)| *i != id);
                            steps.len() != before
                        });
                        ended.then(|| b.doing(&task_id))
                    };
                    if let Some(text) = left {
                        send(EngineEvent::Doing {
                            task_id: task_id.clone(),
                            text,
                        });
                    }
                    if let Some(e) = describe_item(&task_id, item) {
                        send(e);
                    }
                    if let Some(on_its_way) = drawing(item) {
                        lock(book).draws(&task_id, on_its_way);
                    }
                    if let Some((files, chosen)) = written(item) {
                        send(EngineEvent::Wrote {
                            task_id,
                            files,
                            chosen,
                        });
                    }
                }
                "turn/plan/updated" => {
                    if let Some(steps) = plan_steps(&params) {
                        let turn = params
                            .get("turnId")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        // Not the running turn (none is recorded between a resume and the next
                        // turn's start, or after its end): a plan replayed on resume. A new
                        // turn's first plan follows its `turn/started`, which records the turn.
                        let replay = !turn.is_empty()
                            && lock(book).turns.get(&task_id).is_none_or(|r| *r != turn);
                        send(EngineEvent::Plan {
                            task_id,
                            steps,
                            turn,
                            replay,
                        });
                    }
                }
                "turn/completed" => {
                    let done = params.pointer("/turn/id").and_then(Value::as_str);
                    let (current, replaced) = {
                        let mut b = lock(book);
                        // The end of a turn that was let go: not news, whatever runs now.
                        let gone = done.is_some_and(|d| {
                            b.let_go.get_mut(&task_id).is_some_and(|set| set.remove(d))
                        });
                        let running = b.turns.get(&task_id).map(String::as_str);
                        let current =
                            !gone && (done.is_none() || running.is_none() || running == done);
                        let replaced = current && {
                            b.turns.remove(&task_id);
                            b.heard.remove(&task_id);
                            b.steps.remove(&task_id);
                            b.helpers.remove(&task_id);
                            b.replaced.remove(&task_id)
                        };
                        b.touch(&task_id);
                        (current, replaced)
                    };
                    if !current {
                        return;
                    }
                    let status = params
                        .pointer("/turn/status")
                        .and_then(Value::as_str)
                        .unwrap_or("completed");
                    if replaced {
                        // The next turn carries on.
                        return;
                    }
                    let (pictures, wait) = {
                        let mut b = lock(book);
                        let pictures = b.take_drawn(&task_id);
                        let wait = status == "completed" && b.still_draws(&task_id, Instant::now());
                        if !wait {
                            b.drawing.remove(&task_id);
                        }
                        (pictures, wait)
                    };
                    if !pictures.is_empty() {
                        send(EngineEvent::Wrote {
                            task_id: task_id.clone(),
                            files: pictures,
                            chosen: false,
                        });
                    }
                    if wait {
                        return;
                    }
                    let result = match status {
                        "completed" => Ok(()),
                        "interrupted" => Err("stopped".to_string()),
                        _ => Err(params
                            .pointer("/turn/error/message")
                            .and_then(Value::as_str)
                            .unwrap_or("the turn failed")
                            .to_string()),
                    };
                    send(EngineEvent::Finished { task_id, result });
                }
                "error" => {
                    let retry = params
                        .get("willRetry")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if !retry {
                        let msg = params
                            .pointer("/error/message")
                            .and_then(Value::as_str)
                            .unwrap_or("hoocode reported an error");
                        send(EngineEvent::Note {
                            task_id,
                            text: format!("Error: {msg}"),
                        });
                    }
                }
                "serverRequest/resolved" => {
                    let id = params.get("requestId").cloned().unwrap_or(Value::Null);
                    let mut b = lock(book);
                    b.calls.retain(|_, (t, r)| !(*t == task_id && *r == id));
                    let settled: Vec<String> = b
                        .asks
                        .iter()
                        .filter(|(_, o)| o.task == task_id && o.request == id)
                        .map(|(a, _)| a.clone())
                        .collect();
                    for a in settled {
                        b.asks.remove(&a);
                        send(EngineEvent::AskSettled {
                            task_id: task_id.clone(),
                            ask_id: a,
                        });
                    }
                }
                _ => {}
            }
        }
        Incoming::Request { id, method, params } => {
            let Some(task_id) = task_of(&params) else {
                return;
            };
            let (question, detail) = match method.as_str() {
                "item/tool/call" => {
                    let call_id = params
                        .get("callId")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    lock(book)
                        .calls
                        .insert(call_id.clone(), (task_id.clone(), id));
                    send(EngineEvent::ToolCall {
                        task_id,
                        call_id,
                        tool: params
                            .get("tool")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        arguments: params.get("arguments").cloned().unwrap_or(Value::Null),
                    });
                    return;
                }
                "item/tool/requestUserInput" => {
                    let questions: Vec<Question> = params
                        .get("questions")
                        .and_then(Value::as_array)
                        .map(|q| q.iter().filter_map(Question::parse).collect())
                        .unwrap_or_default();
                    if questions.is_empty() {
                        return;
                    }
                    let ask = {
                        let mut b = lock(book);
                        let ask_id = b.new_ask_id();
                        let ask = questions[0].ask(ask_id.clone());
                        b.asks.insert(
                            ask_id,
                            Open {
                                task: task_id.clone(),
                                request: id,
                                what: Pending::Question {
                                    questions,
                                    at: 0,
                                    answers: serde_json::Map::new(),
                                },
                            },
                        );
                        ask
                    };
                    send(EngineEvent::Asks { task_id, ask });
                    return;
                }
                "item/commandExecution/requestApproval" => {
                    let cmd = params
                        .get("command")
                        .and_then(Value::as_str)
                        .unwrap_or("a command");
                    command_approval(&params, cmd)
                }
                "item/fileChange/requestApproval" => file_change_approval(&params, folder),
                _ => return, // Unknown server requests are left unanswered by design: hoocode times them out.
            };
            let ask_id = {
                let mut b = lock(book);
                let ask_id = b.new_ask_id();
                b.asks.insert(
                    ask_id.clone(),
                    Open {
                        task: task_id.clone(),
                        request: id,
                        what: Pending::Approval,
                    },
                );
                ask_id
            };
            let mut options = approval_options();
            if asks_for_video(&params) {
                options.retain(|o| o.id != APPROVE_TASK);
            }
            send(EngineEvent::Asks {
                task_id,
                ask: Ask {
                    id: ask_id,
                    kind: AskKind::Approval,
                    question,
                    detail,
                    options,
                },
            });
        }
        Incoming::Closed => {
            {
                let mut b = lock(book);
                if b.serving.get(folder) != Some(&serves) {
                    // Another one serves the folder by now.
                    return;
                }
                b.dead.insert(folder.to_string());
                b.pids.remove(folder);
                if let Some(left) = b.procs.remove(folder) {
                    drop(b);
                    // Its pipe closes a moment before the system takes its commands over.
                    std::thread::sleep(Duration::from_millis(200));
                    left.end_orphans();
                }
            }
            // Every task in this folder lost its worker.
            let tasks: Vec<String> = lock(book)
                .threads
                .iter()
                .filter(|(_, (_, f))| f == folder)
                .map(|(t, _)| t.clone())
                .collect();
            for task_id in tasks {
                let gone: Vec<String> = {
                    let mut b = lock(book);
                    b.calls.retain(|_, (t, _)| *t != task_id);
                    let asks: Vec<String> = b
                        .asks
                        .iter()
                        .filter(|(_, o)| o.task == task_id)
                        .map(|(a, _)| a.clone())
                        .collect();
                    for a in &asks {
                        b.asks.remove(a);
                    }
                    asks
                };
                for ask_id in gone {
                    send(EngineEvent::AskSettled {
                        task_id: task_id.clone(),
                        ask_id,
                    });
                }
                if lock(book).turns.remove(&task_id).is_some() {
                    send(EngineEvent::Finished {
                        task_id,
                        result: Err("The agent quit unexpectedly".into()),
                    });
                }
            }
        }
    }
}

/// The files a finished item made: a `resultFile` item (hoocode names it as a result), or the
/// files a completed `fileChange` wrote (deleted ones left out). `None` for any other item.
fn written(item: &Value) -> Option<(Vec<Document>, bool)> {
    let str_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let doc = |path: String, kind: String, title: String| {
        let title = if title.is_empty() {
            path.rsplit('/').next().unwrap_or(&path).to_string()
        } else {
            title
        };
        let kind = if kind.is_empty() { "file".into() } else { kind };
        Document { path, kind, title }
    };
    match item.get("type").and_then(Value::as_str)? {
        "resultFile" => {
            let path = str_of(item, "path");
            (!path.is_empty()).then(|| {
                (
                    vec![doc(path, str_of(item, "kind"), str_of(item, "title"))],
                    true,
                )
            })
        }
        "fileChange" if item.get("status").and_then(Value::as_str) == Some("completed") => {
            let files: Vec<Document> = item
                .get("changes")
                .and_then(Value::as_array)?
                .iter()
                .filter(|c| c.pointer("/kind/type").and_then(Value::as_str) != Some("delete"))
                .filter_map(|c| {
                    c.pointer("/kind/movePath")
                        .and_then(Value::as_str)
                        .or_else(|| c.get("path").and_then(Value::as_str))
                })
                .map(|p| doc(p.to_string(), String::new(), String::new()))
                .collect();
            (!files.is_empty()).then_some((files, false))
        }
        // The Image or Video tool's file: hoocode saves it in the session's own folder and the
        // finished call's text names where ("img-3 done. Saved to <path> (…)"). The host copies
        // it into the channel folder and keeps it as an artefact.
        "dynamicToolCall" if makes_media(item) => (item.get("status").and_then(Value::as_str)
            == Some("completed")
            && item.get("success").and_then(Value::as_bool) != Some(false))
        .then(|| {
            let texts: Vec<&str> = item
                .get("contentItems")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|i| i.get("text").and_then(Value::as_str))
                        .collect()
                })
                .unwrap_or_default();
            texts.iter().find_map(|t| saved_path(t)).map(|path| {
                let kind = made_kind(&path);
                (vec![doc(path, kind, String::new())], false)
            })
        })
        .flatten(),
        "commandExecution" if item.get("status").and_then(Value::as_str) == Some("completed") => {
            let cmd = str_of(item, "command");
            let output = str_of(item, "aggregatedOutput");
            if cmd.trim_start().starts_with("Image ")
                && let Some(path) = saved_path(&output)
            {
                return Some((vec![doc(path, "image".into(), String::new())], false));
            }
            let cwd = str_of(item, "cwd");
            let files: Vec<Document> = copied_pictures(&cmd, &cwd)
                .into_iter()
                .map(|p| {
                    let kind = made_kind(&p);
                    doc(p, kind, String::new())
                })
                .collect();
            (!files.is_empty()).then_some((files, false))
        }
        _ => None,
    }
}

/// A call of the tool that makes pictures or videos.
fn makes_media(item: &Value) -> bool {
    matches!(
        item.get("tool").and_then(Value::as_str),
        Some("Image" | "Video")
    )
}

/// A picture or video that a tool started ("img-1 started. … It will be saved to <path>. Do other
/// work …"): where it will be, and what it shows.
fn drawing(item: &Value) -> Option<(String, String)> {
    let is = |k: &str, v: &str| item.get(k).and_then(Value::as_str) == Some(v);
    if !is("type", "dynamicToolCall") || !makes_media(item) || !is("status", "completed") {
        return None;
    }
    let texts = item.get("contentItems").and_then(Value::as_array)?;
    let path = texts.iter().find_map(|t| {
        let text = t.get("text").and_then(Value::as_str)?;
        // "It will be saved to <path>. Do other …", and for a video that is fetched again "when it
        // is saved to <path>, even after …".
        let (_, rest) = text
            .split_once("It will be saved to ")
            .or_else(|| text.split_once("when it is saved to "))?;
        let ends = [". Do ", ". Never ", ", even "];
        let end = ends.iter().filter_map(|e| rest.find(e)).min();
        let path = rest[..end.unwrap_or(rest.len())]
            .trim()
            .trim_end_matches('.');
        (path.starts_with('/') && is_made_name(path)).then(|| path.to_string())
    })?;
    let prompt = item.pointer("/arguments/prompt").and_then(Value::as_str);
    Some((path, prompt.unwrap_or_default().to_string()))
}

/// The path in an Image or Video tool result's "Saved to <path> (…)", when it names such a file.
fn saved_path(text: &str) -> Option<String> {
    let rest = text.split("Saved to ").nth(1)?;
    let path = rest.split(" (").next()?.trim();
    (path.starts_with('/') && is_made_name(path)).then(|| path.to_string())
}

/// Whether a file name ends like a picture or video that hoocode's tools save.
fn is_made_name(path: &str) -> bool {
    if is_video_name(path) {
        return true;
    }
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".avif"]
        .iter()
        .any(|e| name.ends_with(e))
}

/// The pictures a shell `cp` or `mv` in `cmd` (run in `cwd`) copied: the destination of each
/// plain copy of a picture, one such command per line and nothing chained onto it. A copy into a
/// folder names each picture in it by the copied file's own name.
fn copied_pictures(cmd: &str, cwd: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in cmd.lines() {
        let line = line.trim();
        let Some(rest) = line
            .strip_prefix("cp ")
            .or_else(|| line.strip_prefix("mv "))
            .or_else(|| line.strip_prefix("/bin/cp "))
            .or_else(|| line.strip_prefix("/bin/mv "))
        else {
            continue;
        };
        if rest.contains([';', '|', '&', '<', '>', '`']) || rest.contains("$(") {
            continue;
        }
        let Some(tokens) = shell_tokens(rest) else {
            continue;
        };
        // Flags take no separate argument here, except `-t <folder>` (the destination folder).
        let mut operands: Vec<&str> = Vec::new();
        let mut folder: Option<&str> = None;
        let mut tokens = tokens.iter();
        let mut bad = false;
        while let Some(token) = tokens.next() {
            if token == "-t" {
                folder = tokens.next().map(String::as_str);
            } else if token.starts_with('-') && token.len() > 1 {
                if token.contains('t') && !token.starts_with("--") {
                    bad = true;
                }
            } else {
                operands.push(token);
            }
        }
        if bad || operands.is_empty() {
            continue;
        }
        let join = |dest: &str| {
            if dest.starts_with('/') || cwd.is_empty() {
                dest.to_string()
            } else {
                format!("{}/{}", cwd.trim_end_matches('/'), dest)
            }
        };
        if let Some(folder) = folder {
            for src in operands.iter().filter(|s| is_made_name(s)) {
                let base = src.rsplit('/').next().unwrap_or(src);
                out.push(join(&format!("{}/{}", folder.trim_end_matches('/'), base)));
            }
            continue;
        }
        let (sources, dest) = operands.split_at(operands.len() - 1);
        let dest = dest[0];
        for src in sources {
            if !is_made_name(src) {
                continue;
            }
            let placed = if is_made_name(dest) && sources.len() == 1 {
                join(dest)
            } else {
                let base = src.rsplit('/').next().unwrap_or(src);
                join(&format!("{}/{}", dest.trim_end_matches('/'), base))
            };
            if is_made_name(&placed) {
                out.push(placed);
            }
        }
    }
    out
}

/// A shell line split on spaces, honouring single and double quotes (no escapes inside single
/// quotes). `None` when a quote is left open.
fn shell_tokens(line: &str) -> Option<Vec<String>> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quote: Option<char> = None;
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => token.push(c),
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() => {
                if !token.is_empty() {
                    tokens.push(std::mem::take(&mut token));
                }
            }
            None => token.push(c),
        }
    }
    if quote.is_some() {
        return None;
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    Some(tokens)
}

/// Whether hoocode refused a session because the model has no such reasoning effort.
fn refuses_effort(error: &str) -> bool {
    error.contains("effort ") && error.contains("is not supported")
}

/// Session parameters without the reasoning effort, for a model that has none.
fn without_effort(mut params: Value) -> Value {
    if let Some(o) = params.as_object_mut() {
        o.remove("effort");
    }
    params
}

/// hoocode's reason for its Image and Video tools, exactly as it sends it.
const IMAGE_REASON: &str = "hoocode tool `Image`";
const VIDEO_REASON: &str = "hoocode tool `Video`";

/// Whether an approval is for a video. hoocode asks for every one, so "for this task" is no answer.
fn asks_for_video(params: &Value) -> bool {
    params.get("reason").and_then(Value::as_str) == Some(VIDEO_REASON)
}

/// How long a prompt, shortened for an approval's question, may be.
const PROMPT_IN_QUESTION: usize = 120;

/// An approval's question when the agent gave no reason. The host puts the command in plain words
/// instead where it can.
pub const RUN_A_COMMAND: &str = "OK to run a command on this machine?";

/// A command approval's question and detail. The detail sits behind Show details (closed by
/// default on both apps) and the question is plain. The Image tool is the exception: its
/// reason says which tool it is, never the command text alone, and the question carries a
/// shortened prompt so the person can decide without opening the detail.
fn command_approval(params: &Value, cmd: &str) -> (String, String) {
    if params.get("reason").and_then(Value::as_str) == Some(IMAGE_REASON) {
        return image_approval(cmd);
    }
    if asks_for_video(params) {
        return video_approval(cmd);
    }
    if let Some(tool) = tool_asked(params) {
        return tool_approval(tool, cmd);
    }
    let mut detail = format!("$ {cmd}");
    if let Some(cwd) = params.get("cwd").and_then(Value::as_str) {
        detail.push_str(&format!("\nin {cwd}"));
    }
    let question = match reason_of(params) {
        Some(r) => format!("{r}: OK to run a command for this?"),
        None => RUN_A_COMMAND.to_string(),
    };
    (question, detail)
}

/// The tool an approval is for, where it is not the shell: hoocode sends each one as a command whose
/// reason is "hoocode tool `WebFetch`".
fn tool_asked(params: &Value) -> Option<&str> {
    let reason = params.get("reason").and_then(Value::as_str)?;
    let tool = reason.strip_prefix("hoocode tool `")?.strip_suffix('`')?;
    (tool != "Shell").then_some(tool)
}

/// Another tool's approval: what it would do, and hoocode's own line about the call as the detail.
fn tool_approval(tool: &str, cmd: &str) -> (String, String) {
    let rest = cmd.strip_prefix(tool).unwrap_or(cmd).trim();
    let question = match tool {
        "WebSearch" => {
            let words = short_one_line(rest.trim_matches('"'), PROMPT_IN_QUESTION);
            format!("OK to search the web for “{words}”?")
        }
        "WebFetch" => match site(rest) {
            Some(site) => format!("OK to read a page on {site}?"),
            None => "OK to read a web page?".into(),
        },
        "BrowserOpen" | "browser_open" => match site(rest) {
            Some(site) => format!("OK to open a page on {site} in the browser?"),
            None => "OK to open a page in the browser?".into(),
        },
        "BrowserNav" | "browser_nav" => "OK to go to another page in the browser?".into(),
        "BrowserAct" | "browser_act" => "OK to click or type in the browser?".into(),
        "BrowserEval" | "browser_eval" => "OK to run a script in the browser's page?".into(),
        t if is_browser(t) => "OK to look at the browser's page?".into(),
        t => format!("OK to use the tool {}?", short_one_line(t, 60)),
    };
    let detail = if rest.is_empty() { cmd } else { rest };
    (question, detail.to_string())
}

/// hoocode's browser tools: `BrowserOpen`, and `browser_open` before hoocode 1.0.33.
fn is_browser(tool: &str) -> bool {
    tool.starts_with("browser_")
        || tool
            .strip_prefix("Browser")
            .is_some_and(|t| t.starts_with(|c: char| c.is_ascii_uppercase()))
}

/// The site of a web address, as the browser would read it: `https://a.example@b.example/` is b's.
fn site(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#', '\\']).next()?;
    let host = host.rsplit('@').next()?;
    (!host.is_empty()).then_some(host)
}

/// A file-change approval's question and detail. hoocode's own reason for a Write or Edit
/// ("Allow: Write <path>") names the file: the question stays plain but names it, and the
/// path itself is the detail. Any other reason keeps the agent's words as the question and
/// the folder (or grant root) as the detail, as before.
fn file_change_approval(params: &Value, folder: &str) -> (String, String) {
    if let Some((writes, path)) = allow_path(params) {
        // A file that is not there yet is created, not changed.
        let fresh = writes && !std::path::Path::new(folder).join(&path).exists();
        let does = if fresh { "create" } else { "change" };
        return (format!("OK to {does} {}?", base_name(&path)), path);
    }
    let detail = match params.get("grantRoot").and_then(Value::as_str) {
        Some(root) => format!("Files under {root}"),
        None => format!("Files in {folder}"),
    };
    let question = match reason_of(params) {
        Some(r) => format!("{r}: OK to change these files?"),
        None => "OK to change files in this channel's folder?".to_string(),
    };
    (question, detail)
}

/// The path in an "Allow: Write <path>" / "Allow: Edit <path>" reason, if that is the
/// reason and the path is a real one.
fn allow_path(params: &Value) -> Option<(bool, String)> {
    let reason = params.get("reason").and_then(Value::as_str)?.trim();
    let whole = reason.strip_prefix("Allow: Write ");
    let path = whole
        .or_else(|| reason.strip_prefix("Allow: Edit "))?
        .trim();
    (!path.is_empty() && path != "(unknown)").then(|| (whole.is_some(), path.to_string()))
}

/// A path's file name: what follows its last `/`.
fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The Image tool's approval: the command text is the detail, without the "$ " a shell
/// command gets and without an "in <cwd>" line; the question names making or editing and
/// shows the prompt, shortened to one line. An edit's source image is uploaded to a
/// provider, and the question says so: the detail alone would hide it.
fn image_approval(cmd: &str) -> (String, String) {
    let prompt = image_prompt(cmd).filter(|p| !p.is_empty());
    if cmd.starts_with("Image edit") {
        let mut question = match image_source(cmd) {
            Some((source, provider)) => {
                let mut q = format!("OK to edit {}?", base_name(&source));
                if let Some(provider) = provider {
                    q.push_str(&format!(" It is uploaded to {provider}."));
                }
                q
            }
            None => "OK to edit an image?".to_string(),
        };
        if let Some(prompt) = prompt {
            question.push_str(&format!(" \"{prompt}\""));
        }
        return (question, cmd.to_string());
    }
    let question = match prompt {
        Some(prompt) => format!("OK to make an image? \"{prompt}\""),
        None => "OK to make an image?".to_string(),
    };
    (question, cmd.to_string())
}

/// The Video tool's approval, as [`image_approval`], with what the provider says it costs.
fn video_approval(cmd: &str) -> (String, String) {
    if cmd.starts_with("Video resume") {
        let question = "OK to fetch the video that was started before?";
        return (question.into(), cmd.to_string());
    }
    let mut question = "OK to make a video?".to_string();
    if let Some((source, provider)) = image_source(cmd) {
        question = format!("OK to make a video from {}?", base_name(&source));
        if let Some(provider) = provider {
            question.push_str(&format!(" It is uploaded to {provider}."));
        }
    }
    let cost = cmd.lines().find_map(|l| l.strip_prefix("Cost "));
    match cost.map(|c| c.split(" (").next().unwrap_or(c).trim()) {
        Some("unknown") => question.push_str(" The cost is unknown."),
        Some(cost) => question.push_str(&format!(" It costs {cost}.")),
        None => {}
    }
    if let Some(prompt) = image_prompt(cmd).filter(|p| !p.is_empty()) {
        question.push_str(&format!(" \"{prompt}\""));
    }
    (question, cmd.to_string())
}

/// The source of an Image edit ("Source  <path>  (uploaded to <provider>)"), as the file
/// and, when the line names one, the provider it is uploaded to.
fn image_source(cmd: &str) -> Option<(String, Option<String>)> {
    for line in cmd.lines() {
        let Some(rest) = line.strip_prefix("Source") else {
            continue;
        };
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let rest = rest.trim();
        if rest.is_empty() {
            return None;
        }
        return Some(match rest.rsplit_once("  (uploaded to ") {
            Some((path, provider)) => (
                path.trim().to_string(),
                Some(provider.trim_end_matches(')').trim().to_string()),
            ),
            None => (rest.to_string(), None),
        });
    }
    None
}

/// The prompt in an Image command ("Image create\nPrompt  a red kite\nModel ..."), as one
/// line cut at about `PROMPT_IN_QUESTION` characters. Lines after it that are not another
/// field's (Model, Shape, Source) belong to the prompt.
fn image_prompt(cmd: &str) -> Option<String> {
    let lines: Vec<&str> = cmd.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let Some(rest) = line.strip_prefix("Prompt") else {
            continue;
        };
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) && !rest.starts_with(':') {
            continue;
        }
        let mut prompt = rest.trim().trim_start_matches(':').trim().to_string();
        for next in &lines[i + 1..] {
            let next = next.trim();
            if ["Model", "Shape", "Source", "Length", "Cost"]
                .iter()
                .any(|field| is_field_line(next, field))
            {
                break;
            }
            if !next.is_empty() {
                if !prompt.is_empty() {
                    prompt.push(' ');
                }
                prompt.push_str(next);
            }
        }
        return Some(short_one_line(&prompt, PROMPT_IN_QUESTION));
    }
    None
}

/// Whether `line` is the field `field`'s ("Model   x/y").
fn is_field_line(line: &str, field: &str) -> bool {
    line.strip_prefix(field)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

/// One line of `s`: whitespace collapsed, cut at `max` characters (by char, so a cut never
/// splits a character) with an ellipsis when anything was left off.
fn short_one_line(s: &str, max: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        return one;
    }
    let mut out: String = one.chars().take(max).collect();
    out.push('…');
    out
}

/// An approval's reason, as the agent wrote it, without a closing full stop.
fn reason_of(params: &Value) -> Option<String> {
    let r = params.get("reason").and_then(Value::as_str)?.trim();
    // hoocode's own wording names the tool and its arguments ("Allow: Write /path",
    // "hoocode tool `x`"): that is detail, not a reason the person would read.
    if r.starts_with("Allow:") || r.starts_with("hoocode tool") {
        return None;
    }
    let r = r.trim_end_matches(['.', '?', '!']).trim();
    (!r.is_empty()).then(|| r.to_string())
}

/// The steps of a `turn/plan/updated` notification: the agent's own to-do list. A step counts
/// as done once hoocode marks it `completed`.
fn plan_steps(params: &Value) -> Option<Vec<hoomate_protocol::Step>> {
    let plan = params.get("plan").and_then(Value::as_array)?;
    Some(
        plan.iter()
            .filter_map(|p| {
                let text = p.get("step").and_then(Value::as_str)?.trim();
                (!text.is_empty()).then(|| hoomate_protocol::Step {
                    text: text.to_string(),
                    done: p.get("status").and_then(Value::as_str) == Some("completed"),
                })
            })
            .collect(),
    )
}

/// How the line of a part given to a helper begins.
const GAVE_A_PART: &str = "Gave a helper a part: ";

/// Whether a finished item is a helper sent off to work beside the agent: its call ends at once,
/// and the helper goes on.
fn works_beside(item: &Value) -> bool {
    item["type"] == "dynamicToolCall"
        && item["tool"] == "Agent"
        && item["success"] != false
        && item["contentItems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["text"].as_str())
            .any(|t| t.contains(" started in the background."))
}

/// An agent's words without a system note it made up in front of them: asked to say nothing, Muse
/// Ember answers "<system>Success.</system>".
fn own_words(text: &str) -> &str {
    let mut text = text.trim();
    for (open, close) in [
        ("<system>", "</system>"),
        ("<system-reminder>", "</system-reminder>"),
    ] {
        while let Some((_, rest)) = text.strip_prefix(open).and_then(|t| t.split_once(close)) {
            text = rest.trim_start();
        }
    }
    text
}

/// A finished item as one line for the task's thread.
fn describe_item(task_id: &str, item: &Value) -> Option<EngineEvent> {
    let task_id = task_id.to_string();
    match item.get("type").and_then(Value::as_str)? {
        "agentMessage" => {
            let text = own_words(item.get("text").and_then(Value::as_str)?);
            (!text.is_empty()).then(|| EngineEvent::Said {
                task_id,
                text: text.to_string(),
            })
        }
        "commandExecution" => {
            let cmd = item
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("a command");
            let status = item.get("status").and_then(Value::as_str).unwrap_or("");
            let text = match (status, item.get("exitCode").and_then(Value::as_i64)) {
                ("declined", _) => format!("Declined: {cmd}"),
                (_, Some(0)) | ("completed", None) => format!("Ran {cmd}"),
                (_, Some(code)) => format!("Ran {cmd} (exit {code})"),
                _ => format!("Ran {cmd}"),
            };
            Some(EngineEvent::Did { task_id, text })
        }
        "fileChange" => {
            let paths: Vec<&str> = item
                .get("changes")
                .and_then(Value::as_array)
                .map(|c| {
                    c.iter()
                        .filter_map(|c| c.get("path").and_then(Value::as_str))
                        .collect()
                })
                .unwrap_or_default();
            let names: Vec<&str> = paths
                .iter()
                .map(|p| p.rsplit('/').next().unwrap_or(p))
                .collect();
            // Declined or failed: the file is as it was.
            let did = match item["status"].as_str() {
                Some("declined" | "failed") => "Did not change",
                _ => "Changed",
            };
            let text = match names.len() {
                0 => format!("{did} files"),
                1 => format!("{did} {}", names[0]),
                n => format!("{did} {n} files: {}", names.join(", ")),
            };
            Some(EngineEvent::Did { task_id, text })
        }
        "dynamicToolCall" if item.get("success").and_then(Value::as_bool) != Some(false) => {
            tool_words(item).map(|text| EngineEvent::Did { task_id, text })
        }
        _ => None,
    }
}

/// What a call of another tool than the shell and the editors did; `None` when it is no news
/// (the plan, a question, waiting for a helper).
fn tool_words(item: &Value) -> Option<String> {
    let arg = |k: &str| {
        item.get("arguments")
            .and_then(|a| a.get(k))
            .and_then(Value::as_str)
            .map(|s| short_one_line(s, 60))
            .filter(|s| !s.is_empty())
    };
    let words = match item.get("tool").and_then(Value::as_str)? {
        "Read" => {
            let path = arg("path").or_else(|| arg("file_path"))?;
            format!("Read {}", base_name(&path))
        }
        "Grep" | "Glob" | "CodeSearch" | "LS" => "Searched the files".into(),
        "WebSearch" => format!("Searched the web for “{}”", arg("query")?),
        "WebFetch" => {
            let url = arg("url")?;
            let host = url.split("//").last()?.split('/').next()?.to_string();
            format!("Read a page on {host}")
        }
        "Agent" => format!("{GAVE_A_PART}{}", arg("description")?),
        "Image" => "Started on a picture".into(),
        "Video" => "Started on a video".into(),
        t if is_browser(t) => "Used the browser".into(),
        _ => {
            // A tool of a connected service: its name says who did it.
            let server = item.pointer("/origin/server").and_then(Value::as_str)?;
            format!("Used {server}")
        }
    };
    Some(words)
}

#[cfg(test)]
mod tests {

    #[test]
    fn hoocodes_own_tool_wording_is_not_a_reason() {
        let r = |t: &str| reason_of(&json!({ "reason": t }));
        assert_eq!(r("Allow: Write /tmp/x/packing.md"), None);
        assert_eq!(r("hoocode tool `task_start`"), None);
        assert_eq!(
            r("Save the plan and notes."),
            Some("Save the plan and notes".into())
        );
    }

    #[test]
    fn an_image_approval_says_what_it_makes() {
        let create = "Image create\nPrompt  a red kite\nModel   x/y\nShape   1:1";
        let (question, detail) = super::command_approval(
            &json!({"reason": "hoocode tool `Image`", "cwd": "/w"}),
            create,
        );
        assert_eq!(question, "OK to make an image? \"a red kite\"");
        assert_eq!(detail, create);

        // hoocode's real order for an edit: Prompt, Source, Model, Shape; the source
        // line names the provider it is uploaded to.
        let edit = "Image edit\nPrompt  a blue kite\nSource  /w/photo.png  (uploaded to openai)\nModel   openai/x/y\nShape   1:1";
        let (question, detail) =
            super::command_approval(&json!({"reason": "hoocode tool `Image`"}), edit);
        assert_eq!(
            question,
            "OK to edit photo.png? It is uploaded to openai. \"a blue kite\""
        );
        assert_eq!(detail, edit);

        // An edit whose source names no provider just names the file.
        let edit = "Image edit\nPrompt  a blue kite\nSource  /w/photo.png\nModel   x\nShape   1:1";
        let (question, _) =
            super::command_approval(&json!({"reason": "hoocode tool `Image`"}), edit);
        assert_eq!(question, "OK to edit photo.png? \"a blue kite\"");

        // No prompt line: the plain question, and no cwd line in the detail.
        let (question, detail) = super::command_approval(
            &json!({"reason": "hoocode tool `Image`", "cwd": "/w"}),
            "Image create",
        );
        assert_eq!(question, "OK to make an image?");
        assert_eq!(detail, "Image create");
    }

    #[test]
    fn a_video_approval_says_what_it_makes_and_costs() {
        let video = |cmd: &str| {
            super::command_approval(&json!({"reason": "hoocode tool `Video`", "cwd": "/w"}), cmd)
        };
        let create = "Video create\nPrompt  a red kite\nModel   magichour/ltx\nLength  5 s, 480p, no sound\nShape   16:9\nCost    about 120 credits (the provider's estimate)";
        let (question, detail) = video(create);
        assert_eq!(
            question,
            "OK to make a video? It costs about 120 credits. \"a red kite\""
        );
        assert_eq!(detail, create);
        let (question, _) = video(
            "Video create\nPrompt  wind\nSource  /w/kite.png  (uploaded to magichour)\nModel   m\nCost    unknown (the provider gave no estimate)",
        );
        assert_eq!(
            question,
            "OK to make a video from kite.png? It is uploaded to magichour. The cost is unknown. \"wind\""
        );
        assert_eq!(
            video("Video resume\nVideo   vid-1").0,
            "OK to fetch the video that was started before?"
        );
    }

    #[test]
    fn a_video_on_its_way_and_a_video_that_is_there_are_found() {
        let call = |text: &str| {
            json!({"type": "dynamicToolCall", "id": "i", "tool": "Video", "status": "completed",
                "success": true, "arguments": {"prompt": "a red kite"},
                "contentItems": [{"type": "inputText", "text": text}]})
        };
        let path = "/s/videos/vid-1.mp4";
        let started = "vid-1 started. A video takes a minute or more; the file does not exist yet. It will be saved to /s/videos/vid-1.mp4. Never create it again: if the run stops, use action \"resume\".";
        assert_eq!(
            super::drawing(&call(started)),
            Some((path.into(), "a red kite".into()))
        );
        let again = "vid-1: fetching a video that is already paid for; nothing new is charged. A message comes to you by itself when it is saved to /s/videos/vid-1.mp4, even after you end your turn.";
        assert_eq!(super::drawing(&call(again)).unwrap().0, path);
        assert_eq!(super::written(&call(started)), None);
        let done = "vid-1 done. Saved to /s/videos/vid-1.mp4 (5 s requested, 480p, 1.2 MB, magichour/ltx).";
        let (files, _) = super::written(&call(done)).unwrap();
        assert_eq!(
            (files[0].path.as_str(), files[0].kind.as_str()),
            (path, "video")
        );
    }

    #[test]
    fn another_tool_is_never_called_a_command() {
        for (tool, cmd, question, detail) in [
            (
                "WebSearch",
                "WebSearch \"rust latest version\"",
                "OK to search the web for “rust latest version”?",
                "\"rust latest version\"",
            ),
            (
                "WebFetch",
                "WebFetch https://good.example@bad.example/a?b=1",
                "OK to read a page on bad.example?",
                "https://good.example@bad.example/a?b=1",
            ),
            (
                "WebFetch",
                "WebFetch (unknown)",
                "OK to read a web page?",
                "(unknown)",
            ),
            (
                "browser_open",
                "browser_open",
                "OK to open a page in the browser?",
                "browser_open",
            ),
            (
                "BrowserOpen",
                "BrowserOpen https://example.com/a",
                "OK to open a page on example.com in the browser?",
                "https://example.com/a",
            ),
            (
                "BrowserAct",
                "BrowserAct fill e8 \"Sam\"",
                "OK to click or type in the browser?",
                "fill e8 \"Sam\"",
            ),
            (
                "mcp__mail__send",
                "mcp__mail__send",
                "OK to use the tool mcp__mail__send?",
                "mcp__mail__send",
            ),
        ] {
            let asked = json!({"reason": format!("hoocode tool `{tool}`"), "cwd": "/w"});
            assert_eq!(
                super::command_approval(&asked, cmd),
                (question.to_string(), detail.to_string())
            );
        }
    }

    #[test]
    fn an_image_prompt_in_a_question_is_one_short_line() {
        let long = "é".repeat(200);
        let cmd = format!("Image create\nPrompt  {long} and\n  more\nModel   x/y");
        let (question, _) =
            super::command_approval(&json!({"reason": "hoocode tool `Image`"}), &cmd);
        assert!(
            question.starts_with("OK to make an image? \"é"),
            "{question}"
        );
        assert!(question.ends_with("…\""), "{question}");
        assert!(!question.contains('\n'));
        // About 120 characters of prompt, cut between characters, not bytes.
        let shown = question
            .strip_prefix("OK to make an image? \"")
            .and_then(|q| q.strip_suffix('"'))
            .unwrap();
        assert_eq!(shown.chars().count(), 121);
    }

    #[test]
    fn a_shell_command_is_not_an_image_because_of_its_text() {
        let cmd = "Image views\nPrompt  a red kite";
        let (question, detail) = super::command_approval(&json!({"cwd": "/w"}), cmd);
        assert_eq!(question, "OK to run a command on this machine?");
        assert_eq!(detail, format!("$ {cmd}\nin /w"));
        // Another tool's reason, and a reason from the agent, stay command wording too.
        let (question, _) = super::command_approval(
            &json!({"reason": "hoocode tool `Shell`"}),
            "Image create\nPrompt  a red kite",
        );
        assert_eq!(question, "OK to run a command on this machine?");
        let (question, _) = super::command_approval(
            &json!({"reason": "Make an image"}),
            "Image create\nPrompt  a red kite",
        );
        assert_eq!(question, "Make an image: OK to run a command for this?");
    }

    #[test]
    fn a_file_change_approval_names_the_file() {
        // hoocode's reason for a Write or an Edit is "Allow: Write <path>".
        let (question, detail) = super::file_change_approval(
            &json!({"reason": "Allow: Write /w/garden/hoo-config.json"}),
            "/w/garden",
        );
        assert_eq!(question, "OK to create hoo-config.json?");
        assert_eq!(detail, "/w/garden/hoo-config.json");
        let (question, detail) = super::file_change_approval(
            &json!({"reason": "Allow: Edit /w/garden/beds.md"}),
            "/w/garden",
        );
        assert_eq!(question, "OK to change beds.md?");
        assert_eq!(detail, "/w/garden/beds.md");

        // Any other reason keeps today's wording, with the folder or grant root.
        let (question, detail) =
            super::file_change_approval(&json!({"reason": "Write seed-kits.md"}), "/w/garden");
        assert_eq!(question, "Write seed-kits.md: OK to change these files?");
        assert_eq!(detail, "Files in /w/garden");
        let (question, detail) =
            super::file_change_approval(&json!({"grantRoot": "/w"}), "/w/garden");
        assert_eq!(question, "OK to change files in this channel's folder?");
        assert_eq!(detail, "Files under /w");
    }

    #[test]
    fn other_tools_say_what_they_did() {
        let did = |tool: &str, arguments: Value, more: Value| {
            let mut item = json!({"type": "dynamicToolCall", "id": "i", "tool": tool,
                "arguments": arguments, "status": "completed", "success": true});
            for (k, v) in more.as_object().unwrap() {
                item[k] = v.clone();
            }
            match super::describe_item("t", &item) {
                Some(EngineEvent::Did { text, .. }) => Some(text),
                None => None,
                other => panic!("{other:?}"),
            }
        };
        let is = |tool: &str, args: Value, words: &str| {
            assert_eq!(did(tool, args, json!({})).as_deref(), Some(words));
        };
        is("Read", json!({"path": "/w/notes/plan.md"}), "Read plan.md");
        is("Grep", json!({"pattern": "x"}), "Searched the files");
        is(
            "WebFetch",
            json!({"url": "https://example.com/a?b=c"}),
            "Read a page on example.com",
        );
        is(
            "Agent",
            json!({"description": "Check the tests", "prompt": "…"}),
            "Gave a helper a part: Check the tests",
        );
        assert_eq!(did("TodoWrite", json!({}), json!({})), None);
        assert_eq!(
            did("Read", json!({"path": "a"}), json!({"success": false})),
            None
        );
        assert_eq!(
            did(
                "issue_list",
                json!({}),
                json!({"origin": {"kind": "mcp", "server": "linear"}})
            )
            .as_deref(),
            Some("Used linear")
        );
    }

    #[test]
    fn an_unsupported_effort_is_recognised() {
        assert!(super::refuses_effort(
            "effort medium is not supported by mock-model; supported efforts: off"
        ));
        assert!(!super::refuses_effort("the turn failed"));
    }

    #[test]
    fn an_old_hoocode_is_refused() {
        assert!(super::check_version("hoocode/1.0.11").is_err());
        assert!(super::check_version("hoocode/1.0.12").is_ok());
        assert!(super::check_version("hoocode/1.1.0-dev (macos)").is_ok());
        assert!(super::check_version("hoocode").is_ok());
    }

    use super::*;
    use crate::appserver::tests::{Fake, fake};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    fn engine() -> (
        HoocodeEngine,
        mpsc::Receiver<EngineEvent>,
        mpsc::Receiver<Fake>,
    ) {
        let (etx, erx) = mpsc::channel();
        let (ftx, frx) = mpsc::channel();
        let spawner: Spawner = Box::new(move |_folder, handler| {
            let ((r, w), server) = fake();
            ftx.send(server).unwrap();
            Ok((Connection::new(r, w, handler)?, None))
        });
        (HoocodeEngine::with_spawner(spawner, etx), erx, frx)
    }

    /// Answers each request in order with the given results, on its own thread.
    fn serve(mut s: Fake, script: Vec<(&'static str, Value)>) -> thread::JoinHandle<Fake> {
        thread::spawn(move || {
            for (method, result) in script {
                let req = s.next();
                assert_eq!(req["method"], method, "{req}");
                if req.get("id").is_some() {
                    s.send(json!({"jsonrpc":"2.0","id":req["id"],"result":result}));
                }
            }
            s
        })
    }

    #[test]
    fn a_task_runs_asks_and_finishes() {
        let (mut eng, events, servers) = engine();
        let brief = TaskBrief {
            task_id: "t1".into(),
            title: "Pick seed kits".into(),
            folder: "/w/garden".into(),
            prompt: "Pick 3 seed kits for spring".into(),
            ..Default::default()
        };
        let starter = thread::spawn(move || {
            let r = eng.send(brief);
            (eng, r)
        });
        let server = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let handle = serve(
            server,
            vec![
                ("initialize", json!({"userAgent":"hoocode"})),
                ("initialized", json!(null)),
                (
                    "thread/start",
                    json!({"thread":{"id":"th1","sessionId":"s-123"}}),
                ),
                (
                    "turn/start",
                    json!({"turn":{"id":"u1","items":[],"status":"inProgress"}}),
                ),
            ],
        );
        let (mut eng, r) = starter.join().unwrap();
        r.unwrap();
        let mut server = handle.join().unwrap();
        assert_eq!(
            events.recv().unwrap(),
            EngineEvent::Started {
                task_id: "t1".into(),
                session: SessionRef {
                    id: "s-123".into(),
                    cwd: "/w/garden".into(),
                    thread: "th1".into(),
                }
            }
        );

        server.send(json!({"jsonrpc":"2.0","method":"item/completed","params":{"threadId":"th1","turnId":"u1","completedAtMs":1,
            "item":{"type":"commandExecution","id":"i1","command":"ls","cwd":"/w","source":"agent","status":"completed","exitCode":0}}}));
        assert_eq!(
            events.recv().unwrap(),
            EngineEvent::Did {
                task_id: "t1".into(),
                text: "Ran ls".into()
            }
        );

        // The agent's own plan becomes the task's checklist, in its words.
        server.send(json!({"jsonrpc":"2.0","method":"turn/plan/updated","params":{"threadId":"th1","turnId":"u1",
            "explanation":null,"plan":[{"step":"Find seed kits","status":"completed"},
            {"step":"Write the list","status":"inProgress"},{"step":"  ","status":"pending"}]}}));
        assert_eq!(
            events.recv().unwrap(),
            EngineEvent::Plan {
                task_id: "t1".into(),
                turn: "u1".into(),
                replay: false,
                steps: vec![
                    hoomate_protocol::Step {
                        text: "Find seed kits".into(),
                        done: true
                    },
                    hoomate_protocol::Step {
                        text: "Write the list".into(),
                        done: false
                    },
                ]
            }
        );

        server.send(json!({"jsonrpc":"2.0","id":7,"method":"item/fileChange/requestApproval",
            "params":{"threadId":"th1","turnId":"u1","itemId":"i2","startedAtMs":1,"reason":"Write seed-kits.md"}}));
        let EngineEvent::Asks { task_id, ask } = events.recv().unwrap() else {
            panic!("expected an ask")
        };
        assert_eq!(task_id, "t1");
        assert_eq!(
            ask.question,
            "Write seed-kits.md: OK to change these files?"
        );
        assert_eq!(ask.detail, "Files in /w/garden");
        eng.answer("t1", &ask.id, APPROVE_TASK).unwrap();
        let resp = server.next();
        assert_eq!(resp["id"], 7);
        assert_eq!(resp["result"]["decision"], "acceptForSession");
        assert!(eng.answer("t1", &ask.id, APPROVE).is_err());

        server.send(json!({"jsonrpc":"2.0","method":"item/completed","params":{"threadId":"th1","turnId":"u1","completedAtMs":2,
            "item":{"type":"agentMessage","id":"i3","text":"Found 3 seed kits."}}}));
        server.send(
            json!({"jsonrpc":"2.0","method":"turn/completed","params":{"threadId":"th1",
            "turn":{"id":"u1","items":[],"status":"completed"}}}),
        );
        assert_eq!(
            events.recv().unwrap(),
            EngineEvent::Said {
                task_id: "t1".into(),
                text: "Found 3 seed kits.".into()
            }
        );
        assert_eq!(
            events.recv().unwrap(),
            EngineEvent::Finished {
                task_id: "t1".into(),
                result: Ok(())
            }
        );

        // A reply after the turn ended starts a new one in the same thread.
        let replier = thread::spawn(move || {
            let r = eng.send(TaskBrief {
                task_id: "t1".into(),
                folder: "/w/garden".into(),
                prompt: "Only sea-facing ones".into(),
                ..Default::default()
            });
            (eng, r)
        });
        let req = server.next();
        assert_eq!(req["method"], "turn/start");
        assert_eq!(req["params"]["threadId"], "th1");
        assert_eq!(req["params"]["input"][0]["text"], "Only sea-facing ones");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{"turn":{"id":"u2"}}}));
        let (_eng, r) = replier.join().unwrap();
        r.unwrap();

        // The server going away ends the running turn.
        drop(server);
        assert_eq!(
            events.recv_timeout(Duration::from_secs(5)).unwrap(),
            EngineEvent::Finished {
                task_id: "t1".into(),
                result: Err("The agent quit unexpectedly".into())
            }
        );
    }

    /// Starts task t1 in /w with turn u1 running.
    fn running(
        eng: HoocodeEngine,
        events: &mpsc::Receiver<EngineEvent>,
        servers: &mpsc::Receiver<Fake>,
    ) -> (HoocodeEngine, Fake) {
        let mut eng = eng;
        let starter = thread::spawn(move || {
            let r = eng.send(TaskBrief {
                task_id: "t1".into(),
                folder: "/w".into(),
                prompt: "go".into(),
                ..Default::default()
            });
            (eng, r)
        });
        let server = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let handle = serve(
            server,
            vec![
                ("initialize", json!({})),
                ("initialized", json!(null)),
                ("thread/start", json!({"thread":{"id":"th1"}})),
                ("turn/start", json!({"turn":{"id":"u1"}})),
            ],
        );
        let (eng, r) = starter.join().unwrap();
        r.unwrap();
        let server = handle.join().unwrap();
        assert!(matches!(
            events.recv().unwrap(),
            EngineEvent::Started { .. }
        ));
        (eng, server)
    }

    fn turn_ended(server: &mut Fake, turn: &str, status: &str) {
        server.send(
            json!({"jsonrpc":"2.0","method":"turn/completed","params":{"threadId":"th1",
            "turn":{"id":turn,"items":[],"status":status}}}),
        );
    }

    /// Runs an engine call that asks hoocode something, and answers it.
    fn asked(
        mut eng: HoocodeEngine,
        server: &mut Fake,
        call: impl FnOnce(&mut HoocodeEngine) + Send + 'static,
        method: &str,
        answer: Value,
    ) -> HoocodeEngine {
        let caller = thread::spawn(move || {
            call(&mut eng);
            eng
        });
        let req = server.next();
        assert_eq!(req["method"], method);
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":answer}));
        caller.join().unwrap()
    }

    fn next(events: &mpsc::Receiver<EngineEvent>) -> EngineEvent {
        events.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn a_silent_turn_is_asked_about_and_never_stopped() {
        let (eng, events, servers) = engine();
        let eng = eng.ask_after(Duration::ZERO);
        let (eng, mut server) = running(eng, &events, &servers);
        let read = |says: &str| json!({"thread": {"id": "th1", "status": {"type": says}}});
        let eng = asked(
            eng,
            &mut server,
            |e| e.close_idle(),
            "thread/read",
            read("active"),
        );
        let checked = |alive| EngineEvent::Checked {
            task_id: "t1".into(),
            alive,
        };
        assert_eq!(next(&events), checked(Alive::Runs));
        // The person asks.
        let _eng = asked(
            eng,
            &mut server,
            |e| e.check("t1"),
            "thread/read",
            read("idle"),
        );
        assert_eq!(next(&events), checked(Alive::Idle));
    }

    #[test]
    fn what_runs_now_is_the_last_step_that_has_not_ended() {
        let (eng, events, servers) = engine();
        let (_eng, mut server) = running(eng, &events, &servers);
        let mut step = |what: &str, id: &str, cmd: &str| {
            server.send(
                json!({"jsonrpc":"2.0","method":format!("item/{what}"),"params":{"threadId":"th1",
                "item":{"type":"commandExecution","id":id,"command":cmd,"status":"inProgress"}}}),
            );
        };
        let doing = |text: &str| EngineEvent::Doing {
            task_id: "t1".into(),
            text: text.into(),
        };
        step("started", "a", "cargo build");
        assert_eq!(next(&events), doing("Ran cargo build"));
        step("started", "b", "cargo test");
        assert_eq!(next(&events), doing("Ran cargo test"));
        step("completed", "b", "cargo test");
        assert_eq!(next(&events), doing("Ran cargo build"));
        assert!(matches!(next(&events), EngineEvent::Did { .. }));
        step("completed", "a", "cargo build");
        assert_eq!(next(&events), doing(""));
    }

    /// Before, every message of the folder went to the dead hoocode for up to 30 minutes.
    #[test]
    fn a_hoocode_that_died_is_replaced_on_the_next_message() {
        let (eng, events, servers) = engine();
        let (mut eng, server) = running(eng, &events, &servers);
        drop(server);
        assert_eq!(
            next(&events),
            EngineEvent::Finished {
                task_id: "t1".into(),
                result: Err("The agent quit unexpectedly".into())
            }
        );
        let replier = thread::spawn(move || {
            let r = eng.send(TaskBrief {
                task_id: "t1".into(),
                folder: "/w".into(),
                prompt: "go on".into(),
                resume: Some("th1".into()),
                ..Default::default()
            });
            (eng, r)
        });
        let another = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let handle = serve(
            another,
            vec![
                ("initialize", json!({})),
                ("initialized", json!(null)),
                ("thread/resume", json!({"thread":{"id":"th1"}})),
                ("turn/start", json!({"turn":{"id":"u2"}})),
            ],
        );
        let (_eng, r) = replier.join().unwrap();
        r.unwrap();
        let _server = handle.join().unwrap();
        assert!(matches!(next(&events), EngineEvent::Started { .. }));
    }

    #[test]
    fn new_words_wait_for_a_silent_step() {
        let (eng, events, servers) = engine();
        let (mut eng, mut server) = running(eng, &events, &servers);
        eng.close_idle();
        // A reply steers the running turn, however long it said nothing.
        let replier = thread::spawn(move || {
            let r = eng.send(TaskBrief {
                task_id: "t1".into(),
                folder: "/w".into(),
                prompt: "also this".into(),
                ..Default::default()
            });
            (eng, r)
        });
        let req = server.next();
        assert_eq!(req["method"], "turn/steer");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{"turnId":"u1"}}));
        replier.join().unwrap().1.unwrap();
    }

    #[test]
    fn a_late_answer_does_not_read_as_silence() {
        let (eng, events, servers) = engine();
        let eng = eng.ask_after(Duration::from_millis(300));
        let (mut eng, mut server) = running(eng, &events, &servers);
        server.send(json!({"jsonrpc":"2.0","id":7,"method":"item/fileChange/requestApproval",
            "params":{"threadId":"th1","turnId":"u1","itemId":"i2","startedAtMs":1,"reason":"Write a.md"}}));
        let EngineEvent::Asks { ask, .. } = events.recv().unwrap() else {
            panic!("expected an ask")
        };
        // A pending ask is waiting, not silence.
        thread::sleep(Duration::from_millis(400));
        eng.close_idle();
        eng.answer("t1", &ask.id, APPROVE).unwrap();
        assert_eq!(server.next()["id"], 7);
        // Just answered: neither stopped nor restarted.
        let replier = thread::spawn(move || {
            eng.close_idle();
            let r = eng.send(TaskBrief {
                task_id: "t1".into(),
                folder: "/w".into(),
                prompt: "and b.md".into(),
                ..Default::default()
            });
            (eng, r)
        });
        let req = server.next();
        assert_eq!(req["method"], "turn/steer");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{"turnId":"u1"}}));
        replier.join().unwrap().1.unwrap();
    }

    #[test]
    fn forgetting_a_turn_blocked_on_an_ask_interrupts_it() {
        let (eng, events, servers) = engine();
        let (mut eng, mut server) = running(eng, &events, &servers);
        server.send(json!({"jsonrpc":"2.0","id":7,"method":"item/fileChange/requestApproval",
            "params":{"threadId":"th1","turnId":"u1","itemId":"i2","startedAtMs":1,"reason":"Write a.md"}}));
        let EngineEvent::Asks { ask, .. } = events.recv().unwrap() else {
            panic!("expected an ask")
        };
        // Forgetting returns at once (the interrupt runs on a side thread) and asks
        // hoocode to interrupt the blocked turn, without starting a new server.
        eng.forget("t1");
        assert!(servers.try_recv().is_err(), "forget started a server");
        let req = server.next();
        assert_eq!(req["method"], "turn/interrupt");
        assert_eq!(req["params"]["threadId"], "th1");
        assert_eq!(req["params"]["turnId"], "u1");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{}}));
        // The turn's late end belongs to a forgotten thread: no event, and the ask is gone.
        turn_ended(&mut server, "u1", "interrupted");
        assert!(events.try_recv().is_err());
        assert!(eng.answer("t1", &ask.id, APPROVE).is_err());
    }

    #[test]
    fn forgetting_a_running_turn_without_an_ask_interrupts_it() {
        let (eng, events, servers) = engine();
        let (mut eng, mut server) = running(eng, &events, &servers);
        // No ask is open, but the turn is live: left alone it could ask later, to a
        // thread nobody knows any more.
        eng.forget("t1");
        assert!(servers.try_recv().is_err(), "forget started a server");
        let req = server.next();
        assert_eq!(req["method"], "turn/interrupt");
        assert_eq!(req["params"]["threadId"], "th1");
        assert_eq!(req["params"]["turnId"], "u1");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{}}));
    }

    #[test]
    fn a_turn_is_not_over_before_its_pictures() {
        let folder = std::env::temp_dir().join(format!("hoomate-draws-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (tx, events) = mpsc::channel();
        let book = Arc::new(Mutex::new(Book::default()));
        lock(&book)
            .tasks_by_thread
            .insert("th1".into(), "t1".into());
        let hear = |method: &str, params: Value| {
            let mut params = params;
            params["threadId"] = json!("th1");
            let method = method.to_string();
            on_incoming(
                &book,
                &tx,
                ("/w", 1),
                Incoming::Notification { method, params },
            );
        };
        let starts = |turn: &str| hear("turn/started", json!({"turn": {"id": turn}}));
        let ends = |turn: &str| {
            let turn = json!({"id": turn, "status": "completed"});
            hear("turn/completed", json!({ "turn": turn }));
        };
        let draws = |n: u32| {
            let path = folder.join(format!("img-{n}.png"));
            let text = format!(
                "img-{n} started. The file does not exist yet. It will be saved to {}. Do other \
                 work that is left, or end your turn now.",
                path.display()
            );
            let item = json!({"type": "dynamicToolCall", "tool": "Image", "status": "completed",
                "success": true, "arguments": {"action": "create", "prompt": "A red kite"},
                "contentItems": [{"type": "inputText", "text": text}]});
            hear("item/completed", json!({ "item": item }));
        };
        let heard = || -> Vec<String> {
            let name = |d: &Document| d.path.rsplit('/').next().unwrap().to_string();
            events
                .try_iter()
                .filter_map(|e| match e {
                    EngineEvent::Wrote { files, .. } => {
                        assert_eq!(files[0].title, "A red kite");
                        Some(files.iter().map(name).collect::<Vec<_>>().join(" "))
                    }
                    EngineEvent::Finished { result, .. } => Some(format!("{result:?}")),
                    _ => None,
                })
                .collect()
        };
        // Two pictures: each one that comes starts a turn. The provider chose another ending.
        starts("u1");
        draws(1);
        draws(2);
        ends("u1");
        assert!(heard().is_empty());
        std::fs::write(folder.join("img-1.png"), "x").unwrap();
        starts("u2");
        ends("u2");
        assert_eq!(heard(), ["img-1.png"]);
        std::fs::write(folder.join("img-2.webp"), "x").unwrap();
        starts("u3");
        ends("u3");
        assert_eq!(heard(), ["img-2.webp", "Ok(())"]);

        // One that fails starts a turn too, and leaves no file.
        starts("u4");
        draws(3);
        ends("u4");
        assert!(heard().is_empty());
        assert!(lock(&book).drawing.contains_key("t1"));
        starts("u5");
        ends("u5");
        assert_eq!(heard(), ["Ok(())"]);

        // One that never comes is given up.
        starts("u6");
        draws(4);
        ends("u6");
        let now = Instant::now();
        assert!(lock(&book).gave_up_drawing(now).is_empty());
        assert_eq!(lock(&book).gave_up_drawing(now + DRAWING * 2), ["t1"]);
        assert!(lock(&book).drawing.is_empty());

        // One that is there before the turn ends is part of it.
        starts("u7");
        draws(5);
        std::fs::write(folder.join("img-5.png"), "x").unwrap();
        ends("u7");
        assert_eq!(heard(), ["img-5.png", "Ok(())"]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn forgetting_without_a_running_turn_sends_no_interrupt() {
        let (eng, events, servers) = engine();
        let (mut eng, mut server) = running(eng, &events, &servers);
        turn_ended(&mut server, "u1", "completed");
        assert!(matches!(
            events.recv().unwrap(),
            EngineEvent::Finished { .. }
        ));
        eng.forget("t1");
        // Nothing is written to the server: read on a side thread so the test can time out.
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let req = server.next();
            let _ = tx.send(req);
        });
        assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
        assert!(servers.try_recv().is_err(), "forget started a server");
    }

    #[test]
    fn retry_stops_the_step_and_goes_on_with_new_words() {
        let (eng, events, servers) = engine();
        let eng = eng.ask_after(Duration::from_secs(3600));
        let (mut eng, mut server) = running(eng, &events, &servers);
        let replier = thread::spawn(move || {
            let r = eng.send(TaskBrief {
                task_id: "t1".into(),
                folder: "/w".into(),
                prompt: "use ~/github/hoomate".into(),
                instead: true,
                ..Default::default()
            });
            (eng, r)
        });
        let req = server.next();
        assert_eq!(req["method"], "turn/interrupt");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{}}));
        turn_ended(&mut server, "u1", "interrupted");
        let req = server.next();
        assert_eq!(req["method"], "turn/start");
        assert_eq!(req["params"]["input"][0]["text"], "use ~/github/hoomate");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{"turn":{"id":"u2"}}}));
        let (_eng, r) = replier.join().unwrap();
        r.unwrap();
        // The old turn's end did not stop the task.
        turn_ended(&mut server, "u2", "completed");
        assert_eq!(
            events.recv_timeout(Duration::from_secs(5)).unwrap(),
            EngineEvent::Finished {
                task_id: "t1".into(),
                result: Ok(())
            }
        );
    }

    #[test]
    fn the_late_end_of_a_let_go_turn_is_ignored() {
        let (eng, events, servers) = engine();
        let eng = eng.ask_after(Duration::from_secs(3600));
        let (mut eng, mut server) = running(eng, &events, &servers);
        let replier = thread::spawn(move || {
            let r = eng.send(TaskBrief {
                task_id: "t1".into(),
                folder: "/w".into(),
                prompt: "again".into(),
                instead: true,
                ..Default::default()
            });
            (eng, r)
        });
        // hoocode takes the interrupt but the old turn never ends in time.
        let req = server.next();
        assert_eq!(req["method"], "turn/interrupt");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{}}));
        let req = server.next();
        assert_eq!(req["method"], "turn/start");
        // The old turn ends at last, before the new one is even known.
        turn_ended(&mut server, "u1", "interrupted");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{"turn":{"id":"u2"}}}));
        replier.join().unwrap().1.unwrap();
        turn_ended(&mut server, "u2", "completed");
        assert_eq!(
            events.recv_timeout(Duration::from_secs(5)).unwrap(),
            EngineEvent::Finished {
                task_id: "t1".into(),
                result: Ok(())
            }
        );
    }

    #[test]
    fn an_idle_session_closes_and_reopens_on_the_next_message() {
        let (eng, events, servers) = engine();
        let mut eng = eng.idle_after(Duration::ZERO);
        let brief = TaskBrief {
            task_id: "t1".into(),
            folder: "/w".into(),
            prompt: "go".into(),
            ..Default::default()
        };
        let starter = thread::spawn(move || {
            let r = eng.send(brief);
            (eng, r)
        });
        let server = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let handle = serve(
            server,
            vec![
                ("initialize", json!({})),
                ("initialized", json!(null)),
                ("thread/start", json!({"thread":{"id":"th1"}})),
                ("turn/start", json!({"turn":{"id":"u1"}})),
            ],
        );
        let (mut eng, r) = starter.join().unwrap();
        r.unwrap();
        let mut server = handle.join().unwrap();
        let _started = events.recv().unwrap();

        // A running turn keeps the session open.
        eng.close_idle();
        assert!(eng.thread_of("t1").is_ok());

        server.send(
            json!({"jsonrpc":"2.0","method":"turn/completed","params":{"threadId":"th1",
            "turn":{"id":"u1","items":[],"status":"completed"}}}),
        );
        assert!(matches!(
            events.recv().unwrap(),
            EngineEvent::Finished { result: Ok(()), .. }
        ));

        // Idle now: the session is closed and the folder's server stops.
        let closer = thread::spawn(move || {
            eng.close_idle();
            eng
        });
        let req = server.next();
        assert_eq!(req["method"], "thread/unsubscribe");
        assert_eq!(req["params"]["threadId"], "th1");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{"status":"unsubscribed"}}));
        let mut eng = closer.join().unwrap();
        assert!(eng.thread_of("t1").is_err());
        assert!(eng.servers.is_empty());

        // The next message starts a server again and reopens the same session.
        let replier = thread::spawn(move || {
            let r = eng.send(TaskBrief {
                task_id: "t1".into(),
                folder: "/w".into(),
                prompt: "and more".into(),
                resume: Some("th1".into()),
                ..Default::default()
            });
            (eng, r)
        });
        let server = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let handle = serve(
            server,
            vec![
                ("initialize", json!({})),
                ("initialized", json!(null)),
                ("thread/resume", json!({"thread":{"id":"th1"}})),
                ("turn/start", json!({"turn":{"id":"u2"}})),
            ],
        );
        let (_eng, r) = replier.join().unwrap();
        r.unwrap();
        handle.join().unwrap();
        let EngineEvent::Started { session, .. } = events.recv().unwrap() else {
            panic!("expected Started")
        };
        assert_eq!(session.thread, "th1");
    }

    #[test]
    fn a_plan_replayed_before_the_next_turn_starts_is_a_replay() {
        let (mut eng, events, servers) = engine();
        let brief = TaskBrief {
            task_id: "t1".into(),
            folder: "/w".into(),
            prompt: "go on".into(),
            resume: Some("th1".into()),
            ..Default::default()
        };
        let sender = thread::spawn(move || eng.send(brief));
        let mut server = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let req = server.next();
        assert_eq!(req["method"], "initialize");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{"userAgent":"hoocode"}}));
        assert_eq!(server.next()["method"], "initialized");
        let req = server.next();
        assert_eq!(req["method"], "thread/resume");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{"thread":{"id":"th1"}}}));
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(5)).unwrap(),
            EngineEvent::Started { .. }
        ));
        // hoocode replays the plan of the turn that ran before the resume, then waits for the
        // new turn's start: no turn is recorded yet, so the plan is not the running turn's.
        server.send(json!({"jsonrpc":"2.0","method":"turn/plan/updated","params":{"threadId":"th1",
            "turnId":"old","explanation":null,"plan":[{"step":"Find seed kits","status":"completed"}]}}));
        assert_eq!(
            events.recv_timeout(Duration::from_secs(5)).unwrap(),
            EngineEvent::Plan {
                task_id: "t1".into(),
                turn: "old".into(),
                replay: true,
                steps: vec![hoomate_protocol::Step {
                    text: "Find seed kits".into(),
                    done: true
                }]
            }
        );
        let req = server.next();
        assert_eq!(req["method"], "turn/start");
        server.send(json!({"jsonrpc":"2.0","id":req["id"],"result":{"turn":{"id":"u2"}}}));
        sender.join().unwrap().unwrap();
    }

    #[test]
    fn a_restarted_host_reopens_the_same_session() {
        let (mut eng, events, servers) = engine();
        let brief = TaskBrief {
            task_id: "t1".into(),
            folder: "/w".into(),
            prompt: "go on".into(),
            resume: Some("th1".into()),
            ..Default::default()
        };
        let sender = thread::spawn(move || eng.send(brief));
        let server = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let handle = serve(
            server,
            vec![
                ("initialize", json!({"userAgent":"hoocode"})),
                ("initialized", json!(null)),
                (
                    "thread/resume",
                    json!({"thread":{"id":"th1","sessionId":"s-1"}}),
                ),
                ("turn/start", json!({"turn":{"id":"u9"}})),
            ],
        );
        sender.join().unwrap().unwrap();
        handle.join().unwrap();
        let EngineEvent::Started { session, .. } = events.recv().unwrap() else {
            panic!("expected Started")
        };
        assert_eq!(
            (session.id.as_str(), session.thread.as_str()),
            ("s-1", "th1")
        );
    }

    #[test]
    fn a_lost_session_is_replaced_with_a_note() {
        let (mut eng, events, servers) = engine();
        let brief = TaskBrief {
            task_id: "channel:c1".into(),
            title: "Home".into(),
            folder: "/w".into(),
            prompt: "hi".into(),
            role: Role::Coordinator,
            resume: Some("gone".into()),
            ..Default::default()
        };
        let sender = thread::spawn(move || eng.send(brief));
        let mut s = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let init = s.next();
        s.send(json!({"jsonrpc":"2.0","id":init["id"],"result":{}}));
        assert_eq!(s.next()["method"], "initialized");
        assert_eq!(init["params"]["capabilities"]["requestUserInput"], true);
        let resume = s.next();
        assert_eq!(resume["method"], "thread/resume");
        // A channel agent's tools, limits and instructions go with the resume too.
        assert_eq!(resume["params"]["dynamicTools"][0]["name"], "task_start");
        assert!(
            resume["params"]["developerInstructions"]
                .as_str()
                .unwrap()
                .contains("task_start")
        );
        assert_eq!(resume["params"]["sandbox"], "read-only");
        s.send(json!({"jsonrpc":"2.0","id":resume["id"],"error":{"code":-32600,"message":"no such thread"}}));
        let start = s.next();
        assert_eq!(start["method"], "thread/start");
        let said = start["params"]["developerInstructions"].as_str().unwrap();
        assert!(said.contains("task_start"), "{said}");
        assert_eq!(start["params"]["dynamicTools"].as_array().unwrap().len(), 6);
        assert_eq!(start["params"]["sandbox"], "read-only");
        s.send(json!({"jsonrpc":"2.0","id":start["id"],"result":{"thread":{"id":"th2"}}}));
        let turn = s.next();
        assert_eq!(turn["method"], "turn/start");
        // Before hoocode 1.0.15 developerInstructions are dropped, so a new session's first message has them.
        let first = turn["params"]["input"][0]["text"].as_str().unwrap();
        assert!(first.starts_with(said), "{first}");
        s.send(json!({"jsonrpc":"2.0","id":turn["id"],"result":{"turn":{"id":"u1"}}}));
        sender.join().unwrap().unwrap();
        assert_eq!(
            events.recv().unwrap(),
            EngineEvent::Note {
                task_id: "channel:c1".into(),
                text: REOPEN_FAILED.into()
            }
        );
        let EngineEvent::Started { session, .. } = events.recv().unwrap() else {
            panic!("expected Started")
        };
        assert_eq!(session.thread, "th2");
    }

    /// Opens one conversation on a fresh fake server and returns the server.
    fn opened(
        eng: HoocodeEngine,
        servers: &mpsc::Receiver<Fake>,
        role: Role,
    ) -> (HoocodeEngine, Fake) {
        let mut eng = eng;
        let brief = TaskBrief {
            task_id: if role == Role::Coordinator {
                "channel:c1".into()
            } else {
                "t1".into()
            },
            title: "Home".into(),
            folder: "/w".into(),
            prompt: "go".into(),
            role,
            resume: None,
            ..Default::default()
        };
        let starter = thread::spawn(move || {
            let r = eng.send(brief);
            (eng, r)
        });
        let server = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let handle = serve(
            server,
            vec![
                ("initialize", json!({})),
                ("initialized", json!(null)),
                ("thread/start", json!({"thread":{"id":"th1"}})),
                ("turn/start", json!({"turn":{"id":"u1"}})),
            ],
        );
        let (eng, r) = starter.join().unwrap();
        r.unwrap();
        (eng, handle.join().unwrap())
    }

    #[test]
    fn a_channel_agent_calls_hoomates_tools() {
        let (eng, events, servers) = engine();
        let (mut eng, mut server) = opened(eng, &servers, Role::Coordinator);
        let _started = events.recv().unwrap();
        server.send(json!({"jsonrpc":"2.0","id":11,"method":"item/tool/call","params":{"threadId":"th1","turnId":"u1",
            "callId":"c9","namespace":null,"tool":"task_start","arguments":{"title":"Plan","brief":"Plan it"}}}));
        let EngineEvent::ToolCall {
            task_id,
            call_id,
            tool,
            arguments,
        } = events.recv().unwrap()
        else {
            panic!("expected a tool call")
        };
        assert_eq!(
            (task_id.as_str(), call_id.as_str(), tool.as_str()),
            ("channel:c1", "c9", "task_start")
        );
        assert_eq!(arguments["brief"], "Plan it");
        // A session waiting on a tool call is not idle.
        assert_eq!(lock(&eng.book).idle(Instant::now()), Vec::<String>::new());
        eng.tool_result("channel:c1", "c9", "Started task t3", true)
            .unwrap();
        let resp = server.next();
        assert_eq!(resp["id"], 11);
        assert_eq!(resp["result"]["success"], true);
        assert_eq!(resp["result"]["contentItems"][0]["text"], "Started task t3");
        assert!(eng.tool_result("channel:c1", "c9", "again", true).is_err());
    }

    #[test]
    fn questions_go_one_at_a_time() {
        let (eng, events, servers) = engine();
        let (mut eng, mut server) = opened(eng, &servers, Role::Worker);
        let _started = events.recv().unwrap();
        server.send(json!({"jsonrpc":"2.0","id":12,"method":"item/tool/requestUserInput","params":{"threadId":"th1","turnId":"u1",
            "itemId":"q","isBlocking":true,"autoResolutionMs":null,"questions":[
                {"id":"q0","header":"Which kit?","question":"Which seed kit should I order?","isOther":true,"isSecret":false,
                 "options":[{"label":"Herbs","description":"Basil and thyme"},{"label":"Tomatoes","recommended":true}]},
                {"id":"q1","header":"Where to?","question":"Where to?","isOther":true,"isSecret":false,"options":null}]}}));
        let EngineEvent::Asks { ask, .. } = events.recv().unwrap() else {
            panic!("expected an ask")
        };
        assert_eq!(ask.kind, AskKind::Input);
        assert_eq!(ask.question, "Which kit?");
        assert_eq!(
            ask.detail,
            "Which seed kit should I order?\nHerbs: Basil and thyme"
        );
        assert_eq!(ask.options[1].style, OptionStyle::Primary);
        assert!(eng.answer("t1", &ask.id, APPROVE).is_err());
        eng.answer("t1", &ask.id, "o1").unwrap();
        let EngineEvent::Asks { ask: next, .. } = events.recv().unwrap() else {
            panic!("expected the second question")
        };
        assert_eq!(next.question, "Where to?");
        assert!(next.options.is_empty());
        eng.answer_text("t1", &next.id, "The balcony").unwrap();
        let resp = server.next();
        assert_eq!(resp["id"], 12);
        assert_eq!(resp["result"]["answers"]["q0"]["answers"][0], "Tomatoes");
        assert_eq!(resp["result"]["answers"]["q1"]["answers"][0], "The balcony");
    }

    #[test]
    fn a_worker_starts_and_resumes_with_its_settings() {
        use hoomate_protocol::{Approvals, AskWhen, FileAccess, Resolved};
        let (mut eng, _events, servers) = engine();
        let mut approvals = Approvals {
            ask: AskWhen::Always,
            files: FileAccess::ReadOnly,
            ..Approvals::default()
        };
        approvals.always_ask.set(0, false);
        let brief = TaskBrief {
            task_id: "t1".into(),
            title: "Prune".into(),
            folder: "/w".into(),
            prompt: "go".into(),
            instead: false,
            role: Role::Worker,
            resume: Some("old".into()),
            settings: Resolved {
                model: Some("m-1".into()),
                effort: Some("high".into()),
                approvals,
                ..Resolved::default()
            },
        };
        let sender = thread::spawn(move || eng.send(brief));
        let mut s = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let init = s.next();
        s.send(json!({"jsonrpc":"2.0","id":init["id"],"result":{}}));
        assert_eq!(s.next()["method"], "initialized");
        let resume = s.next();
        assert_eq!(resume["method"], "thread/resume");
        let p = &resume["params"];
        assert_eq!(
            (
                p["threadId"].as_str(),
                p["model"].as_str(),
                p["effort"].as_str()
            ),
            (Some("old"), Some("m-1"), Some("high"))
        );
        assert_eq!(
            (p["approvalPolicy"].as_str(), p["sandbox"].as_str()),
            (Some("untrusted"), Some("read-only"))
        );
        s.send(json!({"jsonrpc":"2.0","id":resume["id"],"error":{"code":-32600,"message":"gone"}}));
        let start = s.next();
        assert_eq!(start["method"], "thread/start");
        let p = &start["params"];
        assert_eq!(p["sandbox"], "read-only");
        assert_eq!(p["model"], "m-1");
        let said = p["developerInstructions"].as_str().unwrap();
        assert!(said.contains("Always ask the person first"), "{said}");
        assert!(!said.contains("git push") && said.contains("deleting files"));
        s.send(json!({"jsonrpc":"2.0","id":start["id"],"result":{"thread":{"id":"th2"}}}));
        let turn = s.next();
        s.send(json!({"jsonrpc":"2.0","id":turn["id"],"result":{"turn":{"id":"u1"}}}));
        sender.join().unwrap().unwrap();
    }

    #[test]
    fn a_coordinator_gets_no_policy_and_no_always_ask_line() {
        let brief = TaskBrief {
            role: Role::Coordinator,
            title: "Home".into(),
            ..Default::default()
        };
        let p = session_params(&brief, true);
        assert!(p.get("approvalPolicy").is_none() && p.get("sandbox").is_none());
        assert!(!instructions(&brief).contains("Always ask"));
        assert!(!instructions(&brief).contains(PAGES));
    }

    #[test]
    fn final_answer_asks_for_plain_words_and_every_step_does_not() {
        let mut brief = TaskBrief {
            role: Role::Worker,
            title: "Fix".into(),
            ..Default::default()
        };
        assert!(instructions(&brief).contains(FINAL_ANSWER));
        assert!(instructions(&brief).contains(PAGES));
        assert!(instructions(&brief).contains(DECLINED));
        brief.role = Role::Coordinator;
        assert!(instructions(&brief).contains(FINAL_ANSWER_CHANNEL));
        assert!(!instructions(&brief).contains(FINAL_ANSWER));
        brief.settings.post = PostToChannel::Everything;
        assert!(!instructions(&brief).contains(FINAL_ANSWER_CHANNEL));
    }

    #[test]
    fn model_list_becomes_menu_entries() {
        let r = json!({"data":[
            {"id":"a","model":"a","displayName":"Model A","description":"","hidden":false,"isDefault":true,
             "defaultReasoningEffort":"medium","supportedReasoningEfforts":[
                {"reasoningEffort":"low","description":""},{"reasoningEffort":"medium","description":""}]},
            {"id":"b","model":"b","displayName":"","description":"","hidden":true,"isDefault":false,
             "defaultReasoningEffort":"low","supportedReasoningEfforts":[]}
        ]});
        let m = models_from(&r);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].name, "Model A");
        assert_eq!(m[0].efforts, ["low", "medium"]);
        assert_eq!(m[0].default_effort.as_deref(), Some("medium"));
    }

    #[test]
    fn describes_items() {
        let d = |v: Value| describe_item("t", &v);
        assert_eq!(
            d(json!({"type":"fileChange","changes":[{"path":"/w/a.md"},{"path":"/w/b.md"}]})),
            Some(EngineEvent::Did {
                task_id: "t".into(),
                text: "Changed 2 files: a.md, b.md".into()
            })
        );
        assert_eq!(
            d(json!({"type":"fileChange","status":"declined","changes":[{"path":"/w/a.md"}]})),
            Some(EngineEvent::Did {
                task_id: "t".into(),
                text: "Did not change a.md".into()
            })
        );
        assert_eq!(
            d(
                json!({"type":"commandExecution","command":"cargo test","status":"failed","exitCode":101})
            ),
            Some(EngineEvent::Did {
                task_id: "t".into(),
                text: "Ran cargo test (exit 101)".into()
            })
        );
        assert_eq!(d(json!({"type":"reasoning"})), None);
        let paths = |v: Value| {
            written(&v)
                .map(|(f, chosen)| (f.into_iter().map(|d| d.path).collect::<Vec<_>>(), chosen))
        };
        assert_eq!(
            paths(json!({"type":"fileChange","status":"completed","changes":[
                {"path":"/w/a.md","kind":{"type":"add"}},
                {"path":"/w/b.md","kind":{"type":"delete"}},
                {"path":"/w/c.md","kind":{"type":"update","movePath":"/w/d.md"}}]})),
            Some((vec!["/w/a.md".to_string(), "/w/d.md".to_string()], false))
        );
        assert_eq!(
            paths(json!({"type":"fileChange","status":"declined","changes":[{"path":"/w/a.md"}]})),
            None
        );
        let (files, chosen) = written(
            &json!({"type":"resultFile","path":"/w/plan.md","kind":"markdown","title":"Trip plan"}),
        )
        .unwrap();
        assert!(chosen);
        assert_eq!(
            files[0],
            Document {
                path: "/w/plan.md".into(),
                kind: "markdown".into(),
                title: "Trip plan".into()
            }
        );
        let (files, _) = written(&json!({"type":"resultFile","path":"/w/notes.txt"})).unwrap();
        assert_eq!(
            (files[0].kind.as_str(), files[0].title.as_str()),
            ("file", "notes.txt")
        );
        assert_eq!(d(json!({"type":"agentMessage","text":"  "})), None);
        let made_up = json!({"type":"agentMessage","text":"<system>Success.</system>"});
        assert_eq!(d(made_up), None);
        assert_eq!(
            super::own_words("<system>Success.</system>\n\nIt rains on Monday."),
            "It rains on Monday."
        );
        let asked = "Use a `<system>` tag for that.";
        assert_eq!(super::own_words(asked), asked);
    }

    #[test]
    fn a_picture_an_image_tool_made_is_written() {
        let saved = "/home/u/.hoocode/sessions/s/images/img-3.png";
        let item = |extra: Value| {
            let mut v = json!({"type":"dynamicToolCall","tool":"Image","status":"completed",
                "success":true,
                "contentItems":[{"type":"inputText","text":format!(
                    "img-3 done. Saved to {saved} (1024\u{d7}1024, m). Tell the user the path.")}] });
            extra.as_object().unwrap().iter().for_each(|(k, val)| {
                v[k] = val.clone();
            });
            v
        };
        let (files, chosen) = written(&item(json!({}))).unwrap();
        assert!(!chosen);
        assert_eq!(
            files,
            [Document {
                path: saved.into(),
                kind: "image".into(),
                title: "img-3.png".into()
            }]
        );
        // Another tool, a failed call and a result naming no picture are not kept.
        assert_eq!(written(&item(json!({"tool":"WebFetch"}))), None);
        assert_eq!(written(&item(json!({"status":"failed"}))), None);
        assert_eq!(written(&item(json!({"success":false}))), None);
        assert_eq!(
            written(
                &json!({"type":"dynamicToolCall","tool":"Image","status":"completed",
                "contentItems":[{"type":"inputText","text":"no picture made"}]})
            ),
            None
        );
        // The same result as a command's output (an Image command line) counts too.
        let (files, _) = written(&json!({"type":"commandExecution","status":"completed",
            "command":"Image create\nPrompt  a kite",
            "aggregatedOutput":format!("img-1 done. Saved to {saved} (1\u{d7}1, m)."), "cwd":"/w"}))
        .unwrap();
        assert_eq!(files[0].path, saved);
    }

    #[test]
    fn a_picture_copied_in_the_shell_is_written() {
        let paths = |v: Value| {
            written(&v)
                .map(|(f, chosen)| (f.into_iter().map(|d| d.path).collect::<Vec<_>>(), chosen))
        };
        let cmd = |command: &str, cwd: &str| json!({"type":"commandExecution","status":"completed","command":command,"cwd":cwd});
        assert_eq!(
            paths(cmd("cp /x/images/img-1.png kite.png", "/w/garden")),
            Some((vec!["/w/garden/kite.png".to_string()], false))
        );
        assert_eq!(
            paths(cmd("cp \"/x/my pic.png\" \"pics/\"", "/w")),
            Some((vec!["/w/pics/my pic.png".to_string()], false))
        );
        assert_eq!(
            paths(cmd("cp -t pics /x/img-1.png /x/notes.txt", "/w")),
            Some((vec!["/w/pics/img-1.png".to_string()], false))
        );
        // Not a copy, chained, failed or of something that is no picture: nothing.
        assert_eq!(paths(cmd("ls kite.png", "/w")), None);
        assert_eq!(paths(cmd("cp a.png b.png && echo done", "/w")), None);
        assert_eq!(paths(cmd("cp a.txt b.txt", "/w")), None);
        assert_eq!(
            paths(
                json!({"type":"commandExecution","status":"failed","command":"cp a.png b.png","cwd":"/w"})
            ),
            None
        );
    }
}

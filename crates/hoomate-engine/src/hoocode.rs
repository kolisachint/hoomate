//! The real engine: hoocode's app-server.
//!
//! One `hoocode app-server` process per channel folder, started on first use with the folder
//! as its working directory (so the folder's AGENTS.md and `.hoocode/` settings apply). Each
//! conversation (a task's worker, a channel's coordinator) is one app-server thread in it, kept
//! for the conversation's life: a new message steers the running turn or starts the next turn in
//! the same thread, and after a restart the thread is reopened with `thread/resume`. The thread's
//! `sessionId` is what `hoocode --session` opens. Approval requests become the task's ask with
//! three buttons; the answer goes back as the request's result (`accept`, `acceptForSession` or
//! `decline`).
//!
//! A session that has been idle for a while (no running turn, no open question; 30 minutes by
//! default) is closed with `thread/unsubscribe`, and a folder's app-server stops once none of its
//! sessions is open. The next message reopens the session with `thread/resume`, as after a
//! restart, so nothing is lost but the memory and the process.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use hoomate_protocol::{Ask, AskKind, SessionRef};
use serde_json::{Value, json};

use crate::appserver::{Connection, Incoming};
use crate::{
    APPROVE, APPROVE_TASK, DECLINE, Engine, EngineError, EngineEvent, REOPEN_FAILED, Role,
    TaskBrief, approval_options,
};

/// Where a task's work stands, as the reader thread and the engine both see it.
#[derive(Default)]
struct Book {
    /// app-server thread id -> task id.
    tasks_by_thread: HashMap<String, String>,
    /// task id -> (thread id, folder).
    threads: HashMap<String, (String, String)>,
    /// task id -> the running turn's id.
    turns: HashMap<String, String>,
    /// ask id -> (task id, the server request's id).
    asks: HashMap<String, (String, Value)>,
    next_ask: u64,
    /// task id -> when its session last did something.
    used: HashMap<String, Instant>,
}

impl Book {
    fn touch(&mut self, task_id: &str) {
        self.used.insert(task_id.to_string(), Instant::now());
    }

    /// Open sessions with nothing running or waiting that were last used before `before`.
    fn idle(&self, before: Instant) -> Vec<String> {
        self.threads
            .keys()
            .filter(|t| !self.turns.contains_key(*t))
            .filter(|t| !self.asks.values().any(|(owner, _)| owner == *t))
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
        gone
    }
}

/// How long a session may sit idle before it is closed.
pub const IDLE_AFTER: Duration = Duration::from_secs(30 * 60);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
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
}

impl HoocodeEngine {
    /// Runs `bin app-server` (normally `hoocode`) in each channel folder.
    pub fn new(bin: impl Into<PathBuf>, events: Sender<EngineEvent>) -> Self {
        let bin = bin.into();
        let spawner: Spawner = Box::new(move |folder, handler| {
            let mut child = Command::new(&bin)
                .arg("app-server")
                .current_dir(folder)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| {
                    io::Error::new(
                        e.kind(),
                        format!("could not start {} app-server: {e}", bin.display()),
                    )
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
        }
    }

    /// Closes sessions after `idle` instead of [`IDLE_AFTER`].
    pub fn idle_after(mut self, idle: Duration) -> Self {
        self.idle_after = idle;
        self
    }

    fn server(&mut self, folder: &str) -> Result<Arc<Connection>, EngineError> {
        if let Some(s) = self.servers.get(folder) {
            return Ok(s.conn.clone());
        }
        let book = self.book.clone();
        let events = self.events.clone();
        let folder_key = folder.to_string();
        let handler: Box<dyn Fn(Incoming) + Send> = Box::new(move |i| {
            on_incoming(&book, &events, &folder_key, i);
        });
        let (conn, child) =
            (self.spawner)(folder, handler).map_err(|e| EngineError(e.to_string()))?;
        conn.request(
            "initialize",
            json!({"clientInfo": {"name": "hoomate", "title": "hoomate", "version": env!("CARGO_PKG_VERSION")}}),
        )
        .map_err(|e| EngineError(format!("hoocode would not start: {e}")))?;
        conn.notify("initialized", json!({}))
            .map_err(|e| EngineError(e.to_string()))?;
        self.servers.insert(
            folder.to_string(),
            Server {
                conn: conn.clone(),
                child,
            },
        );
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
        b.touch(task_id);
        Ok(())
    }
}

impl HoocodeEngine {
    /// Opens the conversation's session: reopens `brief.resume` when given (falling back to a
    /// new session if hoocode no longer has it), else starts a new one. Reports `Started`.
    fn open(&mut self, brief: &TaskBrief) -> Result<(), EngineError> {
        let conn = self.server(&brief.folder)?;
        let mut reopened = None;
        if let Some(thread) = brief.resume.as_deref().filter(|t| !t.is_empty()) {
            match conn.request("thread/resume", json!({ "threadId": thread })) {
                Ok(r) => reopened = Some(r),
                Err(_) => {
                    let _ = self.events.send(EngineEvent::Did {
                        task_id: brief.task_id.clone(),
                        text: REOPEN_FAILED.into(),
                    });
                }
            }
        }
        let r = match reopened {
            Some(r) => r,
            None => conn
                .request(
                    "thread/start",
                    json!({
                        "cwd": brief.folder,
                        "developerInstructions": instructions(brief),
                    }),
                )
                .map_err(EngineError)?,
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
        Ok(())
    }
}

/// The standing instructions of a new session.
fn instructions(brief: &TaskBrief) -> String {
    match brief.role {
        Role::Worker => format!(
            "You are the worker for one hoomate task, \"{}\". Work in this folder. \
             When you need the person, ask one short question and stop.",
            brief.title
        ),
        Role::Coordinator => format!(
            "You are hoomate's coordinator for the channel \"{}\". The person talks to you here. \
             Answer questions and small asks yourself, in a few plain sentences. You may read files \
             in this folder, but never change anything and never run commands that change things. \
             When the person wants real work done (changing files, research that takes many steps, \
             anything that runs for a while), hand it to a task: write the task on its own lines as \
             <task title=\"a short title\">everything the worker needs to know to do it</task> \
             and add one sentence for the person. Each message may carry a list of the channel's \
             tasks and where they stand: use it to answer questions about them. When the person \
             adds to a task that is already open, pass it on with \
             <reply task=\"the task's id\">what the worker needs to know</reply> \
             instead of starting a new task.",
            brief.title
        ),
    }
}

impl Engine for HoocodeEngine {
    fn send(&mut self, brief: TaskBrief) -> Result<(), EngineError> {
        let known = lock(&self.book).threads.contains_key(&brief.task_id);
        if !known {
            self.open(&brief)?;
        }
        self.start_turn(&brief.task_id, &brief.prompt)
    }

    fn forget(&mut self, task_id: &str) {
        lock(&self.book).drop_task(task_id);
    }

    fn answer(&mut self, task_id: &str, ask_id: &str, option_id: &str) -> Result<(), EngineError> {
        let decision = match option_id {
            APPROVE => "accept",
            APPROVE_TASK => "acceptForSession",
            DECLINE => "decline",
            other => return Err(EngineError(format!("unknown answer {other}"))),
        };
        let (owner, request) = lock(&self.book)
            .asks
            .remove(ask_id)
            .ok_or_else(|| EngineError("that question was already settled".into()))?;
        if owner != task_id {
            return Err(EngineError("that question belongs to another task".into()));
        }
        let (_, folder) = self.thread_of(task_id)?;
        let conn = self.server(&folder)?;
        lock(&self.book).touch(task_id);
        conn.respond(&request, json!({"decision": decision}))
            .map_err(|e| EngineError(e.to_string()))
    }

    fn close_idle(&mut self) {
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
        self.servers.retain(|folder, _| used.contains(folder));
    }

    fn stop(&mut self, task_id: &str) -> Result<(), EngineError> {
        let Ok((thread, folder)) = self.thread_of(task_id) else {
            return Ok(());
        };
        let Some(turn) = lock(&self.book).turns.get(task_id).cloned() else {
            return Ok(());
        };
        let conn = self.server(&folder)?;
        conn.request(
            "turn/interrupt",
            json!({"threadId": thread, "turnId": turn}),
        )
        .map(|_| ())
        .map_err(EngineError)
    }
}

fn on_incoming(book: &Mutex<Book>, events: &Sender<EngineEvent>, folder: &str, i: Incoming) {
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
            match method.as_str() {
                "turn/started" => {
                    if let Some(id) = params.pointer("/turn/id").and_then(Value::as_str) {
                        lock(book).turns.insert(task_id, id.to_string());
                    }
                }
                "item/completed" => {
                    if let Some(e) =
                        describe_item(&task_id, params.get("item").unwrap_or(&Value::Null))
                    {
                        send(e);
                    }
                }
                "turn/completed" => {
                    {
                        let mut b = lock(book);
                        b.turns.remove(&task_id);
                        b.touch(&task_id);
                    }
                    let status = params
                        .pointer("/turn/status")
                        .and_then(Value::as_str)
                        .unwrap_or("completed");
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
                        send(EngineEvent::Did {
                            task_id,
                            text: format!("Error: {msg}"),
                        });
                    }
                }
                "serverRequest/resolved" => {
                    let id = params.get("requestId").cloned().unwrap_or(Value::Null);
                    let mut b = lock(book);
                    let settled: Vec<String> = b
                        .asks
                        .iter()
                        .filter(|(_, (t, r))| *t == task_id && *r == id)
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
                "item/commandExecution/requestApproval" => {
                    let cmd = params
                        .get("command")
                        .and_then(Value::as_str)
                        .unwrap_or("a command");
                    let mut detail = format!("$ {cmd}");
                    if let Some(cwd) = params.get("cwd").and_then(Value::as_str) {
                        detail.push_str(&format!("\nin {cwd}"));
                    }
                    if let Some(r) = params.get("reason").and_then(Value::as_str) {
                        detail.push_str(&format!("\n{r}"));
                    }
                    ("Run this command?".to_string(), detail)
                }
                "item/fileChange/requestApproval" => {
                    let mut detail = String::new();
                    if let Some(r) = params.get("reason").and_then(Value::as_str) {
                        detail.push_str(r);
                    }
                    if let Some(root) = params.get("grantRoot").and_then(Value::as_str) {
                        if !detail.is_empty() {
                            detail.push('\n');
                        }
                        detail.push_str(&format!("Files under {root}"));
                    }
                    if detail.is_empty() {
                        detail = format!("Files in {folder}");
                    }
                    ("Change these files?".to_string(), detail)
                }
                _ => return, // Unknown server requests are left unanswered by design: hoocode times them out.
            };
            let ask_id = {
                let mut b = lock(book);
                b.next_ask += 1;
                let ask_id = format!("ask{}", b.next_ask);
                b.asks.insert(ask_id.clone(), (task_id.clone(), id));
                ask_id
            };
            send(EngineEvent::Asks {
                task_id,
                ask: Ask {
                    id: ask_id,
                    kind: AskKind::Approval,
                    question,
                    detail,
                    options: approval_options(),
                },
            });
        }
        Incoming::Closed => {
            // Every task in this folder lost its worker.
            let tasks: Vec<String> = lock(book)
                .threads
                .iter()
                .filter(|(_, (_, f))| f == folder)
                .map(|(t, _)| t.clone())
                .collect();
            for task_id in tasks {
                if lock(book).turns.remove(&task_id).is_some() {
                    send(EngineEvent::Finished {
                        task_id,
                        result: Err("hoocode stopped".into()),
                    });
                }
            }
        }
    }
}

/// A finished item as one line for the task's thread.
fn describe_item(task_id: &str, item: &Value) -> Option<EngineEvent> {
    let task_id = task_id.to_string();
    match item.get("type").and_then(Value::as_str)? {
        "agentMessage" => {
            let text = item.get("text").and_then(Value::as_str)?.trim();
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
            let text = match names.len() {
                0 => "Changed files".to_string(),
                1 => format!("Changed {}", names[0]),
                n => format!("Changed {n} files: {}", names.join(", ")),
            };
            Some(EngineEvent::Did { task_id, text })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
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

        server.send(json!({"jsonrpc":"2.0","id":7,"method":"item/fileChange/requestApproval",
            "params":{"threadId":"th1","turnId":"u1","itemId":"i2","startedAtMs":1,"reason":"Write seed-kits.md"}}));
        let EngineEvent::Asks { task_id, ask } = events.recv().unwrap() else {
            panic!("expected an ask")
        };
        assert_eq!(task_id, "t1");
        assert_eq!(ask.question, "Change these files?");
        assert_eq!(ask.detail, "Write seed-kits.md");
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
                result: Err("hoocode stopped".into())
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
        };
        let sender = thread::spawn(move || eng.send(brief));
        let mut s = servers.recv_timeout(Duration::from_secs(5)).unwrap();
        let init = s.next();
        s.send(json!({"jsonrpc":"2.0","id":init["id"],"result":{}}));
        assert_eq!(s.next()["method"], "initialized");
        let resume = s.next();
        assert_eq!(resume["method"], "thread/resume");
        s.send(json!({"jsonrpc":"2.0","id":resume["id"],"error":{"code":-32600,"message":"no such thread"}}));
        let start = s.next();
        assert_eq!(start["method"], "thread/start");
        let said = start["params"]["developerInstructions"].as_str().unwrap();
        assert!(
            said.contains("coordinator") && said.contains("<task title="),
            "{said}"
        );
        s.send(json!({"jsonrpc":"2.0","id":start["id"],"result":{"thread":{"id":"th2"}}}));
        let turn = s.next();
        assert_eq!(turn["method"], "turn/start");
        s.send(json!({"jsonrpc":"2.0","id":turn["id"],"result":{"turn":{"id":"u1"}}}));
        sender.join().unwrap().unwrap();
        assert_eq!(
            events.recv().unwrap(),
            EngineEvent::Did {
                task_id: "channel:c1".into(),
                text: REOPEN_FAILED.into()
            }
        );
        let EngineEvent::Started { session, .. } = events.recv().unwrap() else {
            panic!("expected Started")
        };
        assert_eq!(session.thread, "th2");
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
            d(
                json!({"type":"commandExecution","command":"cargo test","status":"failed","exitCode":101})
            ),
            Some(EngineEvent::Did {
                task_id: "t".into(),
                text: "Ran cargo test (exit 101)".into()
            })
        );
        assert_eq!(d(json!({"type":"reasoning"})), None);
        assert_eq!(d(json!({"type":"agentMessage","text":"  "})), None);
    }
}

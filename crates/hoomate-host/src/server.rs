//! The host's threads: the listener, one reader and one writer per client, the core thread
//! that owns the [`Host`], and one engine thread per folder.

use std::collections::HashMap;
use std::io::{self, BufReader};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use hoomate_core::words::VERSION_WORDS;
use hoomate_engine::{Engine, EngineEvent};
use hoomate_protocol::{ClientMessage, HostMessage, ModelChoice, PROTOCOL_VERSION, frame};

use crate::coordinator::{EngineCmd, Host};

/// What the core thread handles, one at a time.
pub enum Input {
    /// A paired client: the core sends it the welcome and every change after.
    Join {
        client: String,
        out: Sender<HostMessage>,
    },
    /// A request, and where its answer goes (a refusal, or what it asked to read).
    Client(ClientMessage, Option<Sender<HostMessage>>),
    /// hoocode's models, from the engine thread.
    /// The models hoocode offers, and the hoocode version it reported.
    Models(Vec<ModelChoice>, String),
    /// A client opened a document: the answer goes to that client only.
    OpenDocument {
        channel_id: String,
        path: String,
        out: Sender<HostMessage>,
    },
    PageFile {
        request: u64,
        channel_id: String,
        page: String,
        file: String,
        part: Option<u64>,
        out: Sender<HostMessage>,
    },
    Engine(EngineEvent),
    EngineFailed {
        task_id: String,
        error: String,
        /// The ask a failed Answer/AnswerText concerned, if any: only that ask may
        /// have become unanswerable (internal to the host, never on the wire).
        ask_id: Option<String>,
    },
    /// Ends the core thread (tests, and Ctrl-C in the CLI).
    Quit,
}

/// How the host is reached.
pub struct Listen {
    /// `ip:port`; port 0 picks one.
    pub addr: String,
    /// The pairing secret clients must send.
    pub token: String,
    /// The workstation's name, sent in the welcome.
    pub name: String,
}

/// Makes the engine of one folder. All of them report into the same [`Workers::events`].
pub type MakeEngine = Box<dyn FnMut() -> Box<dyn Engine> + Send>;

/// The worker side: the engines, the commands the [`Host`] sends them, and the events they
/// report.
pub struct Workers {
    pub engine: MakeEngine,
    pub cmds: Receiver<EngineCmd>,
    pub events: Receiver<EngineEvent>,
}

/// Runs the host until the listener fails. `ready` gets the bound address.
pub fn run(
    host: Host,
    listen: Listen,
    workers: Workers,
    ready: impl FnOnce(SocketAddr),
) -> io::Result<()> {
    let Listen {
        addr: listen,
        token,
        name,
    } = listen;
    let Workers {
        engine,
        cmds: engine_rx,
        events,
    } = workers;
    let listener = TcpListener::bind(&listen)
        .map_err(|e| io::Error::new(e.kind(), format!("could not listen on {listen}: {e}")))?;
    ready(listener.local_addr()?);
    let (tx, rx) = mpsc::channel::<Input>();
    spawn_engine(engine, engine_rx, tx.clone())?;
    pump_events(events, tx.clone())?;
    let core = thread::Builder::new()
        .name("hoomate-core".into())
        .spawn(move || core(host, rx, name))?;
    for stream in listener.incoming() {
        if core.is_finished() {
            break;
        }
        match stream {
            Ok(s) => {
                let (tx, token) = (tx.clone(), token.clone());
                let _ = thread::Builder::new()
                    .name("hoomate-conn".into())
                    .spawn(move || {
                        let peer = s.peer_addr().map(|a| a.to_string()).unwrap_or_default();
                        if let Err(e) = serve(s, &token, &tx) {
                            log(&format!("{peer}: {e}"));
                        }
                    });
            }
            Err(e) => log(&format!("accept: {e}")),
        }
    }
    Ok(())
}

pub fn log(line: &str) {
    eprintln!("hoomate host: {line}");
}

/// How often the core looks at the clock: schedules that are due, chats to archive.
const TICK: Duration = Duration::from_secs(20);

/// How often an engine thread looks for idle sessions to close when no command comes.
const IDLE_CHECK: Duration = Duration::from_secs(60);

/// Hands each engine command to the thread of its folder. Engine calls block: hoocode can take a
/// minute to start in a folder, or wait there for a permission that macOS asks for. A thread per
/// folder keeps that wait to the tasks of that folder, and one task's commands stay in order.
fn spawn_engine(
    mut make: MakeEngine,
    cmds: Receiver<EngineCmd>,
    out: Sender<Input>,
) -> io::Result<()> {
    thread::Builder::new()
        .name("hoomate-engines".into())
        .spawn(move || {
            let mut lanes: HashMap<String, Sender<EngineCmd>> = HashMap::new();
            // The folder that holds each conversation's session.
            let mut folders: HashMap<String, String> = HashMap::new();
            let mut idle = None;
            for cmd in cmds {
                let folder = match &cmd {
                    EngineCmd::IdleAfter(d) => {
                        idle = Some(*d);
                        lanes.retain(|_, l| l.send(EngineCmd::IdleAfter(*d)).is_ok());
                        continue;
                    }
                    EngineCmd::ListModels { folder } => folder.clone(),
                    EngineCmd::Turn(brief) => folders
                        .entry(brief.task_id.clone())
                        .or_insert_with(|| brief.folder.clone())
                        .clone(),
                    // Its next session may be in another folder.
                    EngineCmd::Forget { task_id } => folders.remove(task_id).unwrap_or_default(),
                    EngineCmd::Answer { task_id, .. }
                    | EngineCmd::AnswerText { task_id, .. }
                    | EngineCmd::ToolResult { task_id, .. }
                    | EngineCmd::Stop { task_id } => {
                        folders.get(task_id).cloned().unwrap_or_default()
                    }
                };
                if !lanes.contains_key(&folder) {
                    let (tx, rx) = mpsc::channel();
                    let mut engine = make();
                    if let Some(d) = idle {
                        engine.set_idle_after(d);
                    }
                    if let Err(e) = spawn_lane(engine, rx, out.clone()) {
                        log(&format!("could not start a thread for {folder}: {e}"));
                    }
                    lanes.insert(folder.clone(), tx);
                }
                if let Some(lane) = lanes.get(&folder) {
                    let _ = lane.send(cmd);
                }
            }
        })
        .map(|_| ())
}

/// One folder's engine thread.
fn spawn_lane(
    mut engine: Box<dyn Engine>,
    cmds: Receiver<EngineCmd>,
    out: Sender<Input>,
) -> io::Result<()> {
    thread::Builder::new()
        .name("hoomate-engine".into())
        .spawn(move || {
            loop {
                let cmd = match cmds.recv_timeout(IDLE_CHECK) {
                    Ok(cmd) => cmd,
                    Err(RecvTimeoutError::Timeout) => {
                        engine.close_idle();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                let (task_id, result, ask_id) = match cmd {
                    EngineCmd::Turn(brief) => {
                        let id = brief.task_id.clone();
                        (id, engine.send(brief), None)
                    }
                    EngineCmd::Forget { task_id } => {
                        engine.forget(&task_id);
                        (task_id, Ok(()), None)
                    }
                    EngineCmd::Answer {
                        task_id,
                        ask_id,
                        option_id,
                    } => {
                        let r = engine.answer(&task_id, &ask_id, &option_id);
                        (task_id, r, Some(ask_id))
                    }
                    EngineCmd::AnswerText {
                        task_id,
                        ask_id,
                        text,
                    } => {
                        let r = engine.answer_text(&task_id, &ask_id, &text);
                        (task_id, r, Some(ask_id))
                    }
                    EngineCmd::ToolResult {
                        task_id,
                        call_id,
                        text,
                        success,
                    } => {
                        let r = engine.tool_result(&task_id, &call_id, &text, success);
                        (task_id, r, None)
                    }
                    EngineCmd::Stop { task_id } => {
                        let r = engine.stop(&task_id);
                        (task_id, r, None)
                    }
                    EngineCmd::IdleAfter(idle) => {
                        engine.set_idle_after(idle);
                        continue;
                    }
                    EngineCmd::ListModels { folder } => {
                        let models = engine.models(&folder);
                        let version = engine.hoocode_version().unwrap_or_default();
                        if out.send(Input::Models(models, version)).is_err() {
                            return;
                        }
                        continue;
                    }
                };
                if let Err(e) = result
                    && out
                        .send(Input::EngineFailed {
                            task_id,
                            error: e.0,
                            ask_id,
                        })
                        .is_err()
                {
                    return;
                }
                engine.close_idle();
            }
        })
        .map(|_| ())
}

/// Forwards engine events into the core's queue.
fn pump_events(events: Receiver<EngineEvent>, out: Sender<Input>) -> io::Result<()> {
    thread::Builder::new()
        .name("hoomate-events".into())
        .spawn(move || {
            for e in events {
                if out.send(Input::Engine(e)).is_err() {
                    return;
                }
            }
        })
        .map(|_| ())
}

fn core(mut host: Host, rx: Receiver<Input>, name: String) {
    let mut clients: Vec<Sender<HostMessage>> = Vec::new();
    if let Err(e) = host.store.save() {
        log(&format!("could not save: {e}"));
    }
    // The model menu in Settings comes from hoocode.
    host.list_models();
    let mut ticked: Option<Instant> = None;
    loop {
        // Before the first request too, so what came due while the host was off runs.
        if ticked.is_none_or(|t| t.elapsed() >= TICK) {
            ticked = Some(Instant::now());
            host.tick();
            flush(&mut host, &mut clients);
        }
        let input = match rx.recv_timeout(TICK) {
            Ok(input) => input,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match input {
            Input::Join { client, out } => {
                // Changes not yet sent go to the others first: the snapshot below already holds
                // them, and sent after it they would read to the new client as a gap.
                flush(&mut host, &mut clients);
                let welcome = HostMessage::Welcome {
                    protocol: PROTOCOL_VERSION,
                    host: name.clone(),
                    rev: host.store.ws.rev,
                    snapshot: host.store.snapshot(),
                };
                if out.send(welcome).is_ok() {
                    log(&format!("{client} joined"));
                    clients.push(out);
                }
            }
            Input::Client(m, reply) => {
                if let (Some(answer), Some(reply)) = (host.client(m), reply) {
                    let _ = reply.send(answer);
                }
            }
            Input::Models(models, version) => {
                host.set_models(models);
                host.set_hoocode_version(&version);
            }
            Input::OpenDocument {
                channel_id,
                path,
                out,
            } => open_document(&host, channel_id, path, out),
            Input::PageFile {
                request,
                channel_id,
                page,
                file,
                part,
                out,
            } => page_file(&host, request, &channel_id, (page, file, part), out),
            Input::Engine(e) => host.engine_event(e),
            Input::EngineFailed {
                task_id,
                error,
                ask_id,
            } => host.engine_failed(&task_id, &error, ask_id.as_deref()),
            Input::Quit => break,
        }
        flush(&mut host, &mut clients);
    }
    let _ = host.store.save();
}

/// Saves and sends the changes made since the last flush, in order.
fn flush(host: &mut Host, clients: &mut Vec<Sender<HostMessage>>) {
    let changes = host.store.drain();
    if changes.is_empty() {
        return;
    }
    if let Err(e) = host.store.save() {
        log(&format!("could not save: {e}"));
    }
    for (rev, change) in changes {
        let m = HostMessage::Changed { rev, change };
        clients.retain(|c| c.send(m.clone()).is_ok());
    }
}

/// Where a document a client names is: a folder, and its path there. `None` when its channel is
/// gone.
fn locate(host: &Host, channel_id: &str, path: &str) -> Option<(String, String)> {
    let ws = &host.store.ws;
    // A task that works in another folder names its files by their full path: they open from
    // that task's folder.
    let in_a_task = || {
        ws.tasks_in(channel_id)
            .filter(|t| !t.folder.is_empty())
            .find_map(|t| {
                let rest = path.strip_prefix(t.folder.trim_end_matches('/'))?;
                let rest = rest.strip_prefix('/')?;
                Some((t.folder.clone(), rest.to_string()))
            })
    };
    // An artefact opens from where it is, also when its channel is gone.
    let artefact = ws
        .artefacts
        .iter()
        .find(|a| {
            a.channel_id == channel_id
                && !a.folder.is_empty()
                && hoomate_core::artefacts::open_path(a) == path
        })
        .map(|a| (a.folder.clone(), a.path.clone()));
    let there = artefact.or_else(|| {
        let c = ws.channel(channel_id)?;
        Some((c.folder.clone(), path.to_string()))
    })?;
    Some(in_a_task().unwrap_or(there))
}

/// Finds the document's folder on the core thread, then reads the file on a short thread of its
/// own, so a slow disk never holds up the core.
fn open_document(host: &Host, channel_id: String, path: String, out: Sender<HostMessage>) {
    let Some((folder, rel)) = locate(host, &channel_id, &path) else {
        let _ = out.send(HostMessage::DocumentRefused {
            channel_id,
            path,
            reason: "that channel is not there any more".into(),
        });
        return;
    };
    let _ = thread::Builder::new()
        .name("hoomate-document".into())
        .spawn(move || {
            use crate::documents::Opened;
            let m = match crate::documents::open(std::path::Path::new(&folder), &rel) {
                Ok(Opened::Text(text)) => HostMessage::Document {
                    channel_id,
                    path,
                    text,
                    picture: String::new(),
                },
                Ok(Opened::Picture(bytes)) => HostMessage::Document {
                    channel_id,
                    path,
                    text: String::new(),
                    picture: hoomate_core::attach::base64_encode(&bytes),
                },
                Err(e) => HostMessage::DocumentRefused {
                    channel_id,
                    path,
                    reason: e.to_string(),
                },
            };
            let _ = out.send(m);
        });
}

/// Reads a file an open page asks for, on a short thread of its own too. Every request gets an
/// answer: the client waits for it.
fn page_file(
    host: &Host,
    request: u64,
    channel_id: &str,
    (page, file, part): (String, String, Option<u64>),
    out: Sender<HostMessage>,
) {
    let there = locate(host, channel_id, &page);
    let refused = out.clone();
    let spawned = thread::Builder::new()
        .name("hoomate-page-file".into())
        .spawn(move || {
            use crate::documents::{page_file, page_file_part};
            let read = there.and_then(|(folder, rel)| {
                let folder = std::path::Path::new(&folder);
                match part {
                    None => page_file(folder, &page, &rel, &file).map(|b| (b, None)),
                    Some(from) => page_file_part(folder, &page, &rel, &file, from)
                        .map(|(b, total)| (b, Some(total))),
                }
                .ok()
            });
            let (data, total) = match read {
                Some((b, total)) => (Some(hoomate_core::attach::base64_encode(&b)), total),
                None => (None, None),
            };
            let _ = out.send(HostMessage::PageFile {
                request,
                data,
                total,
            });
        });
    if spawned.is_err() {
        let _ = refused.send(HostMessage::PageFile {
            request,
            data: None,
            total: None,
        });
    }
}

/// One client connection: hello, then requests in and changes out.
fn serve(stream: TcpStream, token: &str, core: &Sender<Input>) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut writer = stream.try_clone()?;
    let mut reader = frame::Reader::new(BufReader::new(stream.try_clone()?));

    let hello: Option<ClientMessage> = reader.read()?;
    let client = match hello {
        Some(ClientMessage::Hello {
            protocol,
            token: given,
            client,
        }) => {
            if !crate::token::matches(&given, token) {
                frame::write(
                    &mut writer,
                    &HostMessage::Refused {
                        reason: "the pairing code is wrong; pair this device again".into(),
                    },
                )?;
                return Err(io::Error::other(format!("{client}: wrong token")));
            }
            if protocol != PROTOCOL_VERSION {
                frame::write(
                    &mut writer,
                    &HostMessage::Refused {
                        reason: VERSION_WORDS.into(),
                    },
                )?;
                return Err(io::Error::other(format!("{client}: protocol {protocol}")));
            }
            client
        }
        _ => return Err(io::Error::other("did not say hello")),
    };

    // The writer thread: the welcome, then changes, as the core sends them.
    let (out_tx, out_rx) = mpsc::channel::<HostMessage>();
    let (pong_tx, w_stream) = (out_tx.clone(), stream.try_clone()?);
    thread::Builder::new()
        .name("hoomate-conn-write".into())
        .spawn(move || {
            for m in out_rx {
                if frame::write(&mut writer, &m).is_err() {
                    break;
                }
            }
            let _ = w_stream.shutdown(std::net::Shutdown::Both);
        })?;
    core.send(Input::Join {
        client: client.clone(),
        out: out_tx,
    })
    .map_err(|_| io::Error::other("the host is stopping"))?;

    // Clients ping every 15 s; 45 s of silence is a dead connection.
    stream.set_read_timeout(Some(Duration::from_secs(45)))?;
    loop {
        match reader.read::<ClientMessage>() {
            Ok(Some(ClientMessage::Ping)) => {
                let _ = pong_tx.send(HostMessage::Pong);
            }
            Ok(Some(ClientMessage::Hello { .. })) => {}
            Ok(Some(ClientMessage::OpenDocument { channel_id, path })) => {
                let input = Input::OpenDocument {
                    channel_id,
                    path,
                    out: pong_tx.clone(),
                };
                if core.send(input).is_err() {
                    break;
                }
            }
            Ok(Some(ClientMessage::ReadPageFile {
                request,
                channel_id,
                page,
                file,
                part,
            })) => {
                let input = Input::PageFile {
                    request,
                    channel_id,
                    page,
                    file,
                    part,
                    out: pong_tx.clone(),
                };
                if core.send(input).is_err() {
                    break;
                }
            }
            Ok(Some(m)) => {
                if core.send(Input::Client(m, Some(pong_tx.clone()))).is_err() {
                    break;
                }
            }
            Ok(None) => break,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::BrokenPipe
                ) =>
            {
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                log(&format!("{client}: skipped a bad message: {e}"));
            }
            Err(e) => {
                let _ = stream.shutdown(std::net::Shutdown::Both);
                return Err(e);
            }
        }
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoomate_engine::{EngineError, TaskBrief};

    /// An engine whose folder "slow" takes a while to start.
    struct Slow(Sender<EngineEvent>);

    impl Engine for Slow {
        fn send(&mut self, b: TaskBrief) -> Result<(), EngineError> {
            if b.folder == "slow" {
                thread::sleep(Duration::from_millis(600));
            }
            let _ = self.0.send(EngineEvent::Said {
                task_id: b.task_id,
                text: b.prompt,
            });
            Ok(())
        }
        fn answer(&mut self, _: &str, _: &str, _: &str) -> Result<(), EngineError> {
            Ok(())
        }
        fn tool_result(&mut self, _: &str, _: &str, _: &str, _: bool) -> Result<(), EngineError> {
            Ok(())
        }
        fn stop(&mut self, _: &str) -> Result<(), EngineError> {
            Ok(())
        }
        fn forget(&mut self, _: &str) {}
    }

    #[test]
    fn a_slow_folder_holds_nobody_else() {
        let (cmds, rx) = mpsc::channel();
        let (events, heard) = mpsc::channel();
        let (out, _core) = mpsc::channel();
        let make = Box::new(move || Box::new(Slow(events.clone())) as Box<dyn Engine>);
        spawn_engine(make, rx, out).unwrap();
        for (task, folder, prompt) in [
            ("a", "slow", "a1"),
            ("a", "slow", "a2"),
            ("b", "fast", "b1"),
        ] {
            let brief = TaskBrief {
                task_id: task.into(),
                folder: folder.into(),
                prompt: prompt.into(),
                ..Default::default()
            };
            cmds.send(EngineCmd::Turn(brief)).unwrap();
        }
        let said: Vec<String> = heard
            .iter()
            .take(3)
            .map(|e| match e {
                EngineEvent::Said { text, .. } => text,
                other => panic!("{other:?}"),
            })
            .collect();
        // The other folder goes first, and one task's turns stay in order.
        assert_eq!(said, ["b1", "a1", "a2"]);
    }
}

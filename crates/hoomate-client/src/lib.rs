//! A connection to `hoomate host`, used by the desktop app, the iOS app (through `hoomate-ffi`)
//! and the `hoomate` command line.
//!
//! [`Client::start`] connects in a background thread, says hello with the pairing token, keeps
//! the [`Workspace`] current from the host's changes, and reconnects (1 s, doubling to 15 s) when
//! the connection drops or a change is missed. The listener is called on that thread for every
//! [`Event`]; it should only note the event and wake its UI.

mod pair;

use std::collections::HashMap;
use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use hoomate_core::{Workspace, words::VERSION_WORDS};
use hoomate_protocol::{ClientMessage, HostMessage, PROTOCOL_VERSION, frame};

pub use pair::{PairError, Pairing};

/// How long a silent connection is kept: the client pings every [`PING_EVERY`], so a host that
/// answers nothing for this long has gone (the laptop slept, the network changed).
const SILENCE: Duration = Duration::from_secs(45);
const PING_EVERY: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// How long a page waits for one of its files. An older host never answers.
const PAGE_FILE_WAIT: Duration = Duration::from_secs(15);

/// What the apps say when the host cannot be reached, whatever the network error was: one plain
/// sentence the person can act on. The system's own words ("os error 61") stay out of it.
const CANT_REACH: &str =
    "Can't reach your laptop. Check that hoomate is running and you're on the same network.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Connected {
        host: String,
    },
    /// Lost or never made; the client tries again.
    Offline {
        reason: String,
    },
    /// The host said no (a wrong token, an old protocol). The client stops trying.
    Refused {
        reason: String,
    },
}

impl Status {
    pub fn is_connected(&self) -> bool {
        matches!(self, Status::Connected { .. })
    }

    /// The connection in words, the same on both apps: "Connected", "Connecting…",
    /// "Offline: …", "Refused: …".
    pub fn line(&self) -> String {
        match self {
            Status::Connected { .. } => "Connected".into(),
            Status::Connecting => "Connecting…".into(),
            Status::Offline { reason } => format!("Offline: {reason}"),
            Status::Refused { reason } => format!("Refused: {reason}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Status(Status),
    /// The workspace changed: redraw.
    Changed,
    /// The host refused one request; the text says why in plain words.
    Refused(String),
    /// A channel's standing instructions (its folder's AGENTS.md), as asked for with
    /// `ReadInstructions` or just saved.
    Instructions {
        channel_id: String,
        path: String,
        text: String,
    },
    /// The text of a document this client opened ([`Client::open_document`]).
    Document {
        channel_id: String,
        path: String,
        text: String,
        /// A picture's bytes; empty for text.
        picture: Vec<u8>,
    },
    /// A document this client opened could not be read; the reason is in plain words.
    DocumentRefused {
        channel_id: String,
        path: String,
        reason: String,
    },
}

pub type Listener = Box<dyn Fn(Event) + Send + Sync>;

#[derive(Debug)]
pub enum SendError {
    /// Not connected right now; nothing was sent.
    Offline,
    Io(io::Error),
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendError::Offline => f.write_str(CANT_REACH),
            SendError::Io(e) => f.write_str(&plain_error(e)),
        }
    }
}

impl std::error::Error for SendError {}

struct Shared {
    pairing: Pairing,
    client_name: String,
    listener: Listener,
    workspace: Mutex<Workspace>,
    status: Mutex<Status>,
    writer: Mutex<Option<TcpStream>>,
    /// Who waits for a page's file, by the request's number. Emptied when the connection ends.
    page_files: Mutex<HashMap<u64, mpsc::Sender<Option<Vec<u8>>>>>,
    requests: AtomicU64,
    stopped: AtomicBool,
}

/// A running connection. Cheap to clone; [`Client::stop`] ends it for every clone.
#[derive(Clone)]
pub struct Client {
    shared: Arc<Shared>,
}

impl Client {
    /// Starts connecting in the background.
    pub fn start(pairing: Pairing, client_name: impl Into<String>, listener: Listener) -> Client {
        let shared = Arc::new(Shared {
            pairing,
            client_name: client_name.into(),
            listener,
            workspace: Mutex::new(Workspace::default()),
            status: Mutex::new(Status::Connecting),
            writer: Mutex::new(None),
            page_files: Mutex::default(),
            requests: AtomicU64::new(1),
            stopped: AtomicBool::new(false),
        });
        let s = shared.clone();
        let spawned = thread::Builder::new()
            .name("hoomate-client".into())
            .spawn(move || run(s));
        if spawned.is_err() {
            *lock(&shared.status) = Status::Offline {
                reason: "hoomate could not start its connection on this device".into(),
            };
        }
        Client { shared }
    }

    /// A copy of the workspace as it is now.
    pub fn workspace(&self) -> Workspace {
        lock(&self.shared.workspace).clone()
    }

    /// Reads the workspace without copying it.
    pub fn with_workspace<T>(&self, f: impl FnOnce(&Workspace) -> T) -> T {
        f(&lock(&self.shared.workspace))
    }

    pub fn status(&self) -> Status {
        lock(&self.shared.status).clone()
    }

    pub fn pairing(&self) -> &Pairing {
        &self.shared.pairing
    }

    /// Asks the host for a document in a channel's folder. The answer comes to the listener as
    /// [`Event::Document`] or [`Event::DocumentRefused`].
    pub fn open_document(&self, channel_id: &str, path: &str) -> Result<(), SendError> {
        self.send(&ClientMessage::OpenDocument {
            channel_id: channel_id.into(),
            path: path.into(),
        })
    }

    /// A file that an open page names (`page`: the page's path, as it was opened), or `None` when
    /// the page can't have it. Waits for the host: never call it on an app's main thread.
    pub fn page_file(&self, channel_id: &str, page: &str, file: &str) -> Option<Vec<u8>> {
        let request = self.shared.requests.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        lock(&self.shared.page_files).insert(request, tx);
        let sent = self.send(&ClientMessage::ReadPageFile {
            request,
            channel_id: channel_id.into(),
            page: page.into(),
            file: file.into(),
        });
        let answer = match sent {
            Ok(()) => rx.recv_timeout(PAGE_FILE_WAIT).ok().flatten(),
            Err(_) => None,
        };
        lock(&self.shared.page_files).remove(&request);
        answer
    }

    /// Sends one request. Fails at once when offline: the apps keep the text in the box.
    pub fn send(&self, message: &ClientMessage) -> Result<(), SendError> {
        let mut w = lock(&self.shared.writer);
        let Some(stream) = w.as_mut() else {
            return Err(SendError::Offline);
        };
        if let Err(e) = frame::write(stream, message) {
            // The reader thread notices the shut socket and reconnects.
            let _ = stream.shutdown(std::net::Shutdown::Both);
            *w = None;
            return Err(SendError::Io(e));
        }
        Ok(())
    }

    /// Ends the connection for good.
    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        if let Some(s) = lock(&self.shared.writer).take() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn set_status(s: &Shared, status: Status) {
    let changed = {
        let mut cur = lock(&s.status);
        let changed = *cur != status;
        *cur = status.clone();
        changed
    };
    if changed {
        (s.listener)(Event::Status(status));
    }
}

fn run(s: Arc<Shared>) {
    let mut backoff = Duration::from_secs(1);
    let mut resync = false;
    while !s.stopped.load(Ordering::SeqCst) {
        if !resync {
            set_status(&s, Status::Connecting);
        }
        resync = false;
        let started = Instant::now();
        let ended = session(&s);
        // Nobody answers what was asked on the old connection.
        lock(&s.page_files).clear();
        match ended {
            Ok(Ended::Refused(reason)) => {
                set_status(&s, Status::Refused { reason });
                return;
            }
            Ok(Ended::Resync) => {
                *lock(&s.writer) = None;
                // A gap right after a fresh snapshot means the host is in trouble: wait then.
                if started.elapsed() < Duration::from_secs(2) {
                    sleep_unless_stopped(&s, backoff);
                    backoff = (backoff * 2).min(Duration::from_secs(15));
                } else {
                    backoff = Duration::from_secs(1);
                }
                resync = true;
                continue;
            }
            Ok(Ended::Closed) => set_status(
                &s,
                Status::Offline {
                    reason: "the host closed the connection".into(),
                },
            ),
            Err(e) => set_status(
                &s,
                Status::Offline {
                    reason: plain_error(&e),
                },
            ),
        }
        *lock(&s.writer) = None;
        if s.stopped.load(Ordering::SeqCst) {
            return;
        }
        // A connection that lived a while starts the wait over.
        if started.elapsed() > Duration::from_secs(30) {
            backoff = Duration::from_secs(1);
        }
        sleep_unless_stopped(&s, backoff);
        backoff = (backoff * 2).min(Duration::from_secs(15));
    }
}

fn sleep_unless_stopped(s: &Shared, d: Duration) {
    let until = Instant::now() + d;
    while Instant::now() < until && !s.stopped.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(100));
    }
}

enum Ended {
    Closed,
    /// A change came out of order: reconnect at once for a fresh snapshot.
    Resync,
    Refused(String),
}

/// A connection error in plain words. Every network failure reads the same (refused, timed out,
/// no route, a name that does not resolve): the person can do the same thing about each.
fn plain_error(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::InvalidData => "the host sent something hoomate can't read".into(),
        _ => CANT_REACH.into(),
    }
}

fn connect(addr: &str) -> io::Result<TcpStream> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, format!("no address for {addr}"));
    for a in addr.to_socket_addrs()? {
        match TcpStream::connect_timeout(&a, CONNECT_TIMEOUT) {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn session(s: &Shared) -> io::Result<Ended> {
    let stream = connect(&s.pairing.addr)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(PING_EVERY))?;
    let mut writer = stream.try_clone()?;
    frame::write(
        &mut writer,
        &ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            token: s.pairing.token.clone(),
            client: s.client_name.clone(),
        },
    )?;
    let mut reader = frame::Reader::new(stream);
    let mut last_heard = Instant::now();
    let mut welcomed = false;
    loop {
        if s.stopped.load(Ordering::SeqCst) {
            return Ok(Ended::Closed);
        }
        let msg = match reader.read::<HostMessage>() {
            Ok(Some(m)) => m,
            Ok(None) => return Ok(Ended::Closed),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                if last_heard.elapsed() > SILENCE {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                // Quiet: ping (the host answers Pong), through the shared writer once welcomed.
                // The shared writer's lock keeps a ping from cutting into a request.
                let mut w = lock(&s.writer);
                if welcomed && let Some(t) = w.as_mut() {
                    frame::write(t, &ClientMessage::Ping)?;
                } else {
                    frame::write(&mut writer, &ClientMessage::Ping)?;
                }
                continue;
            }
            Err(e) => return Err(e),
        };
        last_heard = Instant::now();
        match msg {
            HostMessage::Welcome {
                protocol,
                host,
                rev,
                snapshot,
            } => {
                if protocol != PROTOCOL_VERSION {
                    return Ok(Ended::Refused(VERSION_WORDS.into()));
                }
                *lock(&s.workspace) = Workspace::from_snapshot(rev, snapshot);
                *lock(&s.writer) = Some(writer.try_clone()?);
                welcomed = true;
                set_status(s, Status::Connected { host });
                (s.listener)(Event::Changed);
            }
            HostMessage::Changed { rev, change } => {
                let applied = lock(&s.workspace).apply(rev, change);
                if applied.is_err() {
                    // A missed change: start over at once with a fresh snapshot. The apps keep
                    // showing what they have meanwhile, and never read as offline for it.
                    return Ok(Ended::Resync);
                }
                (s.listener)(Event::Changed);
            }
            HostMessage::Refused { reason } => {
                if !welcomed {
                    return Ok(Ended::Refused(reason));
                }
                (s.listener)(Event::Refused(reason));
            }
            HostMessage::Instructions {
                channel_id,
                path,
                text,
            } => (s.listener)(Event::Instructions {
                channel_id,
                path,
                text,
            }),
            HostMessage::Document {
                channel_id,
                path,
                text,
                picture,
            } => (s.listener)(Event::Document {
                channel_id,
                path,
                text,
                // A picture that does not decode shows as an empty document, not a crash.
                picture: hoomate_core::attach::base64_decode(&picture).unwrap_or_default(),
            }),
            HostMessage::DocumentRefused {
                channel_id,
                path,
                reason,
            } => (s.listener)(Event::DocumentRefused {
                channel_id,
                path,
                reason,
            }),
            HostMessage::PageFile { request, data } => {
                if let Some(waits) = lock(&s.page_files).remove(&request) {
                    let _ = waits.send(data.and_then(|d| hoomate_core::attach::base64_decode(&d)));
                }
            }
            HostMessage::Pong => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// The error kinds a dead or unreachable laptop produces, with the system's own words.
    fn network_error(kind: io::ErrorKind) -> io::Error {
        io::Error::new(kind, "Connection refused (os error 61)")
    }

    #[test]
    fn every_network_failure_reads_as_the_same_plain_sentence() {
        use io::ErrorKind::*;
        for kind in [
            ConnectionRefused,
            TimedOut,
            WouldBlock,
            NotFound,
            HostUnreachable,
            NetworkUnreachable,
            ConnectionReset,
            BrokenPipe,
            Other,
        ] {
            let words = plain_error(&network_error(kind));
            assert_eq!(words, CANT_REACH, "{kind:?}");
            assert!(!words.contains("os error"), "{kind:?}: {words}");
        }
        assert!(CANT_REACH.starts_with("Can't reach your laptop."));
    }

    #[test]
    fn unreadable_data_says_so_without_the_parser_detail() {
        let e = io::Error::new(
            io::ErrorKind::InvalidData,
            "expected value at line 1 column 3",
        );
        assert_eq!(
            plain_error(&e),
            "the host sent something hoomate can't read"
        );
    }

    #[test]
    fn send_errors_read_in_plain_words() {
        assert_eq!(SendError::Offline.to_string(), CANT_REACH);
        let wrapped = SendError::Io(network_error(io::ErrorKind::BrokenPipe));
        assert_eq!(wrapped.to_string(), CANT_REACH);
    }

    #[test]
    fn offline_line_carries_the_sentence() {
        let status = Status::Offline {
            reason: plain_error(&network_error(io::ErrorKind::ConnectionRefused)),
        };
        assert_eq!(status.line(), format!("Offline: {CANT_REACH}"));
    }

    /// Waits for the client to settle on a status that is not Connecting.
    fn settled(rx: &mpsc::Receiver<Status>) -> Status {
        loop {
            match rx.recv_timeout(Duration::from_secs(10)).expect("a status") {
                Status::Connecting => continue,
                other => return other,
            }
        }
    }

    fn start(addr: String) -> (Client, mpsc::Receiver<Status>) {
        let (tx, rx) = mpsc::channel();
        let listener: Listener = Box::new(move |e| {
            if let Event::Status(s) = e {
                let _ = tx.send(s);
            }
        });
        let pairing = Pairing {
            addr,
            token: "test".into(),
        };
        (Client::start(pairing, "test", listener), rx)
    }

    #[test]
    fn a_host_that_is_not_running_reads_offline_in_plain_words() {
        // A port nothing listens on: bind, note it, drop the listener.
        let addr = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let (client, rx) = start(addr.to_string());
        let status = settled(&rx);
        client.stop();
        assert_eq!(
            status,
            Status::Offline {
                reason: CANT_REACH.into()
            }
        );
    }

    /// A fake host on loopback: reads the client's hello, then answers with `reply`.
    fn fake_host(reply: HostMessage) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = frame::Reader::new(stream.try_clone().unwrap());
            let _hello: Option<ClientMessage> = reader.read().unwrap();
            frame::write(&mut stream, &reply).unwrap();
        });
        addr
    }

    #[test]
    fn a_wrong_token_stops_the_client_with_the_hosts_words() {
        let reason = "the pairing code is wrong; pair this device again";
        let addr = fake_host(HostMessage::Refused {
            reason: reason.into(),
        });
        let (client, rx) = start(addr);
        let status = settled(&rx);
        client.stop();
        assert_eq!(
            status,
            Status::Refused {
                reason: reason.into()
            }
        );
    }

    #[test]
    fn a_different_protocol_version_stops_the_client_in_plain_words() {
        let addr = fake_host(HostMessage::Welcome {
            protocol: PROTOCOL_VERSION + 1,
            host: "mac".into(),
            rev: 0,
            snapshot: Default::default(),
        });
        let (client, rx) = start(addr);
        let status = settled(&rx);
        client.stop();
        assert_eq!(
            status,
            Status::Refused {
                reason: VERSION_WORDS.into()
            }
        );
    }
}

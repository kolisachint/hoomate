//! The hoomate client and the shared pages, exported to Swift and Kotlin through UniFFI
//! (proc-macro mode).
//!
//! The iPhone app (`ios/`) links `HoomateCore.xcframework` built from this crate and imports the
//! Swift module `HoomateCore` generated into `ios/Generated/` (`scripts/build-ios-core.sh`). The
//! connection, the workspace and what each page says are the same code the desktop app runs
//! (`hoomate-client`, `hoomate-core`); Swift only draws.
//!
//! - `views`: the core's page types, carried as they are.
//! - `pages`: the reads, one call a page.
//! - `acts`: what the person does: write, answer, schedule, the menus, and Undo.
//! - `settings`: the Settings pages.
//! - `reader` (Android): a Markdown document as a page for the web view.
//!
//! The Android app (`android/`) loads the same crate as `libhoomate_ffi.so`, with its Kotlin
//! bindings in the package `dev.hoomate.core` (`scripts/build-android-core.sh`).
//!
//! Every call is cheap and returns plain records: the app reads again when its listener hears
//! `on_changed`. The listener is called on the client's own thread, so Swift hops to the main
//! actor itself.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hoomate_client::{Client, Event, Pairing, Status};
use hoomate_core::ask::Opened;
use hoomate_core::nav::ComingChannel;
use hoomate_core::when::Zone;
use hoomate_core::{Workspace, document, health, needs, web_page, words};
use hoomate_protocol::ClientMessage;

mod acts;
mod pages;
#[cfg(any(target_os = "android", test))]
mod reader;
mod settings;
mod views;
pub use acts::{BoxTime, FileToSend, QuickTime, Said, WhoDecides};
pub use pages::{ArtefactInfo, ChannelInfo, HomePage, NowPage, PlaceChoice};
pub use settings::*;

// Inkuno's core, linked into this library for Inkuno's Swift package (the document viewer), which
// calls it through its own bindings. Nothing here uses it, so name it to keep it linked.
#[cfg(not(target_os = "android"))]
use inkuno_ffi as _;

uniffi::setup_scaffolding!();

/// Why a call failed, in words the app can show as is.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum HoomateError {
    /// The pairing line could not be read.
    Pairing { reason: String },
    /// Not connected, or the request could not be sent; nothing happened on the host.
    Send { reason: String },
    /// The request breaks a rule (an empty name, a group with channels); nothing was sent.
    Refused { reason: String },
}

impl std::fmt::Display for HoomateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HoomateError::Pairing { reason }
            | HoomateError::Send { reason }
            | HoomateError::Refused { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for HoomateError {}

/// The connection's state.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ConnState {
    Connecting,
    Connected {
        host: String,
    },
    /// Lost or never made; the client keeps trying.
    Offline {
        reason: String,
    },
    /// The host said no (a wrong token); the client stopped. Pair again.
    Refused {
        reason: String,
    },
}

impl From<Status> for ConnState {
    fn from(s: Status) -> Self {
        match s {
            Status::Connecting => ConnState::Connecting,
            Status::Connected { host } => ConnState::Connected { host },
            Status::Offline { reason } => ConnState::Offline { reason },
            Status::Refused { reason } => ConnState::Refused { reason },
        }
    }
}

/// What the app hears from the client. Called on a background thread.
#[uniffi::export(callback_interface)]
pub trait ClientListener: Send + Sync {
    fn on_state(&self, state: ConnState);
    /// The workspace changed: read again and redraw.
    fn on_changed(&self);
    /// The host refused one request; the text says why.
    fn on_refused(&self, reason: String);
    /// A channel's standing instructions (its folder's AGENTS.md), as read or just saved.
    fn on_instructions(&self, channel_id: String, path: String, text: String);
    /// The text of a document this app opened with `open_document`; for a picture, its bytes
    /// (PNG, JPEG, GIF or WebP) and the text is empty.
    fn on_document(&self, channel_id: String, path: String, text: String, picture: Vec<u8>);
    /// A document this app opened could not be read; the reason is in plain words.
    fn on_document_refused(&self, channel_id: String, path: String, reason: String);
}

/// The connection to one host, and everything the pages read from it.
#[derive(uniffi::Object)]
pub struct HoomateClient {
    client: Client,
    /// The phone's own time zone, for days and times.
    zone: Zone,
    kept: Mutex<Kept>,
}

/// What the client remembers for the app between calls.
#[derive(Default)]
struct Kept {
    /// What takes back the requests made last, by their number.
    undo: Vec<(u64, ClientMessage)>,
    undo_count: u64,
    /// A new channel that was asked for.
    coming: Option<ComingChannel>,
    /// What was opened, the newest first.
    recent: Vec<Opened>,
}

/// One line on how a part of hoomate is.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HealthRow {
    pub name: String,
    pub line: String,
}

/// One thing the phone or the laptop has to allow, for Settings › Permissions.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NeedRow {
    pub id: String,
    pub name: String,
    pub words: String,
    /// "Allowed", "Not allowed yet", "Off".
    pub stands: String,
    pub allowed: bool,
    /// The phone's own settings change it: only for what the phone itself uses.
    pub in_settings: bool,
}

/// Checks a pairing line and gives it back clean, to store.
#[uniffi::export]
pub fn check_pairing(line: String) -> Result<String, HoomateError> {
    match Pairing::parse(&line) {
        Ok(p) => Ok(p.to_line()),
        Err(e) => Err(HoomateError::Pairing {
            reason: e.to_string(),
        }),
    }
}

/// The connection in words: "Connected", "Connecting…", "Offline: …", "Refused: …".
#[uniffi::export]
pub fn conn_line(state: ConnState) -> String {
    let status = match state {
        ConnState::Connecting => Status::Connecting,
        ConnState::Connected { host } => Status::Connected { host },
        ConnState::Offline { reason } => Status::Offline { reason },
        ConnState::Refused { reason } => Status::Refused { reason },
    };
    status.line()
}

/// Why words with a file and a time don't go out.
#[uniffi::export]
pub fn files_cant_wait() -> String {
    words::FILES_CANT_WAIT.into()
}

/// What the pages say while the host is away.
#[uniffi::export]
pub fn offline_line() -> String {
    words::OFFLINE.into()
}

/// The file's name.
#[uniffi::export]
pub fn document_name(path: String) -> String {
    document::file_name(&path)
}

/// Markdown, or a table: Inkuno's reader draws `document_text_to_show`.
#[uniffi::export]
pub fn document_reads_as_page(path: String) -> bool {
    document::reads_as_page(&path)
}

/// An HTML page: a web view draws it.
#[uniffi::export]
pub fn document_is_html(path: String) -> bool {
    document::is_html(&path)
}

/// The file that the document at `page` links to as `link`.
#[uniffi::export]
pub fn document_linked(page: String, link: String) -> String {
    document::linked(&page, &link)
}

/// A video: it plays from the phone's own copy ([`HoomateClient::artefact_file`]).
#[uniffi::export]
pub fn document_is_video(path: String) -> bool {
    hoomate_core::artefacts::FileKind::of(&path) == hoomate_core::artefacts::FileKind::Video
}

/// A drawing: a web view draws it from its file.
#[uniffi::export]
pub fn document_is_svg(path: String) -> bool {
    document::is_svg(&path)
}

/// Whether the bottom bar has made room, and where the finger last turned round.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct BarState {
    pub away: bool,
    pub from: f64,
}

/// The bar after the words moved to `at`, of `length` that scroll. `room`: how high the bar is.
/// `feed`: read from its end.
#[uniffi::export]
pub fn bar_moved(bar: BarState, at: f64, length: f64, room: f64, feed: bool) -> BarState {
    let hoomate_core::bar::BarState { away, from } = hoomate_core::bar::BarState {
        away: bar.away,
        from: bar.from,
    }
    .moved(at, length, room, feed);
    BarState { away, from }
}

/// The scheme of a page's address in the web view. The app answers it with
/// [`HoomateClient::page_file`].
#[uniffi::export]
pub fn page_scheme() -> String {
    web_page::SCHEME.into()
}

/// The Content-Security-Policy every answer carries.
#[uniffi::export]
pub fn page_policy() -> String {
    web_page::POLICY.into()
}

/// The address of the page opened at `path`.
#[uniffi::export]
pub fn page_url(path: String) -> String {
    web_page::url_of(&path)
}

/// Where a link or a move in a page goes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PageRoute {
    Stay,
    /// A file with a viewer of its own.
    Open {
        path: String,
    },
    /// The outside: ask first.
    Ask,
    Stop,
}

#[uniffi::export]
pub fn page_route(url: String, page: String, tapped: bool) -> PageRoute {
    match web_page::route(&url, &page, tapped) {
        web_page::Route::Stay => PageRoute::Stay,
        web_page::Route::Open(path) => PageRoute::Open { path },
        web_page::Route::Ask => PageRoute::Ask,
        web_page::Route::Stop => PageRoute::Stop,
    }
}

/// An opened page as the web view gets it.
#[uniffi::export]
pub fn page_for_phone(html: String) -> String {
    web_page::for_phone(&html)
}

/// A file for the web view.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PageFile {
    /// Its Content-Type.
    pub kind: String,
    pub data: Vec<u8>,
}

/// The text the reader draws: Markdown as it is, a table as a Markdown table.
#[uniffi::export]
pub fn document_text_to_show(path: String, text: String) -> String {
    document::text_to_show(&path, &text)
}

#[uniffi::export]
impl HoomateClient {
    /// Starts connecting in the background. `client_name` is for the host's log; `zone` is the
    /// phone's time zone ("Asia/Kolkata"). `folder`: where the phone keeps what it saw last and
    /// copies of the artefacts, for when the laptop is away.
    #[uniffi::constructor]
    pub fn new(
        pairing_line: String,
        client_name: String,
        zone: String,
        folder: Option<String>,
        listener: Box<dyn ClientListener>,
    ) -> Result<Arc<Self>, HoomateError> {
        let pairing = Pairing::parse(&pairing_line).map_err(|e| HoomateError::Pairing {
            reason: e.to_string(),
        })?;
        let listener: Arc<dyn ClientListener> = Arc::from(listener);
        let client = Client::start_in(
            pairing,
            client_name,
            folder.as_deref().map(std::path::Path::new),
            Box::new(move |event| match event {
                Event::Status(s) => listener.on_state(s.into()),
                Event::Changed => listener.on_changed(),
                Event::Refused(r) => listener.on_refused(r),
                Event::Instructions {
                    channel_id,
                    path,
                    text,
                } => listener.on_instructions(channel_id, path, text),
                Event::Document {
                    channel_id,
                    path,
                    text,
                    picture,
                } => listener.on_document(channel_id, path, text, picture),
                Event::DocumentRefused {
                    channel_id,
                    path,
                    reason,
                } => listener.on_document_refused(channel_id, path, reason),
            }),
        );
        Ok(Arc::new(HoomateClient {
            client,
            zone: Zone::named(&zone),
            kept: Mutex::default(),
        }))
    }

    pub fn state(&self) -> ConnState {
        self.client.status().into()
    }

    /// Asks the host for a document in a channel's folder (`path` relative to it). The text comes
    /// to the listener's `on_document`, or the reason to `on_document_refused`.
    pub fn open_document(&self, channel_id: String, path: String) -> Result<(), HoomateError> {
        self.client
            .open_document(&channel_id, &path)
            .map_err(|e| HoomateError::Send {
                reason: e.to_string(),
            })
    }

    /// The file at `url` for the page opened as `page`; none when the page can't have it. Waits for
    /// the laptop: call it off the main thread.
    pub fn page_file(&self, channel_id: String, page: String, url: String) -> Option<PageFile> {
        let path = web_page::path_of(&url)?;
        let data = self.client.page_file(&channel_id, &page, &path)?;
        let folder = path.is_empty() || path.ends_with('/');
        if !folder && !document::is_html(&path) {
            let kind = web_page::content_type(&path).into();
            return Some(PageFile { kind, data });
        }
        Some(PageFile {
            kind: web_page::content_type("index.html").into(),
            data: web_page::for_phone(&String::from_utf8_lossy(&data)).into_bytes(),
        })
    }

    /// An artefact as a file of this phone, under its own name, to save, share or play: the newest
    /// from the laptop, or the copy that is here while the laptop is away. Waits for the laptop: call
    /// it off the main thread.
    pub fn artefact_file(&self, artefact_id: String) -> Result<String, HoomateError> {
        self.client
            .artefact_file(&artefact_id)
            .map(|file| file.to_string_lossy().into_owned())
            .map_err(|reason| HoomateError::Refused { reason })
    }

    pub fn host_name(&self) -> String {
        self.client.with_workspace(|ws| {
            ws.workstation
                .as_ref()
                .map(|w| w.name.clone())
                .unwrap_or_default()
        })
    }

    /// The line under the workstation's name: "host 0.2.4, hoocode 1.0.14".
    pub fn workstation_detail(&self) -> String {
        self.client.with_workspace(|ws| {
            ws.workstation
                .as_ref()
                .map(words::workstation_detail)
                .unwrap_or_default()
        })
    }

    /// The host's version and its hoocode's; empty where the host has not said.
    pub fn host_versions(&self) -> HostVersions {
        self.client.with_workspace(|ws| {
            let w = ws.workstation.as_ref();
            HostVersions {
                host: w.map(|w| w.host_version.clone()).unwrap_or_default(),
                hoocode: w.map(|w| w.hoocode_version.clone()).unwrap_or_default(),
            }
        })
    }

    /// How the laptop, hoocode and the agents are, a line each, for Settings.
    pub fn health(&self) -> Vec<HealthRow> {
        self.client.with_workspace(|ws| {
            health::rows(ws, None, now())
                .into_iter()
                .map(|(name, line)| HealthRow {
                    name: name.into(),
                    line,
                })
                .collect()
        })
    }

    /// What the phone itself needs, then what the laptop does. The phone can't allow the laptop's.
    pub fn needs(&self) -> Vec<NeedRow> {
        // Android lets an app reach the local network without asking.
        let local = cfg!(not(target_os = "android")) && self.client.pairing().is_local();
        let reached = self.client.status().is_connected();
        self.client.with_workspace(|ws| {
            needs::phone(ws, local, reached)
                .into_iter()
                .map(|n| NeedRow {
                    id: n.about.key(),
                    name: n.name,
                    words: n.words,
                    stands: n.stands.into(),
                    allowed: n.allowed,
                    in_settings: n.fix.is_some(),
                })
                .collect()
        })
    }

    /// Why no agent can work on the laptop although it answers; none when they can.
    pub fn laptop_trouble(&self) -> Option<String> {
        self.client.with_workspace(health::hoocode_trouble)
    }

    /// Ends the connection for good (before pairing with another host).
    pub fn disconnect(&self) {
        self.client.stop();
    }

    /// Ends the connection and removes all that the phone kept of this laptop.
    pub fn forget_laptop(&self) {
        self.client.forget();
    }
}

impl HoomateClient {
    fn send(&self, message: ClientMessage) -> Result<(), HoomateError> {
        self.client.send(&message).map_err(|e| HoomateError::Send {
            reason: e.to_string(),
        })
    }

    /// Fails with the reason `why` finds, so that the app keeps the words in the box.
    fn allowed(&self, why: impl FnOnce(&Workspace) -> Option<String>) -> Result<(), HoomateError> {
        match self.read(why) {
            Some(reason) => Err(HoomateError::Refused { reason }),
            None => Ok(()),
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read<T>(&self, f: impl FnOnce(&Workspace) -> T) -> T {
        self.client.with_workspace(f)
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoomate_core::reorganise::Node;

    struct Quiet;

    impl ClientListener for Quiet {
        fn on_state(&self, _: ConnState) {}
        fn on_changed(&self) {}
        fn on_refused(&self, _: String) {}
        fn on_instructions(&self, _: String, _: String, _: String) {}
        fn on_document(&self, _: String, _: String, _: String, _: Vec<u8>) {}
        fn on_document_refused(&self, _: String, _: String, _: String) {}
    }

    /// A client whose laptop isn't there: the pages still draw, and say so.
    fn alone() -> Arc<HoomateClient> {
        HoomateClient::new(
            "hoomate://127.0.0.1:9?token=0123456789abcdef0123456789abcdef".into(),
            "test".into(),
            "Asia/Kolkata".into(),
            None,
            Box::new(Quiet),
        )
        .unwrap()
    }

    #[test]
    fn a_phone_with_no_laptop_still_has_its_pages() {
        let c = alone();
        let home = c.home(Some(8));
        assert!(home.turns.is_empty() && home.working.is_empty());
        assert!(!home.greeting.is_empty());
        assert_eq!(c.now_page().running, 0);
        assert!(c.channel("gone".into()).is_none() && c.task_page("gone".into()).is_none());
        assert!(c.chats(false).is_empty());
        assert_eq!(c.waits(), 0);
        c.disconnect();
    }

    #[test]
    fn a_time_in_the_words_is_read_and_taken_out() {
        let c = alone();
        let t = c
            .time_in("Every weekday at 7 check the weather".into())
            .unwrap();
        assert_eq!(t.rest, "Check the weather");
        assert_eq!(c.rule_label(t.rule), t.label);
        assert!(c.time_in("Check the weather".into()).is_none());
        assert!(!c.quick_times().is_empty());
        c.disconnect();
    }

    #[test]
    fn what_can_t_be_done_says_why() {
        let c = alone();
        let why = |e: HoomateError| match e {
            HoomateError::Refused { reason } | HoomateError::Send { reason } => reason,
            HoomateError::Pairing { reason } => reason,
        };
        let e = c.add_group("  ".into(), String::new()).unwrap_err();
        assert_eq!(why(e), "Give it a name first.");
        let e = c.undo(7).unwrap_err();
        assert_eq!(why(e), "It is too late to take that back.");
        let e = c.move_to(Node::Task("t".into()), "x".into()).unwrap_err();
        assert_eq!(why(e), "It can't go there.");
        assert!(c.start_chat("Hi".into(), Vec::new()).is_err());
        c.disconnect();
    }
}

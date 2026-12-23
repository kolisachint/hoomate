//! The hoomate client and the shared sidebar, exported to Swift through UniFFI (proc-macro mode).
//!
//! The iPhone app (`ios/`) links `HoomateCore.xcframework` built from this crate and imports the
//! Swift module `HoomateCore` generated into `ios/Generated/` (`scripts/build-ios-core.sh`). The
//! connection, the workspace and the sidebar rows are the same code the desktop app runs
//! (`hoomate-client`, `hoomate-core`); Swift only draws.
//!
//! Every call is cheap and returns plain records: the app reads again when its listener hears
//! `on_changed`. The listener is called on the client's own thread, so Swift hops to the main
//! actor itself.

use std::sync::Arc;

use hoomate_client::{Client, Event, Pairing, Status};
use hoomate_core::sidebar::{Badge, NodeId, RowKind, SidebarState};
use hoomate_core::{Workspace, feed, files, palette, shown, sidebar, words};
use hoomate_protocol::{
    self as model, AskMode, Author, ClientMessage, OptionStyle, Place, TaskState,
};

mod v2;
pub use v2::*;

mod settings;
pub use settings::*;

// Inkuno's core, linked into this library for Inkuno's Swift package (the document viewer), which
// calls it through its own bindings. Nothing here uses it, so name it to keep it linked.
use inkuno_ffi as _;

uniffi::setup_scaffolding!();

mod organise;
pub use organise::{GroupInfo, MenuEntry, OrganiseAction};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TaskStatus {
    Working,
    NeedsYou,
    Stopped,
    Done,
}

impl From<TaskState> for TaskStatus {
    fn from(s: TaskState) -> Self {
        match s {
            TaskState::Working => TaskStatus::Working,
            TaskState::NeedsYou => TaskStatus::NeedsYou,
            TaskState::Stopped => TaskStatus::Stopped,
            TaskState::Done => TaskStatus::Done,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RowType {
    Home,
    NeedsYou,
    /// Every file sent and made: opens the Files list.
    Files,
    Group,
    Channel,
    Task,
    /// The "N closed" row of a channel.
    Closed,
}

/// One row of the sidebar, as `hoomate_core::sidebar::rows` gives it: the same rows, in the
/// same order and with the same counts, as the Mac and Linux apps draw.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SidebarRow {
    /// Stable across updates: "home", "needs-you", "group:<id>", "channel:<id>",
    /// "task:<id>", "closed:<id>".
    pub key: String,
    pub row_type: RowType,
    /// The group, channel or task id (the channel's for "N closed"; empty for Home and
    /// Needs you).
    pub id: String,
    /// The row's emoji, or a task's state emoji. Empty for "N closed".
    pub emoji: String,
    pub label: String,
    /// 0 for Home, Needs you and groups, 1 for channels and Home's tasks, 2 for tasks.
    pub depth: u8,
    /// `Some(folded)` for a row that folds.
    pub fold: Option<bool>,
    /// Asks that wait on the person (amber).
    pub asks: u32,
    /// Open tasks (grey), shown when there are no asks.
    pub open: u32,
    /// The task's state, for a task row.
    pub state: Option<TaskStatus>,
    /// A closed task (drawn dimmed), or a shown "N closed" row.
    pub closed: bool,
    /// The channel the row opens (None for a group and Needs you).
    pub channel_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AnswerStyle {
    Primary,
    Default,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AnswerButton {
    pub id: String,
    pub label: String,
    pub style: AnswerStyle,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AskInfo {
    pub id: String,
    pub question: String,
    pub detail: String,
    pub options: Vec<AnswerButton>,
    /// A look-over ask (finished work), not a question.
    pub review: bool,
    /// The worker wants to run a command or change files (🔐), not a question (❓).
    pub approval: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StepInfo {
    pub text: String,
    pub done: bool,
    /// hoocode's glyph: ✓ done, ◉ the step the worker is on, ○ to do, ⊗ where it stopped.
    pub mark: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TaskInfo {
    pub id: String,
    pub channel_id: String,
    pub channel_name: String,
    pub title: String,
    pub state: TaskStatus,
    /// 🔄 🙋 ⏸️ ✅
    pub state_emoji: String,
    /// "Working", "Queued", "Failed", "Closed" and so on.
    pub state_label: String,
    /// A finished task the person closed: it folds away in the tree.
    pub closed: bool,
    pub summary: String,
    /// A done task's card words: its result as the person sees it, else its summary (as the
    /// Mac shows them).
    pub result: String,
    pub ask: Option<AskInfo>,
    pub steps: Vec<StepInfo>,
    /// The command that opens the hidden hoocode session in its TUI (session integration is
    /// deferred), or None before the session exists.
    pub session_command: Option<String>,
    pub updated_at_ms: i64,
    /// Working, but waiting in line for a free place.
    pub queued: bool,
    /// Why a Stopped task failed (`None` when the person stopped it).
    pub failure: Option<String>,
    /// The files on the task's newest result, each a chip that opens the document viewer.
    pub documents: Vec<DocumentInfo>,
    /// The colour its state is drawn in (the same as on the Mac).
    pub tone: TaskTone,
    /// What a task row says after the title: the step it is on, its ask, why it stopped.
    pub line: String,
    /// "2/5", the steps done, for a task row; None without a plan.
    pub steps_short: Option<String>,
    /// "Progress · 2 of 5", over the task's steps.
    pub progress: String,
    /// What the task's reply field says.
    pub reply_hint: String,
    /// The card at the top of the task (its ask, its stop or its result), or None while it works.
    pub card: Option<TaskCardInfo>,
    /// Whether "Documents so far" shows the files of its newest result.
    pub documents_so_far: bool,
    /// "Earlier plans · 2" over the agent's earlier to-do lists, or None without any.
    pub earlier_plans: Option<String>,
    /// The agent's earlier to-do lists, newest first (drawn folded under `earlier_plans`).
    pub past_plans: Vec<PastPlanInfo>,
}

/// One of a task's earlier to-do lists.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PastPlanInfo {
    /// "3 of 4 done".
    pub done: String,
    pub steps: Vec<StepInfo>,
}

/// The colour a task's state is drawn in, decided in the shared core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TaskTone {
    /// Closed, or stopped by the person.
    Muted,
    NeedsYou,
    Working,
    /// Stopped by a failure.
    Failed,
    Done,
}

impl From<words::Tone> for TaskTone {
    fn from(t: words::Tone) -> Self {
        match t {
            words::Tone::Muted => TaskTone::Muted,
            words::Tone::NeedsYou => TaskTone::NeedsYou,
            words::Tone::Working => TaskTone::Working,
            words::Tone::Failed => TaskTone::Failed,
            words::Tone::Done => TaskTone::Done,
        }
    }
}

/// Which card sits at the top of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CardType {
    /// 🙋 The ask, with its buttons.
    Ask,
    /// ⏸️ The stop, with Resume and Restart.
    Stop,
    /// ✅ The result, with Close task, or Reopen once closed.
    Done,
}

/// The card at the top of a task: which one, its title, and for a stop its reason.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TaskCardInfo {
    pub kind: CardType,
    pub title: String,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Writer {
    You,
    Coordinator,
    Worker,
    Activity,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MessageInfo {
    pub id: String,
    pub writer: Writer,
    /// "You", "Worker", "Channel agent" (empty for activity): the name on a thread line.
    pub who: String,
    pub text: String,
    pub at_ms: i64,
    /// In a channel feed: the task this message is about.
    pub task_id: Option<String>,
    /// True on the newest feed message about its task, where the task card is drawn.
    pub card: bool,
    /// A task event drawn as an item with its actions (an ask, a result, a stop).
    pub item: Option<ItemInfo>,
    /// Files the person sent with these words, as chips that open them.
    pub attachments: Vec<DocumentInfo>,
    /// Files the agent made, drawn as attachments under its words; a tap opens the viewer.
    pub documents: Vec<DocumentInfo>,
    /// An agent's words as its bubble shows them: five lines at most, list items as bullets.
    /// Empty for the person's words and activity lines (they show `text`).
    pub short: Vec<ReplyLineInfo>,
    /// Some of the reply was left out of `short`: "More" opens all of it in the reader.
    pub more: bool,
}

/// One line of a short reply.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReplyLineInfo {
    pub bullet: bool,
    pub text: String,
}

/// One row of the Files list: a file the person sent (input) or an agent made (output).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FileInfo {
    /// What `open_document` takes, with `channel_id`.
    pub path: String,
    pub channel_id: String,
    pub task_id: Option<String>,
    pub name: String,
    /// 🖼️ 📝 🌐 📄
    pub icon: String,
    /// "Picture", "Markdown", "HTML", "File".
    pub kind: String,
    /// "Input" or "Output".
    pub way: String,
    pub input: bool,
    /// "🌱 Garden plan › Seed kits".
    pub origin: String,
    pub at_ms: i64,
}

/// A file picked to send with a message: the name it had, and its bytes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FileToSend {
    pub name: String,
    pub bytes: Vec<u8>,
}

pub(crate) fn attachments_of(files: Vec<FileToSend>) -> Vec<hoomate_protocol::Attachment> {
    files
        .iter()
        .map(|f| hoomate_core::attach::attachment(&f.name, &f.bytes))
        .collect()
}

/// Whether files of these sizes fit in one message: `None` when they do, else the reason in
/// plain words. Ask before reading the files into memory.
#[uniffi::export]
pub fn check_files(sizes: Vec<u64>) -> Option<String> {
    hoomate_core::attach::check_sizes(&sizes).err()
}

/// A result file: where it is in the channel folder, and the words on its chip.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DocumentInfo {
    /// Relative to the channel folder.
    pub path: String,
    /// hoocode's title, else the file name.
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChannelInfo {
    pub id: String,
    pub name: String,
    /// The channel's emoji, or 📁 when the person picked none (🏠 for Home).
    pub emoji: String,
    /// One line under the channel's name; may be empty.
    pub description: String,
    pub folder: String,
    pub group_id: String,
    pub group_name: String,
    /// The line under its row in the workspace list (filled by `groups`).
    pub line: String,
    pub home: bool,
    /// Archived channels leave the tree; Settings › Channels lists them to restore.
    pub archived: bool,
    pub needs_you: u32,
    /// The line that opens the channel coordinator's hoocode session in the TUI, once it has one.
    pub session_command: Option<String>,
}

/// Reads a pairing line (`hoomate://host:port?token=…`) and gives it back in its one spelling,
/// or says what is wrong with it.
/// What a palette row opens or runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PaletteKind {
    Channel,
    Task,
    Command,
}

/// One row of the command palette, as `hoomate_core::palette::items` gives it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PaletteItem {
    pub kind: PaletteKind,
    /// The channel, task or command id.
    pub id: String,
    /// A task's state emoji, a channel's emoji; empty for a command.
    pub emoji: String,
    pub title: String,
    pub detail: String,
    /// The heading the row sits under while browsing.
    pub section: String,
    /// The task's state, for a task row.
    pub state: Option<TaskStatus>,
}

/// A command the app offers in the palette.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PaletteCommand {
    pub id: String,
    pub title: String,
}

/// Whether nothing is typed in the palette (beyond an optional `>`): show the section headings.
#[uniffi::export]
pub fn palette_browsing(query: String) -> bool {
    palette::browsing(&query)
}

#[uniffi::export]
pub fn check_pairing(line: String) -> Result<String, HoomateError> {
    Pairing::parse(&line)
        .map(|p| p.to_line())
        .map_err(|e| HoomateError::Pairing {
            reason: e.to_string(),
        })
}

/// "now", "5m", "3h", "2d" or "1w".
#[uniffi::export]
pub fn ago(then_ms: i64, now_ms: i64) -> String {
    hoomate_core::time::ago(then_ms, now_ms)
}

/// A running connection to one host.
#[derive(uniffi::Object)]
pub struct HoomateClient {
    client: Client,
}

/// The viewer's title for a document: its file name.
#[uniffi::export]
pub fn document_name(path: String) -> String {
    hoomate_core::document::file_name(&path)
}

/// The word after the agent's name on a feed item: "🙋 Needs you", "✅ Done", "⏸️ Stopped", or
/// the word alone without emoji; "🙋 Asked" once an ask is answered. The same words as the Mac's
/// feed.
#[uniffi::export]
pub fn item_word(kind: ItemType, settled: bool, emoji: bool) -> String {
    words::item_word(
        match kind {
            ItemType::Ask => model::ItemKind::Ask,
            ItemType::Result => model::ItemKind::Result,
            ItemType::Stop => model::ItemKind::Stop,
        },
        settled,
        emoji,
    )
    .to_string()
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

/// A group as the lists name it, "🗂️ Name" when none is picked.
#[uniffi::export]
pub fn group_label(emoji: String, name: String) -> String {
    words::group_label(&emoji, &name)
}

/// A channel as the lists name it, "📁 Name" when none is picked.
#[uniffi::export]
pub fn channel_label(emoji: String, name: String) -> String {
    words::channel_label(&emoji, &name)
}

/// Whether a file goes to the agent as a picture.
#[uniffi::export]
pub fn is_picture(name: String) -> bool {
    hoomate_core::attach::is_picture(&name)
}

/// One unfolded activity line: "✓ Ran the tests".
#[uniffi::export]
pub fn activity_line(text: String) -> String {
    words::activity_line(&text)
}

/// What an empty feed says (Needs you, or a channel).
#[uniffi::export]
pub fn empty_feed(needs_you: bool) -> String {
    words::empty_feed(needs_you).to_string()
}

/// What a channel's message field says: "Message Garden…", or "Reply to the task…".
#[uniffi::export]
pub fn composer_hint(channel_name: String, replying: bool) -> String {
    words::composer_hint(&channel_name, replying)
}

/// True for a file the Markdown viewer draws (`.md`, `.markdown`, `.mdx`).
#[uniffi::export]
pub fn document_is_markdown(path: String) -> bool {
    hoomate_core::document::is_markdown(&path)
}

/// True for `.html` and `.htm` (the viewer's "HTML, read as Markdown" line).
#[uniffi::export]
pub fn document_is_html(path: String) -> bool {
    hoomate_core::document::is_html(&path)
}

/// The viewer's icon for a file, as the Files list has it: 🖼️ picture, 📝 Markdown, 🌐 HTML,
/// 📄 other.
#[uniffi::export]
pub fn document_icon(path: String) -> String {
    files::Kind::of(&path).icon().to_string()
}

/// The empty Files list's title, and the line under it.
#[uniffi::export]
pub fn empty_files_title() -> String {
    words::EMPTY_FILES_TITLE.to_string()
}

#[uniffi::export]
pub fn empty_files_detail() -> String {
    words::EMPTY_FILES_DETAIL.to_string()
}

/// True for a file the reader draws as a page: Markdown, or HTML (shown through
/// `document_text_to_show`).
#[uniffi::export]
pub fn document_reads_as_page(path: String) -> bool {
    hoomate_core::document::reads_as_page(&path)
}

/// The text the reader shows for a file: an HTML page as Markdown, any other file as it is.
#[uniffi::export]
pub fn document_text_to_show(path: String, text: String) -> String {
    hoomate_core::document::text_to_show(&path, &text)
}

#[uniffi::export]
impl HoomateClient {
    /// Starts connecting in the background. `client_name` is for the host's log.
    #[uniffi::constructor]
    pub fn new(
        pairing_line: String,
        client_name: String,
        listener: Box<dyn ClientListener>,
    ) -> Result<Arc<Self>, HoomateError> {
        let pairing = Pairing::parse(&pairing_line).map_err(|e| HoomateError::Pairing {
            reason: e.to_string(),
        })?;
        let listener: Arc<dyn ClientListener> = Arc::from(listener);
        let client = Client::start(
            pairing,
            client_name,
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
        Ok(Arc::new(HoomateClient { client }))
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

    pub fn host_name(&self) -> String {
        self.client.with_workspace(|ws| {
            ws.workstation
                .as_ref()
                .map(|w| w.name.clone())
                .unwrap_or_default()
        })
    }

    /// The line under the workstation's name: "host 0.2.4 · hoocode 1.0.14".
    pub fn workstation_detail(&self) -> String {
        self.client.with_workspace(|ws| {
            ws.workstation
                .as_ref()
                .map(hoomate_core::summary::workstation_detail)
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

    /// The lines at the top of a task's view, worked out in the core.
    pub fn task_head(&self, task_id: String, now_ms: i64) -> Option<TaskHeadInfo> {
        self.client.with_workspace(|ws| {
            let t = ws.task(&task_id)?;
            let head = hoomate_core::feed::task_head(ws, t, now_ms);
            Some(TaskHeadInfo {
                state: head.state.to_string(),
                rest: head.rest,
                back: head.back,
                progress: hoomate_core::feed::progress_label(t),
            })
        })
    }

    /// The sidebar, top down: the rows the Mac and Linux apps draw. `folded` holds row keys
    /// ("home", "group:<id>", "channel:<id>"); `show_closed` holds the channel ids whose
    /// closed tasks show; `hide_tasks` is Settings › Show tasks in sidebar turned off.
    pub fn sidebar_rows(
        &self,
        folded: Vec<String>,
        show_closed: Vec<String>,
        hide_tasks: bool,
    ) -> Vec<SidebarRow> {
        self.client
            .with_workspace(|ws| sidebar_rows(ws, &folded, &show_closed, hide_tasks))
    }

    /// The command palette's rows for `query`: channels, tasks and `commands`, best first.
    pub fn palette(&self, query: String, commands: Vec<PaletteCommand>) -> Vec<PaletteItem> {
        self.client
            .with_workspace(|ws| palette_items(ws, &query, &commands))
    }

    /// The 📎 Files row's count line: "4 files · what you sent and what the agents made".
    pub fn files_line(&self) -> String {
        self.client
            .with_workspace(hoomate_core::summary::files_line)
    }

    /// How many tasks wait on the person.
    pub fn needs_you(&self) -> u32 {
        self.client.with_workspace(|ws| count(ws.needs_you()))
    }

    pub fn channels(&self) -> Vec<ChannelInfo> {
        self.client
            .with_workspace(|ws| ws.channels.iter().map(|c| channel_info(ws, c)).collect())
    }

    pub fn channel(&self, channel_id: String) -> Option<ChannelInfo> {
        self.client
            .with_workspace(|ws| ws.channel(&channel_id).map(|c| channel_info(ws, c)))
    }

    /// The channel's tasks, newest first; finished ones last.
    pub fn tasks(&self, channel_id: String) -> Vec<TaskInfo> {
        self.client.with_workspace(|ws| {
            let mut tasks: Vec<_> = ws.tasks_in(&channel_id).map(|t| task_info(ws, t)).collect();
            tasks.sort_by_key(|t| (t.state == TaskStatus::Done, -t.updated_at_ms));
            tasks
        })
    }

    pub fn task(&self, task_id: String) -> Option<TaskInfo> {
        self.client
            .with_workspace(|ws| ws.task(&task_id).map(|t| task_info(ws, t)))
    }

    /// Every file sent and made, newest first (the Files list).
    pub fn files(&self) -> Vec<FileInfo> {
        self.client.with_workspace(|ws| {
            hoomate_core::files::list(ws)
                .into_iter()
                .map(|f| FileInfo {
                    path: f.path,
                    channel_id: f.channel_id,
                    task_id: f.task_id,
                    name: f.name,
                    icon: f.kind.icon().to_string(),
                    kind: f.kind.label().to_string(),
                    way: f.way.label().to_string(),
                    input: f.way == hoomate_core::files::Way::Input,
                    origin: f.origin,
                    at_ms: f.at,
                })
                .collect()
        })
    }

    /// The channel's feed, oldest first.
    pub fn feed(&self, channel_id: String) -> Vec<MessageInfo> {
        self.client.with_workspace(|ws| {
            messages(
                ws,
                Some(&channel_id),
                ws.messages(&Place::Channel(channel_id.clone())),
            )
        })
    }

    /// The task's thread, oldest first.
    pub fn thread(&self, task_id: String) -> Vec<MessageInfo> {
        self.client.with_workspace(|ws| {
            let place = Place::Task(task_id);
            let list = ws.messages(&place);
            let shown = shown::visible(
                list,
                shown::every_step(ws),
                true,
                shown::working(ws, &place),
            );
            infos(ws, None, shown)
        })
    }

    /// Ask in a channel: the coordinator starts a task for it.
    pub fn ask(&self, channel_id: String, text: String) -> Result<(), HoomateError> {
        self.send(ClientMessage::Ask {
            attachments: vec![],
            channel_id,
            text,
            task_id: None,
            mode: AskMode::Auto,
        })
    }

    /// Reply in a task's thread.
    pub fn reply(
        &self,
        task_id: String,
        text: String,
        files: Vec<FileToSend>,
    ) -> Result<(), HoomateError> {
        self.send(ClientMessage::Reply {
            task_id,
            text,
            attachments: attachments_of(files),
        })
    }

    /// Press an answer button.
    pub fn answer(
        &self,
        task_id: String,
        ask_id: String,
        option_id: String,
    ) -> Result<(), HoomateError> {
        self.send(ClientMessage::Answer {
            task_id,
            ask_id,
            option_id,
        })
    }

    /// Closes a task: a finished one folds away, an unfinished one stops first.
    pub fn close_task(&self, task_id: String) -> Result<(), HoomateError> {
        self.send(ClientMessage::Close { task_id })
    }

    /// Opens a closed task again.
    pub fn reopen_task(&self, task_id: String) -> Result<(), HoomateError> {
        self.send(ClientMessage::Reopen { task_id })
    }

    /// The old name for close_task, kept for clients built before protocol 2.
    pub fn mark_done(&self, task_id: String) -> Result<(), HoomateError> {
        self.close_task(task_id)
    }

    pub fn stop_task(&self, task_id: String) -> Result<(), HoomateError> {
        self.send(ClientMessage::Stop { task_id })
    }

    /// Ends the connection for good (before pairing with another host).
    pub fn disconnect(&self) {
        self.client.stop();
    }
}

impl HoomateClient {
    fn send(&self, message: ClientMessage) -> Result<(), HoomateError> {
        self.client.send(&message).map_err(|e| HoomateError::Send {
            reason: e.to_string(),
        })
    }
}

fn palette_items(ws: &Workspace, query: &str, commands: &[PaletteCommand]) -> Vec<PaletteItem> {
    let commands: Vec<palette::Command> = commands
        .iter()
        .map(|c| palette::Command {
            id: c.id.clone(),
            title: c.title.clone(),
            key: String::new(),
        })
        .collect();
    palette::items(ws, query, &commands)
        .into_iter()
        .map(|i| {
            let (kind, id, state) = match i.pick {
                palette::Pick::Channel(id) => (PaletteKind::Channel, id, None),
                palette::Pick::Task(id) => {
                    let state = ws.task(&id).map(|t| t.state.into());
                    (PaletteKind::Task, id, state)
                }
                palette::Pick::Command(id) => (PaletteKind::Command, id, None),
            };
            PaletteItem {
                kind,
                id,
                emoji: i.emoji,
                title: i.title,
                detail: i.detail,
                section: i.section.to_string(),
                state,
            }
        })
        .collect()
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn key(id: &NodeId) -> String {
    match id {
        NodeId::Home => "home".to_string(),
        NodeId::NeedsYou => "needs-you".to_string(),
        NodeId::Files => "files".to_string(),
        NodeId::Group(g) => format!("group:{g}"),
        NodeId::Channel(c) => format!("channel:{c}"),
        NodeId::Task(t) => format!("task:{t}"),
        NodeId::Closed(c) => format!("closed:{c}"),
    }
}

fn node(key: &str) -> Option<NodeId> {
    match key {
        "home" => return Some(NodeId::Home),
        "needs-you" => return Some(NodeId::NeedsYou),
        "files" => return Some(NodeId::Files),
        _ => {}
    }
    let (kind, id) = key.split_once(':')?;
    let id = id.to_string();
    match kind {
        "group" => Some(NodeId::Group(id)),
        "channel" => Some(NodeId::Channel(id)),
        "task" => Some(NodeId::Task(id)),
        "closed" => Some(NodeId::Closed(id)),
        _ => None,
    }
}

fn sidebar_rows(
    ws: &Workspace,
    folded: &[String],
    show_closed: &[String],
    hide_tasks: bool,
) -> Vec<SidebarRow> {
    let st = SidebarState {
        folded: folded.iter().filter_map(|k| node(k)).collect(),
        show_closed: show_closed.iter().cloned().collect(),
        selected: None,
        hide_tasks,
    };
    sidebar::rows(ws, &st)
        .into_iter()
        .map(|r| {
            let home = || ws.home().map(|c| c.id.clone());
            let (row_type, id, state, closed, channel_id) = match (&r.kind, &r.id) {
                (RowKind::Home, _) => (RowType::Home, String::new(), None, false, home()),
                (RowKind::NeedsYou, _) => (RowType::NeedsYou, String::new(), None, false, None),
                (RowKind::Files, _) => (RowType::Files, String::new(), None, false, None),
                (RowKind::Group, NodeId::Group(g)) => {
                    (RowType::Group, g.clone(), None, false, None)
                }
                (RowKind::Channel, NodeId::Channel(c)) => {
                    (RowType::Channel, c.clone(), None, false, Some(c.clone()))
                }
                (RowKind::Task { state, closed }, NodeId::Task(t)) => (
                    RowType::Task,
                    t.clone(),
                    Some((*state).into()),
                    *closed,
                    ws.task(t).map(|t| t.channel_id.clone()),
                ),
                (RowKind::Closed { shown, .. }, NodeId::Closed(c)) => {
                    (RowType::Closed, c.clone(), None, *shown, Some(c.clone()))
                }
                _ => (RowType::Home, String::new(), None, false, None),
            };
            let (asks, open) = match r.badge {
                Badge::None => (0, 0),
                Badge::Amber(n) => (count(n), 0),
                Badge::Grey(n) => (0, count(n)),
            };
            SidebarRow {
                key: key(&r.id),
                row_type,
                id,
                emoji: r.emoji,
                label: r.label,
                depth: r.depth,
                fold: r.fold,
                asks,
                open,
                state,
                closed,
                channel_id,
            }
        })
        .collect()
}

pub(crate) fn channel_info(ws: &Workspace, c: &model::Channel) -> ChannelInfo {
    ChannelInfo {
        id: c.id.clone(),
        name: if c.home {
            "Home".to_string()
        } else {
            c.name.clone()
        },
        emoji: if c.home {
            "🏠".to_string()
        } else {
            Workspace::channel_emoji(c).to_string()
        },
        description: c.description.clone(),
        folder: c.folder.clone(),
        group_id: c.group_id.clone(),
        group_name: ws
            .group(&c.group_id)
            .map(|g| g.name.clone())
            .unwrap_or_default(),
        line: c.description.clone(),
        home: c.home,
        archived: c.archived,
        needs_you: count(ws.needs_you_in_channel(&c.id)),
        session_command: c.session.as_ref().map(|s| s.open_command()),
    }
}

pub(crate) fn task_info(ws: &Workspace, t: &model::Task) -> TaskInfo {
    TaskInfo {
        id: t.id.clone(),
        channel_id: t.channel_id.clone(),
        channel_name: ws
            .channel(&t.channel_id)
            .map(|c| channel_info(ws, c).name)
            .unwrap_or_default(),
        title: t.title.clone(),
        state: t.state.into(),
        state_emoji: sidebar::state_emoji(t.state).to_string(),
        state_label: sidebar::state_label(t).to_string(),
        summary: t.summary.clone(),
        result: feed::result_words(ws, t),
        ask: t.ask.as_ref().map(ask_info),
        steps: feed::checklist(t)
            .into_iter()
            .map(|(mark, text)| StepInfo {
                text: text.to_string(),
                done: mark == feed::Mark::Done,
                mark: mark.glyph().to_string(),
            })
            .collect(),
        session_command: t.session.as_ref().map(|s| s.open_command()),
        updated_at_ms: t.updated_at,
        closed: t.closed,
        queued: t.queued,
        failure: t.failure.clone(),
        documents: task_documents(ws, t),
        tone: words::tone(t).into(),
        line: words::task_line(t),
        steps_short: words::steps_short(t),
        progress: feed::progress_label(t),
        reply_hint: words::reply_hint(t).to_string(),
        card: words::task_card(t).map(|c| TaskCardInfo {
            kind: match c.kind {
                words::CardKind::Ask => CardType::Ask,
                words::CardKind::Stop => CardType::Stop,
                words::CardKind::Done => CardType::Done,
            },
            title: c.title.to_string(),
            reason: c.reason,
        }),
        documents_so_far: words::shows_documents_so_far(t),
        earlier_plans: words::earlier_plans(t),
        past_plans: t
            .past_plans
            .iter()
            .rev()
            .map(|p| PastPlanInfo {
                done: words::plan_done(p),
                steps: p
                    .iter()
                    .map(|s| StepInfo {
                        text: s.text.clone(),
                        done: s.done,
                        mark: if s.done {
                            feed::Mark::Done
                        } else {
                            feed::Mark::ToDo
                        }
                        .glyph()
                        .to_string(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// The documents on the newest result the task posted in its channel.
fn task_documents(ws: &Workspace, t: &model::Task) -> Vec<DocumentInfo> {
    hoomate_core::feed::task_result(ws, t)
        .map(|(_, docs)| docs.iter().map(document_info).collect())
        .unwrap_or_default()
}

/// A document for a chip: its path, and hoocode's title, else the file name.
pub(crate) fn document_info(d: &model::Document) -> DocumentInfo {
    DocumentInfo {
        path: d.path.clone(),
        title: if d.title.is_empty() {
            hoomate_core::document::file_name(&d.path)
        } else {
            d.title.clone()
        },
    }
}

pub(crate) fn ask_info(a: &model::Ask) -> AskInfo {
    AskInfo {
        id: a.id.clone(),
        question: a.question.clone(),
        detail: a.detail.clone(),
        options: a
            .options
            .iter()
            .map(|o| AnswerButton {
                id: o.id.clone(),
                label: o.label.clone(),
                style: match o.style {
                    OptionStyle::Primary => AnswerStyle::Primary,
                    OptionStyle::Default => AnswerStyle::Default,
                    OptionStyle::Danger => AnswerStyle::Danger,
                },
            })
            .collect(),
        review: a.kind == model::AskKind::Review,
        approval: a.kind == model::AskKind::Approval,
    }
}

/// A channel's messages as the person sees them: final answers without code, or every step.
pub(crate) fn messages(
    ws: &Workspace,
    channel_id: Option<&str>,
    list: &[model::Message],
) -> Vec<MessageInfo> {
    let shown = shown::visible(list, shown::every_step(ws), channel_id.is_none(), false);
    infos(ws, channel_id, shown)
}

/// Messages already picked for the person, as the iPhone draws them.
pub(crate) fn infos(
    ws: &Workspace,
    channel_id: Option<&str>,
    list: Vec<&model::Message>,
) -> Vec<MessageInfo> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<MessageInfo> = list
        .into_iter()
        .rev()
        .map(|m| {
            let text = shown::text(ws, m).into_owned();
            let agent = matches!(m.author, Author::Coordinator | Author::Worker);
            let short = if agent {
                hoomate_core::bubble::short_reply(&text)
            } else {
                Default::default()
            };
            MessageInfo {
                id: m.id.clone(),
                writer: match m.author {
                    Author::You => Writer::You,
                    Author::Coordinator => Writer::Coordinator,
                    Author::Worker => Writer::Worker,
                    Author::Activity => Writer::Activity,
                },
                who: words::author_name(m.author).to_string(),
                text,
                at_ms: m.at,
                card: m.task_id.as_ref().is_some_and(|t| seen.insert(t.clone())),
                task_id: m.task_id.clone(),
                item: channel_id.and_then(|c| item_info(ws, c, m)),
                attachments: m
                    .attachments
                    .iter()
                    .map(|p| DocumentInfo {
                        path: p.clone(),
                        title: hoomate_core::attach::shown_name(p).to_string(),
                    })
                    .collect(),
                documents: m.documents.iter().map(document_info).collect(),
                short: short
                    .lines
                    .into_iter()
                    .map(|l| ReplyLineInfo {
                        bullet: l.bullet,
                        text: l.text,
                    })
                    .collect(),
                more: short.more,
            }
        })
        .collect();
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Home, plus Personal (garden) and Code (hoomate).
    fn sample() -> Workspace {
        let ch = |id: &str, g: &str, home: bool| model::Channel {
            id: id.into(),
            group_id: g.into(),
            name: id.into(),
            folder: format!("/w/{id}"),
            home,
            session: None,
            ask: None,
            ..Default::default()
        };
        let task = |id: &str, channel: &str, state: TaskState| model::Task {
            id: id.into(),
            channel_id: channel.into(),
            title: format!("Task {id}"),
            state,
            summary: String::new(),
            ask: None,
            steps: vec![],
            session: None,
            created_at: 0,
            updated_at: 0,
            closed: false,
            queued: false,
            failure: None,
            named_by_you: false,
            past_plans: Vec::new(),
            seen: false,
            schedule_id: None,
            started_by: None,
            folder: String::new(),
        };
        let group = |id: &str| model::Group {
            id: id.into(),
            name: id.into(),
            ..Default::default()
        };
        Workspace::from_snapshot(
            0,
            model::Snapshot {
                workstation: None,
                groups: vec![group("personal"), group("code")],
                channels: vec![
                    ch("home", "personal", true),
                    ch("garden", "personal", false),
                    ch("hoomate", "code", false),
                ],
                tasks: vec![
                    task("t1", "garden", TaskState::Working),
                    task("t2", "garden", TaskState::NeedsYou),
                    task("t4", "hoomate", TaskState::NeedsYou),
                ],
                messages: vec![],
                ..Default::default()
            },
        )
    }

    #[test]
    fn keys_round_trip() {
        for id in [
            NodeId::Home,
            NodeId::NeedsYou,
            NodeId::Group("g1".into()),
            NodeId::Channel("c1".into()),
            NodeId::Task("t1".into()),
            NodeId::Closed("c1".into()),
        ] {
            assert_eq!(node(&key(&id)), Some(id));
        }
        assert_eq!(node("nope"), None);
    }

    #[test]
    fn the_iphone_draws_the_desktop_sidebar() {
        let ws = sample();
        let rows = sidebar_rows(&ws, &[], &[], false);
        let desktop = sidebar::rows(&ws, &SidebarState::default());
        assert_eq!(rows.len(), desktop.len());
        for (a, b) in rows.iter().zip(&desktop) {
            assert_eq!(a.key, key(&b.id));
            assert_eq!(a.label, b.label);
            assert_eq!(a.depth, b.depth);
        }
    }

    #[test]
    fn folded_channels_hide_their_tasks() {
        let ws = sample();
        let all = sidebar_rows(&ws, &[], &[], false);
        let channels: Vec<String> = all
            .iter()
            .filter(|r| r.row_type == RowType::Channel)
            .map(|r| r.key.clone())
            .collect();
        let folded = sidebar_rows(&ws, &channels, &[], false);
        assert!(folded.len() < all.len());
        assert!(
            folded
                .iter()
                .filter(|r| r.row_type == RowType::Channel)
                .all(|r| r.fold == Some(true))
        );
        assert!(
            folded
                .iter()
                .all(|r| r.row_type != RowType::Task || r.depth == 1)
        );
    }

    #[test]
    fn hidden_tasks_keep_the_counts() {
        let ws = sample();
        let rows = sidebar_rows(&ws, &[], &[], true);
        assert!(
            rows.iter()
                .all(|r| r.row_type != RowType::Task || r.depth == 1)
        );
        assert!(rows.iter().any(|r| r.asks > 0 || r.open > 0));
    }

    #[test]
    fn the_card_is_on_the_newest_message_about_a_task() {
        let m = |id: &str, task: Option<&str>| model::Message {
            id: id.into(),
            author: Author::Coordinator,
            text: id.into(),
            at: 0,
            task_id: task.map(Into::into),
            item: None,
            attachments: vec![],
            step: false,
            note: None,
            documents: Vec::new(),
        };
        let ws = sample();
        let out = messages(
            &ws,
            Some("garden"),
            &[m("a", Some("t")), m("b", None), m("c", Some("t"))],
        );
        assert_eq!(
            out.iter().map(|m| m.card).collect::<Vec<_>>(),
            vec![false, false, true]
        );
    }

    #[test]
    fn sent_files_show_as_chips_by_file_name() {
        let m = model::Message {
            id: "y".into(),
            author: Author::You,
            text: "See".into(),
            at: 0,
            task_id: None,
            item: None,
            attachments: vec!["attachments/plan 2.pdf".into()],
            step: false,
            note: None,
            documents: Vec::new(),
        };
        let out = messages(&sample(), None, &[m]);
        assert_eq!(
            out[0].attachments,
            vec![DocumentInfo {
                path: "attachments/plan 2.pdf".into(),
                title: "plan 2.pdf".into(),
            }]
        );
        assert_eq!(check_files(vec![10, 20]), None);
        assert!(check_files(vec![6 * 1024 * 1024]).is_some());
        let sent = attachments_of(vec![FileToSend {
            name: "/tmp/a.txt".into(),
            bytes: b"hi".to_vec(),
        }]);
        assert_eq!(sent[0].name, "a.txt");
        assert_eq!(sent[0].data, "aGk=");
    }

    #[test]
    fn a_document_chip_shows_its_title_or_file_name() {
        let doc = |path: &str, title: &str| model::Document {
            path: path.into(),
            kind: "markdown".into(),
            title: title.into(),
        };
        let m = model::Message {
            id: "r".into(),
            author: Author::Coordinator,
            text: "Done".into(),
            at: 0,
            task_id: Some("t".into()),
            item: Some(model::FeedItem {
                kind: model::ItemKind::Result,
                ask_id: None,
                documents: vec![doc("notes/plan.md", "Plan"), doc("out/list.csv", "")],
                settled: None,
            }),
            attachments: vec![],
            step: false,
            note: None,
            documents: Vec::new(),
        };
        let item = m.item.unwrap();
        assert_eq!(
            item.documents.iter().map(document_info).collect::<Vec<_>>(),
            vec![
                DocumentInfo {
                    path: "notes/plan.md".into(),
                    title: "Plan".into()
                },
                DocumentInfo {
                    path: "out/list.csv".into(),
                    title: "list.csv".into()
                },
            ]
        );
    }

    #[test]
    fn a_channel_shows_its_session_once_it_has_one() {
        let ws = sample();
        let mut c = ws.channel("garden").cloned().unwrap();
        assert_eq!(channel_info(&ws, &c).session_command, None);
        c.session = Some(model::SessionRef {
            id: "s1".into(),
            cwd: "/w/garden".into(),
            thread: "th1".into(),
        });
        assert_eq!(
            channel_info(&ws, &c).session_command.as_deref(),
            Some("cd /w/garden && hoocode --session s1")
        );
    }

    #[test]
    fn the_palette_finds_channels_tasks_and_commands() {
        let ws = sample();
        let cmds = [PaletteCommand {
            id: "all-channels".into(),
            title: "All channels".into(),
        }];
        let found = palette_items(&ws, "gard", &cmds);
        assert_eq!(
            (found[0].kind, found[0].id.as_str()),
            (PaletteKind::Channel, "garden")
        );
        let tasks = palette_items(&ws, "", &cmds);
        assert_eq!(tasks[0].kind, PaletteKind::Task);
        assert_eq!(tasks[0].state, Some(TaskStatus::NeedsYou));
        let found = palette_items(&ws, ">all", &cmds);
        assert_eq!((found.len(), found[0].kind), (1, PaletteKind::Command));
        assert!(palette_browsing(">".into()));
        assert!(!palette_browsing("k".into()));
    }

    #[test]
    fn a_bad_pairing_line_says_why() {
        assert!(matches!(
            check_pairing("http://nope".into()),
            Err(HoomateError::Pairing { .. })
        ));
    }
}

//! What the pages are made of, as the core gives it. Each type here is the core's own: `remote`
//! writes it out once more so that UniFFI can carry it to Swift, with no copy to keep in step.
//! The core's docs say what each field holds. A second name (`type FeedLine = …`) is the name
//! Swift sees, where the core's would clash with another module's or with SwiftUI's.

use hoomate_core::artefacts::{ArtefactGroup, ArtefactRow, FileKind};
use hoomate_core::board::{
    Decision, Fresh, ScheduleForm, ScheduleGroup, ScheduleRow, StateMark, Turn, WorkRow,
};
use hoomate_core::context::{CheckpointRow, ContextPage, ContextRow};
use hoomate_core::feed::{SentFile, StepRow, TaskCard, TaskPage};
use hoomate_core::live::{Alive, Live};
use hoomate_core::places::PlaceId;
use hoomate_core::sidebar::{ChannelRow, ChatRow, GroupRow};
use hoomate_core::{ask, board, feed, reorganise, rich};
use hoomate_protocol::{ContextKind, Rule};

pub type AnswerChoice = board::Choice;
pub type StepProgress = board::Progress;
pub type FeedLine = feed::Line;
pub type FeedKind = feed::LineKind;
pub type StepMark = feed::Mark;
pub type AskGo = ask::Go;
pub type AskIcon = ask::Icon;
pub type AskRow = ask::AskRow;
pub type OpenedThing = ask::Opened;
pub type MenuNode = reorganise::Node;
pub type MenuAction = reorganise::Action;
pub type MenuLine = reorganise::MenuItem;
pub type RichKind = rich::LineKind;
pub type RichSpan = rich::Span;
pub type RichLine = rich::RichLine;

#[uniffi::remote(Enum)]
pub enum PlaceId {
    Home,
    Chat,
    Channels,
    Artefacts,
    Scheduled,
}

#[uniffi::remote(Enum)]
pub enum StateMark {
    Working,
    Stuck,
    InLine,
    NeedsYou,
    Stopped,
    New,
    Finished,
}

#[uniffi::remote(Record)]
pub struct AnswerChoice {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub suggested: bool,
    pub danger: bool,
}

#[uniffi::remote(Record)]
pub struct Turn {
    pub key: String,
    pub channel_id: String,
    pub channel_emoji: String,
    pub task_id: Option<String>,
    pub title: String,
    pub question: String,
    pub detail: String,
    pub ask_id: Option<String>,
    pub choices: Vec<AnswerChoice>,
    pub approval: bool,
    pub stopped: bool,
    pub age: String,
}

#[uniffi::remote(Record)]
pub struct StepProgress {
    pub done: u32,
    pub total: u32,
}

#[uniffi::remote(Record)]
pub struct Fresh {
    pub task_id: String,
    pub artefact: Option<ArtefactRow>,
    pub text: String,
    pub detail: String,
}

#[uniffi::remote(Enum)]
pub enum Alive {
    Working,
    Quiet,
    Stuck,
    Away,
}

#[uniffi::remote(Record)]
pub struct Live {
    pub alive: Alive,
    pub word: String,
    pub words: String,
    pub time: String,
    pub ask: bool,
}

#[uniffi::remote(Record)]
pub struct WorkRow {
    pub task_id: String,
    pub title: String,
    pub step: String,
    pub progress: StepProgress,
    pub in_line: bool,
    pub channel_emoji: String,
    pub live: Option<Live>,
}

#[uniffi::remote(Record)]
pub struct Decision {
    pub task_id: Option<String>,
    pub task_title: String,
    pub channel_id: String,
    pub channel_emoji: String,
    pub answer: String,
    pub question: String,
    pub at: i64,
    pub age: String,
}

#[uniffi::remote(Enum)]
pub enum FileKind {
    Page,
    Document,
    Table,
    Picture,
    Video,
    Other,
}

#[uniffi::remote(Record)]
pub struct ArtefactRow {
    pub id: String,
    pub name: String,
    pub tag: String,
    pub kind: FileKind,
    pub detail: String,
    pub fresh: bool,
}

#[uniffi::remote(Record)]
pub struct ArtefactGroup {
    pub title: String,
    pub channel_id: Option<String>,
    pub rows: Vec<ArtefactRow>,
}

#[uniffi::remote(Enum)]
pub enum Rule {
    Once { at: i64 },
    Day { minute: u16 },
    Weekdays { minute: u16 },
    Week { day: u8, minute: u16 },
}

#[uniffi::remote(Record)]
pub struct ScheduleRow {
    pub id: String,
    pub title: String,
    pub on: bool,
    pub time: String,
    pub detail: String,
    pub next: String,
    pub channel_id: String,
    pub channel_emoji: String,
    pub last_artefact: Option<ArtefactRow>,
    pub running_task: Option<String>,
}

#[uniffi::remote(Record)]
pub struct ScheduleGroup {
    pub title: String,
    pub rows: Vec<ScheduleRow>,
}

#[uniffi::remote(Record)]
pub struct ScheduleForm {
    pub schedule_id: Option<String>,
    pub text: String,
    pub how: u32,
    pub date: String,
    pub day: u32,
    pub minute: u32,
    pub channel_id: String,
}

#[uniffi::remote(Record)]
pub struct SentFile {
    pub path: String,
    pub name: String,
    pub picture: bool,
}

#[uniffi::remote(Record)]
pub struct TaskCard {
    pub task_id: String,
    pub title: String,
    pub mark: StateMark,
    pub line: String,
    pub progress: StepProgress,
    pub live: Option<Live>,
    pub turn: Option<Turn>,
    pub artefacts: Vec<ArtefactRow>,
    pub pinned: bool,
}

#[uniffi::remote(Enum)]
pub enum FeedKind {
    Time {
        text: String,
    },
    You {
        text: String,
        to: String,
        files: Vec<SentFile>,
    },
    Say {
        text: String,
        question_id: String,
        pinned: bool,
        artefacts: Vec<ArtefactRow>,
        turn: Option<Turn>,
    },
    Thinking {
        moving: bool,
        words: String,
    },
    Task {
        card: TaskCard,
    },
    Schedule {
        schedule_id: String,
        title: String,
        detail: String,
    },
    Offer {
        text: String,
        channel_id: String,
        channel_name: String,
        settled: String,
    },
    Fresh {
        text: String,
        checkpoint_id: String,
        see: bool,
    },
    Quiet {
        text: String,
        task_id: String,
    },
}

#[uniffi::remote(Record)]
pub struct FeedLine {
    pub id: String,
    pub kind: FeedKind,
}

#[uniffi::remote(Enum)]
pub enum StepMark {
    Done,
    Doing,
    ToDo,
    Stopped,
}

#[uniffi::remote(Record)]
pub struct StepRow {
    pub mark: StepMark,
    pub text: String,
}

#[uniffi::remote(Record)]
pub struct TaskPage {
    pub task_id: String,
    pub channel_id: String,
    pub title: String,
    pub channel: String,
    pub mark: StateMark,
    pub word: String,
    pub schedule_id: String,
    pub schedule: String,
    pub turn: Option<Turn>,
    pub dropped: bool,
    pub line: String,
    pub progress: StepProgress,
    pub live: Option<Live>,
    pub artefacts: Vec<ArtefactRow>,
    pub activity: Vec<String>,
    pub steps: Vec<StepRow>,
    pub earlier: Vec<Vec<StepRow>>,
    pub decisions: Vec<Decision>,
    pub messages: Vec<FeedLine>,
    pub pinned: bool,
    pub session: String,
    pub hint: String,
}

#[uniffi::remote(Record)]
pub struct ChannelRow {
    pub id: String,
    pub emoji: String,
    pub name: String,
    pub detail: String,
    pub waits: u32,
}

#[uniffi::remote(Record)]
pub struct GroupRow {
    pub id: String,
    pub emoji: String,
    pub name: String,
    pub waits: u32,
    pub channels: Vec<ChannelRow>,
}

#[uniffi::remote(Record)]
pub struct ChatRow {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub age: String,
}

#[uniffi::remote(Enum)]
pub enum ContextKind {
    Talk,
    Task,
    Artefact,
}

#[uniffi::remote(Record)]
pub struct ContextRow {
    pub id: String,
    pub kind: ContextKind,
    pub title: String,
    pub detail: String,
    pub pinned: bool,
    pub mark: Option<StateMark>,
    pub tag: String,
    pub opens: bool,
}

#[uniffi::remote(Record)]
pub struct CheckpointRow {
    pub id: String,
    pub name: String,
    pub detail: String,
}

#[uniffi::remote(Record)]
pub struct ContextPage {
    pub pinned: Vec<ContextRow>,
    pub talk: Vec<ContextRow>,
    pub checkpoints: Vec<CheckpointRow>,
    pub about: String,
    pub pin_hint: String,
}

#[uniffi::remote(Enum)]
pub enum AskGo {
    Place(PlaceId),
    Channel(String),
    Task(String),
    Artefact(String),
    Settings,
    Fill(String),
    Send {
        channel_id: Option<String>,
        rule: Option<Rule>,
    },
}

#[uniffi::remote(Enum)]
pub enum AskIcon {
    Find,
    Send,
    Clock,
    Chat,
    Gear,
    Place(PlaceId),
    Emoji(String),
    Mark(StateMark),
    Tag(String),
}

#[uniffi::remote(Record)]
pub struct AskRow {
    pub head: String,
    pub icon: AskIcon,
    pub title: String,
    pub detail: String,
    pub go: AskGo,
}

#[uniffi::remote(Enum)]
pub enum OpenedThing {
    Channel(String),
    Task(String),
    Artefact(String),
}

#[uniffi::remote(Enum)]
pub enum MenuNode {
    Group(String),
    Channel(String),
    Task(String),
    Artefact(String),
    Checkpoint { channel: String, id: String },
    Talk { channel: String, id: String },
}

#[uniffi::remote(Enum)]
pub enum MenuAction {
    Rename,
    ChangeEmoji,
    NewChannel,
    Settings,
    MoveUp,
    MoveDown,
    MoveTo,
    Remove,
    Archive,
    Delete,
    StartFresh,
    Context,
    SaveCheckpoint,
    Artefacts,
    MakeChannel,
    Stop,
    Resume,
    Check,
    Restart,
    Repeat,
    CopySession,
    Drop,
    Pin,
    Unpin,
    Forget,
    PutBack,
    OpenTask,
    CopyText,
    SaveCopy,
    Share,
    RemoveArtefact,
    GoBack,
    Branch,
    DeleteCheckpoint,
}

#[uniffi::remote(Record)]
pub struct MenuLine {
    pub action: MenuAction,
    pub label: String,
    pub enabled: bool,
    pub why: Option<String>,
    pub line_above: bool,
    pub danger: bool,
}

#[uniffi::remote(Enum)]
pub enum RichKind {
    Text,
    Heading,
    Bullet,
    Number,
    Code,
}

#[uniffi::remote(Record)]
pub struct RichSpan {
    pub text: String,
    pub bold: bool,
    pub code: bool,
    pub link: String,
}

#[uniffi::remote(Record)]
pub struct RichLine {
    pub kind: RichKind,
    pub depth: u32,
    pub spans: Vec<RichSpan>,
    pub gap: bool,
}

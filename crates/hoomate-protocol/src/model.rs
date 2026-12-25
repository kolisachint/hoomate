//! The tree and what hangs off it. Every id is a short opaque string made by the host.

use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch.
pub type Millis = i64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workstation {
    pub id: String,
    /// The laptop's name as the person knows it, such as "MacBook Pro".
    pub name: String,
    /// The host's version, such as "0.2.3". Empty from a host before v0.2.4.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub host_version: String,
    /// The version of hoocode the host runs, such as "1.0.14". Empty until the host has
    /// started hoocode once.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hoocode_version: String,
    /// Why hoocode can't start on the laptop, in one sentence. Empty: it can.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hoocode_trouble: String,
    /// The laptop is a Mac: its words name System Settings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mac: bool,
    /// The folders the system guards that an agent works in, and whether hoomate may open them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<FolderNeed>,
}

/// A place on the laptop that the system guards: "Documents", another disk, or a folder it refuses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderNeed {
    pub place: String,
    pub standing: Standing,
    /// Work waits for it now.
    #[serde(default)]
    pub waits: bool,
}

/// How a permission stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Allowed,
    /// The system has not asked yet.
    NotAsked,
    /// The person or the system said no: only System Settings changes it.
    Refused,
    /// It was allowed, and an update of hoomate may have ended that.
    Lost,
}

/// The place that a question with this id waits for.
pub fn place_of_need(id: &str) -> Option<&str> {
    id.strip_prefix("access:")
}

/// The id of a question that the system's Allow answers, not a button of hoomate's.
pub fn need_id(place: &str) -> String {
    format!("access:{place}")
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    /// Shown before the name in the sidebar. Empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub emoji: String,
    /// Archived groups leave the sidebar; Settings lists them to restore.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub group_id: String,
    pub name: String,
    /// One line on what the channel is for, under its name in the header.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The folder the channel's hoocode sessions work in (its AGENTS.md is the channel's
    /// standing instructions).
    pub folder: String,
    /// The home channel is the one place to ask when the person does not know where a thing
    /// belongs. There is at most one.
    #[serde(default)]
    pub home: bool,
    /// The channel's own conversation: the coordinator session that answers in the channel and
    /// hands work to tasks. `None` until the first ask, and after `/new`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionRef>,
    /// A question the channel agent waits on (answered with
    /// [`ClientMessage::AnswerChannel`](crate::ClientMessage::AnswerChannel), or in words in the
    /// channel).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<Ask>,
    /// Shown before the name in the sidebar. Empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub emoji: String,
    /// Archived channels leave the sidebar and their sessions close; folder, tasks and history
    /// stay. Settings lists them to restore.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// The channel's own model, effort and approvals. `None`: the host's (Settings).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approvals: Option<crate::Approvals>,
    /// A chat: a plain conversation outside the groups. Its agent answers and writes artefacts;
    /// it has no tasks, no approvals and no schedules. A channel otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chat: bool,
    /// When something was last said here (a chat also when it was made or restored): the order of
    /// the chats, and when an unused one archives itself. 0 from a host before v0.1.19.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub used_at: Millis,
    /// What the agent of this channel or chat has been given.
    #[serde(default, skip_serializing_if = "Context::is_empty")]
    pub context: Context,
    /// Set when the person deleted it: it is gone from every list, and the host removes it for
    /// good a little later, so Undo can bring it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<Millis>,
    /// How its own agent is while it answers, as for a task ([`Task::work`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<Work>,
}

fn is_zero(n: &Millis) -> bool {
    *n == 0
}

/// What a channel's or chat's agent has been given: the things it remembers, and the points the
/// person can go back to. The messages are apart from this: they always stay to read.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Context {
    /// Oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ContextItem>,
    /// Newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checkpoints: Vec<Checkpoint>,
    /// The agent's session does not hold `items` yet: the next message carries them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hand_over: bool,
}

impl Context {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.checkpoints.is_empty() && !self.hand_over
    }

    pub fn find(&self, id: &str) -> Option<&ContextItem> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn pinned(&self) -> usize {
        self.items.iter().filter(|i| i.pinned).count()
    }
}

/// One thing an agent remembers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextItem {
    /// The message, task or artefact it is about.
    pub id: String,
    pub kind: ContextKind,
    /// The person's words, the task's title or the artefact's name.
    pub title: String,
    /// The answer in one line; empty until there is one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub at: Millis,
    /// It stays when the person starts fresh.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextKind {
    /// Something the person said and its answer; the id is the person's message.
    Talk,
    Task,
    Artefact,
}

/// A saved context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub id: String,
    pub name: String,
    pub at: Millis,
    /// Kept by a fresh start or by going back, not saved by the person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    #[serde(default)]
    pub items: Vec<ContextItem>,
}

/// A file an agent made or the person added, once per file: a task or a chat that writes it again
/// makes a new version of the same artefact.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Artefact {
    pub id: String,
    pub channel_id: String,
    /// Relative to `folder`, or to the channel's folder when that is empty. A file outside both
    /// has its full path.
    pub path: String,
    /// The absolute folder `path` is in, when it is not the channel's own (its channel was
    /// deleted).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// The task that last wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// The person added it; otherwise an agent made it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_you: bool,
    pub version: u32,
    pub at: Millis,
    /// Set when the person removed it; it can be put back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_at: Option<Millis>,
}

/// When a schedule runs, in the host's local time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Rule {
    Once {
        at: Millis,
    },
    Day {
        /// Minutes after midnight.
        minute: u16,
    },
    Weekdays {
        minute: u16,
    },
    Week {
        /// 0 is Sunday.
        day: u8,
        minute: u16,
    },
}

/// Work that starts by itself. Each run is an ordinary task in its channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    pub channel_id: String,
    pub title: String,
    /// What the task is told.
    pub text: String,
    pub rule: Rule,
    pub on: bool,
    /// The next run. Not used while it is off.
    pub next: Millis,
    /// The newest run's task, and when it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<(String, Millis)>,
    /// A one-time schedule that ran: it leaves the lists, its line in the channel stays.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ran: bool,
}

/// Where a task stands: exactly four states. A Done task the person closed keeps `Done` and
/// sets [`Task::closed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    /// A worker is on it, or it waits in line for one ([`Task::queued`]).
    #[default]
    Working,
    /// One question or approval waits on the person.
    NeedsYou,
    /// Stopped by the person, by a restart, or by a failure ([`Task::failure`]).
    Stopped,
    /// The result is ready to look over.
    Done,
}

impl TaskState {
    pub fn label(self) -> &'static str {
        match self {
            TaskState::Working => "Working",
            TaskState::NeedsYou => "Needs you",
            TaskState::Stopped => "Stopped",
            TaskState::Done => "Done",
        }
    }
}

/// How an answer button is drawn. One primary at most per ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionStyle {
    Primary,
    Default,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskOption {
    pub id: String,
    pub label: String,
    pub style: OptionStyle,
}

/// What kind of wait an ask is: a question, or something to look over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskKind {
    /// The worker wants to run a command or change files.
    Approval,
    /// A question only the person can answer.
    Input,
    /// Only in state written before v0.2 ("look this over"): the host turns it into a Done
    /// task when it starts. Never sent.
    Review,
}

/// The one question a task waits on. Answered with one of `options`, or in words with a reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub id: String,
    pub kind: AskKind,
    /// The question in one line, such as "Run `npm test` in garden-plan?".
    pub question: String,
    /// What the person needs to decide: the command, the files, the reason.
    #[serde(default)]
    pub detail: String,
    pub options: Vec<AskOption>,
}

impl Ask {
    /// Only its buttons answer it: words typed meanwhile would go nowhere. Work that waits for a
    /// folder takes them along instead.
    pub fn only_buttons(&self) -> bool {
        self.kind == AskKind::Approval && self.needs_place().is_none()
    }

    /// The place on the laptop that this waits for ([`need_id`]).
    pub fn needs_place(&self) -> Option<&str> {
        place_of_need(&self.id)
    }
}

/// One step of a task's checklist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub text: String,
    pub done: bool,
}

/// The hidden hoocode session behind a task or a channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRef {
    /// hoocode's session id (the app-server thread's `sessionId`).
    pub id: String,
    /// The folder the session runs in.
    pub cwd: String,
    /// The app-server thread id: what the host reopens (`thread/resume`) after a restart.
    /// Empty in state written before v0.2.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thread: String,
}

impl SessionRef {
    /// The command that opens the session in the hoocode TUI. Session integration in the app is
    /// deferred: v1 shows this line with a copy button.
    pub fn open_command(&self) -> String {
        format!(
            "cd {} && hoocode --session {}",
            shell_quote(&self.cwd),
            self.id
        )
    }
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-~+".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub channel_id: String,
    pub title: String,
    pub state: TaskState,
    /// One or two sentences: why the task exists and where it stands.
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub ask: Option<Ask>,
    #[serde(default)]
    pub steps: Vec<Step>,
    #[serde(default)]
    pub session: Option<SessionRef>,
    pub created_at: Millis,
    pub updated_at: Millis,
    /// A Done task the person closed (shown dimmed; Reopen clears it).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    /// Working, but waiting in line: more tasks run at once than the host allows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub queued: bool,
    /// Stopped because the work failed: hoocode's reason. `None` when the person stopped it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// The person renamed the task. Names you set win: the agent never renames it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub named_by_you: bool,
    /// Who started the task. `None` for a task from a host before v0.2.4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<StartedBy>,
    /// The absolute folder the task's agent works in, when it is not its channel's own folder
    /// (the channel agent named another one, such as a repository). Empty: the channel's folder.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// The agent's earlier to-do lists, oldest first: each a plan from a turn before the one
    /// [`Task::steps`] shows. Kept so the person can look back; the apps fold them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub past_plans: Vec<Vec<Step>>,
    /// The person has seen the result of this Done task. It then counts as finished: it leaves
    /// Home and folds away in the tree. A new result clears it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub seen: bool,
    /// The schedule that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_id: Option<String>,
    /// Tasks of its channel whose work this one needs: it stays in line until they are done.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
    /// How its agent is while it runs, as the host sees it. `None` when nothing runs, and from a
    /// host before v0.1.23.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<Work>,
    /// How long its last finished run took.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took: Option<Millis>,
}

/// What the host knows about a running agent. The host decides [`Work::pulse`], so every app says
/// the same; the times let an app count on between two changes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
    pub pulse: Pulse,
    /// The step that runs now in plain words, such as "Running the tests". Empty: it thinks or
    /// writes.
    pub doing: String,
    /// When that step began.
    pub since: Millis,
    /// When the agent last did something real: a step began or ended, words came, or its command
    /// used the computer.
    pub heard: Millis,
    /// When this run began.
    pub began: Millis,
    /// When the host last asked hoocode about it, and hoocode said that it runs. 0: not yet.
    pub checked: Millis,
    /// Why it may be stuck, in one sentence. Empty otherwise.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
}

/// How a running agent is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pulse {
    /// It did something just now.
    #[default]
    Working,
    /// Nothing new for a while, and hoocode says that it still runs: a long command says nothing.
    Quiet,
    /// It may be stuck: it doesn't answer, or nothing came for very long. The person looks; the
    /// host never stops it for this.
    Stuck,
}

/// Who started a task: the person, or the channel's agent on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartedBy {
    You,
    Agent,
}

impl Task {
    /// Still on the person's list: not closed.
    pub fn is_open(&self) -> bool {
        !self.closed
    }

    /// Nothing is left for the person to do or look at: closed, or done and seen.
    pub fn is_finished(&self) -> bool {
        self.closed || (self.state == TaskState::Done && self.seen)
    }
}

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    /// The person.
    You,
    /// The channel's coordinator.
    Coordinator,
    /// A task's worker (its hoocode session).
    Worker,
    /// A line the host writes about what happened ("Approved: npm test").
    #[default]
    Activity,
}

/// One message in a channel's feed or a task's thread.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub author: Author,
    pub text: String,
    pub at: Millis,
    /// In a channel feed: the task this message is about (drawn as a task card under it).
    #[serde(default)]
    pub task_id: Option<String>,
    /// In a channel feed: a task event (an ask, a result, a stop) drawn as an item with its
    /// actions. `text` is the item's words: the question, the result, or the reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<FeedItem>,
    /// Files the person sent with these words, as saved: relative to the channel folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<String>,
    /// An activity line about the agents' tool work: a command run, files changed, a plan step
    /// posted to the channel. The apps show it only with Settings › Agents › Show › Every step.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub step: bool,
    /// Files the agent made in the turn these words end (a task's worker, or the channel
    /// agent): drawn as attachments under the message. Relative to the channel folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<Document>,
    /// What else the line is, when it is more than words. `text` still says it in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
}

/// A line of a feed that is more than words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Note {
    /// The person started fresh, or went back to a checkpoint: the agent has `kept` things from
    /// above this line.
    Fresh {
        /// The checkpoint kept on the way, which Go back returns to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checkpoint_id: Option<String>,
        /// The checkpoint's name, when the person went back to one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        back: Option<String>,
        kept: u32,
    },
    /// The first line of a chat that carries on from a checkpoint of another one.
    Carry {
        from: String,
        name: String,
        count: u32,
    },
    /// A schedule, drawn as its card.
    Schedule { schedule_id: String },
    /// A chat can't do this: it offers to hand the words to a channel.
    Offer {
        channel_id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rule: Option<Rule>,
        /// Set once the person took it: "Moved to Garden".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        settled: Option<String>,
    },
    /// The person's words from the box under an artefact.
    About { artefact_id: String },
}

/// What a feed item is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    /// 🙋 A task (or the channel agent) waits on the person: the buttons are the options of the
    /// ask named by [`FeedItem::ask_id`] (the task's ask, or the channel's when the message has
    /// no `task_id`).
    Ask,
    /// ✅ The task is done: `text` is its result; Close, or reply to ask for a change.
    Result,
    /// ⏸️ The task stopped: `text` is why (`Failed: …` when it failed); Resume or Restart.
    Stop,
}

/// A task event in a channel's feed. The host edits the same message (same id) when the person
/// acts, so every copy settles together: `settled` is then the one line that stays, and the
/// item draws no actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedItem {
    pub kind: ItemKind,
    /// For [`ItemKind::Ask`]: the ask it shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask_id: Option<String>,
    /// For [`ItemKind::Result`]: the files the task made for the person.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<Document>,
    /// Set once acted on, such as "✓ You approved for this task".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled: Option<String>,
}

/// A file a task made, shown on its result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    /// Relative to the channel folder (absolute when the file is outside it).
    pub path: String,
    /// hoocode's kind for the file, as sent (such as `markdown`); `file` when hoocode gave none.
    #[serde(default)]
    pub kind: String,
    /// hoocode's title; the file name when it gave none.
    #[serde(default)]
    pub title: String,
}

/// Where a message lives.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Place {
    Channel(String),
    Task(String),
}

/// Everything a client draws.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub workstation: Option<Workstation>,
    pub groups: Vec<Group>,
    pub channels: Vec<Channel>,
    pub tasks: Vec<Task>,
    /// Channel feeds and task threads, oldest first. The host sends the latest 200 of each.
    pub messages: Vec<(Place, Vec<Message>)>,
    /// The host's settings.
    #[serde(default)]
    pub settings: crate::Settings,
    /// The models hoocode offers (empty until the host has asked it).
    #[serde(default)]
    pub models: Vec<crate::ModelChoice>,
    #[serde(default)]
    pub artefacts: Vec<Artefact>,
    #[serde(default)]
    pub schedules: Vec<Schedule>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_command_quotes_odd_paths() {
        let s = SessionRef {
            id: "abc".into(),
            cwd: "/Users/me/My Notes/hoomate/garden".into(),
            thread: String::new(),
        };
        assert_eq!(
            s.open_command(),
            "cd '/Users/me/My Notes/hoomate/garden' && hoocode --session abc"
        );
        let plain = SessionRef {
            id: "abc".into(),
            cwd: "/w/garden-plan".into(),
            thread: "th1".into(),
        };
        assert_eq!(
            plain.open_command(),
            "cd /w/garden-plan && hoocode --session abc"
        );
    }

    #[test]
    fn state_from_before_threads_still_reads() {
        let old: SessionRef = serde_json::from_str(r#"{"id":"abc","cwd":"/w"}"#).unwrap();
        assert_eq!(old.thread, "");
        let ch: Channel =
            serde_json::from_str(r#"{"id":"c1","group_id":"","name":"Home","folder":"/w"}"#)
                .unwrap();
        assert_eq!(ch.session, None);
    }

    #[test]
    fn place_round_trips() {
        let p = Place::Task("t1".into());
        let s = serde_json::to_string(&p).unwrap();
        assert_eq!(s, r#"{"kind":"task","id":"t1"}"#);
        assert_eq!(serde_json::from_str::<Place>(&s).unwrap(), p);
    }
}

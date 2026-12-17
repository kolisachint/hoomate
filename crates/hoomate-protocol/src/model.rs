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
}

/// Where a task stands: exactly four states. A Done task the person closed keeps `Done` and
/// sets [`Task::closed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    /// A worker is on it, or it waits in line for one ([`Task::queued`]).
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    /// The person.
    You,
    /// The channel's coordinator.
    Coordinator,
    /// A task's worker (its hoocode session).
    Worker,
    /// A line the host writes about what happened ("Approved: npm test").
    Activity,
}

/// One message in a channel's feed or a task's thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

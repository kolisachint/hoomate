//! The tree and what hangs off it. Every id is a short opaque string made by the host.

use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch.
pub type Millis = i64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workstation {
    pub id: String,
    /// The laptop's name as the person knows it, such as "MacBook Pro".
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub group_id: String,
    pub name: String,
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
}

/// Where a task stands, the four states of the Tasks list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    /// A worker is on it.
    Working,
    /// It waits on the person: a question to answer or a result to look at.
    NeedsYou,
    /// Blocked, or waiting on someone else.
    Stopped,
    /// Closed.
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
    /// Finished work to look over.
    Review,
}

/// The one question a task waits on. Answered with one of `options`, or in words with a reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub id: String,
    pub kind: AskKind,
    /// The question in one line, such as "Run `npm test` in konkan-trip?".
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_command_quotes_odd_paths() {
        let s = SessionRef {
            id: "abc".into(),
            cwd: "/Users/s/Cloud Notes/hoomate/konkan".into(),
            thread: String::new(),
        };
        assert_eq!(
            s.open_command(),
            "cd '/Users/s/Cloud Notes/hoomate/konkan' && hoocode --session abc"
        );
        let plain = SessionRef {
            id: "abc".into(),
            cwd: "/w/konkan-trip".into(),
            thread: "th1".into(),
        };
        assert_eq!(
            plain.open_command(),
            "cd /w/konkan-trip && hoocode --session abc"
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

//! The hoocode sessions behind channels and tasks.
//!
//! An [`Engine`] holds conversations: one per task (its worker) and one per channel (its
//! coordinator). Each conversation is one hoocode session that lives as long as its task or
//! channel. A message never starts a session of its own: [`Engine::send`] opens the session the
//! first time, reopens it after a restart (`thread/resume`), steers the turn that runs, or starts
//! the next turn in it. What the sessions do comes back as [`EngineEvent`]s on a channel the host
//! reads. Two engines:
//!
//! - [`hoocode::HoocodeEngine`]: the real one. One `hoocode app-server` process per channel
//!   folder (spawned on first use), one app-server thread per conversation. Approvals become
//!   the task's ask; the thread's ids become the conversation's [`SessionRef`].
//! - [`scripted::ScriptedEngine`]: a fake worker that walks a short script (read, ask to write,
//!   finish), for `hoomate host --demo` and the tests.
//!
//! Engine calls may block for a few seconds (starting hoocode); the host makes them from its own
//! engine thread, never from a client's.

pub mod appserver;
pub mod hoocode;
pub mod scripted;

use hoomate_protocol::{Ask, SessionRef};

/// What a worker did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineEvent {
    /// The worker's session exists (the task can show its open command).
    Started {
        task_id: String,
        session: SessionRef,
    },
    /// A finished message from the worker.
    Said { task_id: String, text: String },
    /// A step the worker took: a command run, files changed.
    Did { task_id: String, text: String },
    /// The worker waits on the person.
    Asks { task_id: String, ask: Ask },
    /// The ask was settled some other way (timed out, answered elsewhere).
    AskSettled { task_id: String, ask_id: String },
    /// The worker finished its turn: `Ok` when it completed, `Err(reason)` when it failed or was
    /// stopped.
    Finished {
        task_id: String,
        result: Result<(), String>,
    },
}

/// Why an engine call failed, in plain words for the task's thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineError(pub String);

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EngineError {}

/// Who a conversation is: a task's worker, or a channel's coordinator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Role {
    /// Does one task's work in the channel folder.
    #[default]
    Worker,
    /// Talks with the person in a channel, answers what it can, and hands real work to tasks.
    Coordinator,
}

/// One message for a conversation, with what the engine needs to find or reopen its session.
///
/// `task_id` names the conversation: a task id, or [`channel_key`] of a channel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskBrief {
    pub task_id: String,
    pub title: String,
    /// The channel's folder: the session's working directory.
    pub folder: String,
    /// The text of this turn: the person's words, with any context the host adds.
    pub prompt: String,
    pub role: Role,
    /// The app-server thread to reopen when the engine does not hold it (after a restart).
    pub resume: Option<String>,
}

/// The conversation key of a channel's coordinator.
pub fn channel_key(channel_id: &str) -> String {
    format!("{CHANNEL_PREFIX}{channel_id}")
}

/// The channel of a coordinator's conversation key; `None` for a task.
pub fn channel_of(key: &str) -> Option<&str> {
    key.strip_prefix(CHANNEL_PREFIX)
}

const CHANNEL_PREFIX: &str = "channel:";

/// What the engine says when the session it was asked to reopen is gone and it started a new one.
pub const REOPEN_FAILED: &str = "Could not reopen the earlier session, so this is a new one.";

pub trait Engine: Send {
    /// Sends one turn to a conversation: steers its running turn, or starts the next one. The
    /// first time, it opens the conversation's session (reopening `brief.resume` if given).
    fn send(&mut self, brief: TaskBrief) -> Result<(), EngineError>;
    fn answer(&mut self, task_id: &str, ask_id: &str, option_id: &str) -> Result<(), EngineError>;
    fn stop(&mut self, task_id: &str) -> Result<(), EngineError>;
    /// Lets go of a conversation's session: the next `send` without `resume` starts a new one.
    fn forget(&mut self, task_id: &str);
    /// Closes sessions that have sat idle for a while, to free memory and processes. The next
    /// `send` with `resume` reopens one. Called now and then, and after each command.
    fn close_idle(&mut self) {}
}

/// The answer buttons of an approval: the same three everywhere.
pub fn approval_options() -> Vec<hoomate_protocol::AskOption> {
    use hoomate_protocol::{AskOption, OptionStyle};
    vec![
        AskOption {
            id: APPROVE.into(),
            label: "Approve".into(),
            style: OptionStyle::Primary,
        },
        AskOption {
            id: APPROVE_TASK.into(),
            label: "Approve for this task".into(),
            style: OptionStyle::Default,
        },
        AskOption {
            id: DECLINE.into(),
            label: "Decline".into(),
            style: OptionStyle::Danger,
        },
    ]
}

pub const APPROVE: &str = "approve";
pub const APPROVE_TASK: &str = "approve_task";
pub const DECLINE: &str = "decline";

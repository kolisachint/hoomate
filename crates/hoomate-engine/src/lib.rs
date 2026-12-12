//! The workers behind tasks.
//!
//! An [`Engine`] starts a worker for a task, passes it the person's replies and answers, and
//! reports what the worker does as [`EngineEvent`]s on a channel the host reads. Two engines:
//!
//! - [`hoocode::HoocodeEngine`]: the real one. One `hoocode app-server` process per channel
//!   folder (spawned on first use), one app-server thread per task. Approvals become the
//!   task's ask; the thread's session id becomes the task's [`SessionRef`].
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

/// What a task's worker needs to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskBrief {
    pub task_id: String,
    pub title: String,
    /// The channel's folder: the worker's working directory.
    pub folder: String,
    /// The person's words that started the task.
    pub prompt: String,
}

pub trait Engine: Send {
    fn start(&mut self, brief: TaskBrief) -> Result<(), EngineError>;
    /// The person's reply: steers a running turn, or starts the next one.
    fn reply(&mut self, task_id: &str, text: &str) -> Result<(), EngineError>;
    fn answer(&mut self, task_id: &str, ask_id: &str, option_id: &str) -> Result<(), EngineError>;
    fn stop(&mut self, task_id: &str) -> Result<(), EngineError>;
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

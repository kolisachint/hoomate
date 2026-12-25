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
mod procs;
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
    /// A step the worker took: a command run, files changed. It goes to the task's activity,
    /// never to its checklist.
    Did { task_id: String, text: String },
    /// A step began, in the words [`EngineEvent::Did`] ends it with. Empty: the agent thinks or
    /// writes again.
    Doing { task_id: String, text: String },
    /// A sign of life that says nothing else. Not more than one in a while.
    Heard { task_id: String },
    /// What came of asking hoocode about a running turn (see [`Engine::check`]).
    Checked { task_id: String, alive: Alive },
    /// What the engine itself says about a session, in plain words: it could not reopen a
    /// session, hoocode reported an error. The person sees it
    /// whatever Settings › Agents › Show says, unlike [`EngineEvent::Did`].
    Note { task_id: String, text: String },
    /// The worker's own plan, whole: its to-do list in plain words, as it stands now. It
    /// replaces the task's checklist.
    Plan {
        task_id: String,
        steps: Vec<hoomate_protocol::Step>,
        /// The turn the plan belongs to (hoocode's `turnId`). A plan from another turn than the
        /// last one starts a new list; the host keeps the old one as history. Empty: unknown.
        turn: String,
        /// An earlier turn's plan sent again (hoocode replays them when a thread resumes), not
        /// the running turn's: it goes to the history and leaves the checklist alone.
        replay: bool,
    },
    /// Files the worker made for the person, for the task's result: hoocode's `resultFile` items,
    /// or the files it wrote. Paths are absolute; the host makes them relative to the channel.
    Wrote {
        task_id: String,
        files: Vec<hoomate_protocol::Document>,
        /// These are `resultFile` items: every file that a `Write` or `Edit` changed in the turn
        /// and that is still there, code too, with a kind and a title. Not those of the shell.
        chosen: bool,
    },
    /// The worker waits on the person.
    Asks { task_id: String, ask: Ask },
    /// A channel agent called one of hoomate's own tools ([`channel_tools`]). The turn waits until
    /// the host answers with [`Engine::tool_result`].
    ToolCall {
        task_id: String,
        call_id: String,
        tool: String,
        arguments: serde_json::Value,
    },
    /// The turn's folder can't be opened: the system refuses it. `ran`: the turn was at work, and it
    /// was stopped.
    NoAccess {
        task_id: String,
        folder: String,
        ran: bool,
    },
    /// The ask was settled some other way (timed out, answered elsewhere).
    AskSettled { task_id: String, ask_id: String },
    /// The worker finished its turn: `Ok` when it completed, `Err(reason)` when it failed or was
    /// stopped.
    Finished {
        task_id: String,
        result: Result<(), String>,
    },
}

/// How a running turn is, when asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alive {
    /// hoocode runs it, and its command uses the computer.
    Busy,
    /// hoocode runs it.
    Runs,
    /// hoocode answers, and says that nothing runs.
    Idle,
    /// hoocode doesn't answer.
    Silent,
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
    /// Talks with the person in a chat: answers, and writes files in the chat's own folder.
    Chat,
}

/// One message for a conversation, with what the engine needs to find or reopen its session.
///
/// `task_id` names the conversation: a task id, or [`channel_key`] of a channel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskBrief {
    pub task_id: String,
    pub title: String,
    /// The session's working directory, absolute: the task's own folder, else its channel's.
    pub folder: String,
    /// The text of this turn: the person's words, with any context the host adds.
    pub prompt: String,
    pub role: Role,
    /// The app-server thread to reopen when the engine does not hold it (after a restart).
    pub resume: Option<String>,
    /// Model, effort and approvals from Settings (the channel's own, else the host's). They
    /// apply when the session starts or reopens.
    pub settings: hoomate_protocol::Resolved,
    /// Stop the running step and go on with this text instead of waiting for the step to end.
    pub instead: bool,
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

/// The line of a channel agent's context when the person chose "Just answer".
pub const ANSWER_ONLY: &str = "Answer this yourself: do not start a task.";
/// The line of a channel agent's context when tasks may not start without asking.
pub const ASK_FIRST: &str = "Before you start a task, ask the person with your question tool \
whether to start one: offer \"Start a task\" and \"Just answer\".";

/// What the engine says when the session it was asked to reopen is gone and it started a new one.
pub const REOPEN_FAILED: &str = "Could not reopen the earlier session, so this is a new one.";

pub trait Engine: Send {
    /// Sends one turn to a conversation: steers its running turn, or starts the next one. The
    /// first time, it opens the conversation's session (reopening `brief.resume` if given).
    fn send(&mut self, brief: TaskBrief) -> Result<(), EngineError>;
    fn answer(&mut self, task_id: &str, ask_id: &str, option_id: &str) -> Result<(), EngineError>;
    /// Answers a question ask in the person's own words. Approvals take no words.
    fn answer_text(&mut self, task_id: &str, ask_id: &str, text: &str) -> Result<(), EngineError> {
        let _ = (task_id, ask_id, text);
        Err(EngineError("this question takes one of its answers".into()))
    }
    /// Answers a [`EngineEvent::ToolCall`]: what the tool did, in words for the agent.
    fn tool_result(
        &mut self,
        task_id: &str,
        call_id: &str,
        text: &str,
        success: bool,
    ) -> Result<(), EngineError>;
    fn stop(&mut self, task_id: &str) -> Result<(), EngineError>;
    /// Lets go of a conversation's session: the next `send` without `resume` starts a new one.
    fn forget(&mut self, task_id: &str);
    /// Asks hoocode how a running turn is; the answer comes as [`EngineEvent::Checked`].
    fn check(&mut self, _task_id: &str) {}
    /// Closes sessions that have sat idle for a while, to free memory and processes, and looks at
    /// the turns that say nothing ([`Engine::check`]). The next `send` with `resume` reopens a
    /// session. Called now and then, and after each command.
    fn close_idle(&mut self) {}
    /// How long a session may sit idle before [`Engine::close_idle`] closes it (Settings >
    /// Agents).
    fn set_idle_after(&mut self, _idle: std::time::Duration) {}
    /// The models hoocode offers, asked of the server that runs in `folder`. Empty when it
    /// cannot say.
    fn models(&mut self, _folder: &str) -> Vec<hoomate_protocol::ModelChoice> {
        Vec::new()
    }
    /// The version of hoocode last started, such as "1.0.14". `None` before the first start.
    fn hoocode_version(&self) -> Option<String> {
        None
    }
    /// Why hoocode could not start the last time, in one sentence; `None` when it did.
    fn trouble(&self) -> Option<String> {
        None
    }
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

/// hoomate's own tools, which a channel agent calls instead of writing markup.
pub mod tools {
    pub const TASK_START: &str = "task_start";
    pub const TASK_LOOK: &str = "task_look";
    pub const TASK_MESSAGE: &str = "task_message";
    pub const TASK_STOP: &str = "task_stop";
    pub const TASK_RENAME: &str = "task_rename";
    pub const CHANNEL_POST: &str = "channel_post";
    pub const OFFER_CHANNEL: &str = "offer_channel";
}

/// The one tool of a chat's agent, in hoocode's shape.
pub fn chat_tools() -> serde_json::Value {
    use serde_json::json;
    json!([{
        "name": tools::OFFER_CHANNEL,
        "description": "Offer to hand this to a channel, where an agent can do it. Call it when \
            the person wants something done that is more than an answer or a file you can write \
            here: running commands, changing a project, sending, booking or buying something, or \
            work that takes many steps or repeats. The person sees a button; end your turn after \
            it, without other words.",
        "inputSchema": {
            "type": "object",
            "properties": {"work": {"type": "string", "description": "What is to be done, in the person's words."}},
            "required": ["work"],
            "additionalProperties": false,
        },
    }])
}

/// The tools a channel agent gets (`dynamicTools` on its thread), in hoocode's shape.
pub fn channel_tools() -> serde_json::Value {
    use serde_json::json;
    let s = |props: serde_json::Value, required: &[&str]| json!({"type": "object", "properties": props, "required": required, "additionalProperties": false});
    let text = |d: &str| json!({"type": "string", "description": d});
    json!([
        {
            "name": tools::TASK_START,
            "description": "Start a task: a worker that does real work in this channel's folder \
                (changing files, research over many steps, anything that runs a while). It answers \
                with the new task's id. Its questions and its result reach the person in the \
                channel, not you. When the work is in another folder (the person names a project \
                or a path such as ~/github/app), pass that folder's absolute path as folder, and \
                write absolute paths in the brief. Tasks run side by side. When this one needs what \
                another task of this channel is still making, give that task's id in after: it \
                then starts by itself when that one is done. Leave after out otherwise.",
            "inputSchema": s(json!({
                "title": text("A short title, a few plain words."),
                "brief": text("Everything the worker needs to know to do it, with absolute paths."),
                "folder": text("Optional: the absolute path of the folder the work is in, when it \
                    is not this channel's folder. ~ means the home folder."),
                "after": {"type": "array", "items": {"type": "string"}, "description":
                    "Optional: ids of tasks that have to be done before this one can start."},
            }), &["title", "brief"]),
        },
        {
            "name": tools::TASK_LOOK,
            "description": "Look at one task as it stands now: its plan, what it did last, what \
                it said, what it waits for. Use it when the list in the message is not enough, \
                or to see a task you started in this same turn.",
            "inputSchema": s(json!({"task_id": text("The task's id.")}), &["task_id"]),
        },
        {
            "name": tools::TASK_MESSAGE,
            "description": "Pass something the person said on to a task that is already open, \
                instead of starting a new one.",
            "inputSchema": s(json!({
                "task_id": text("The task's id."),
                "text": text("What the worker needs to know."),
            }), &["task_id", "text"]),
        },
        {
            "name": tools::TASK_STOP,
            "description": "Stop a running task, when the person asks.",
            "inputSchema": s(json!({"task_id": text("The task's id.")}), &["task_id"]),
        },
        {
            "name": tools::TASK_RENAME,
            "description": "Give a task a better title.",
            "inputSchema": s(json!({
                "task_id": text("The task's id."),
                "title": text("The new title."),
            }), &["task_id", "title"]),
        },
        {
            "name": tools::CHANNEL_POST,
            "description": "Post a short note in the channel's feed while you keep working. \
                Your final answer is posted anyway; use this only for something the person \
                should see sooner.",
            "inputSchema": s(json!({"text": text("The note, in a sentence or two.")}), &["text"]),
        },
    ])
}
pub const APPROVE_TASK: &str = "approve_task";
pub const DECLINE: &str = "decline";

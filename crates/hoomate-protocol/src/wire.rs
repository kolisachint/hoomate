//! Messages on the wire.

use serde::{Deserialize, Serialize};

use crate::model::{Channel, Group, Message, Place, Snapshot, Task, Workstation};
use crate::settings::{ModelChoice, Settings};

/// Client to host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// First message on a connection.
    Hello {
        protocol: u32,
        token: String,
        /// "hoomate-desktop 0.1.0 (macOS)", for the host's log.
        client: String,
    },
    /// Say something in a channel: the channel agent answers it or starts a task. With
    /// `task_id` the words go straight to that task (Reply on a task item).
    Ask {
        channel_id: String,
        text: String,
        #[serde(default)]
        task_id: Option<String>,
        /// The composer's override: let the agent decide, just answer, or start a task.
        #[serde(default, skip_serializing_if = "AskMode::is_auto")]
        mode: AskMode,
        /// Files sent with the words. The host saves them in the channel's folder.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
    },
    /// Reply in a task's thread: the worker gets it as the next turn.
    Reply {
        task_id: String,
        text: String,
        /// Files sent with the words. The host saves them in the channel's folder.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
    },
    /// Press an answer button on a task's ask.
    Answer {
        task_id: String,
        ask_id: String,
        option_id: String,
    },
    /// Answer the channel agent's own question.
    AnswerChannel {
        channel_id: String,
        ask_id: String,
        option_id: String,
    },
    /// Close a task: the person has looked it over.
    Close {
        task_id: String,
    },
    /// Put a closed task back on the list.
    Reopen {
        task_id: String,
    },
    /// Stop a task's worker.
    Stop {
        task_id: String,
    },
    /// Go on with a stopped task in the same session.
    Resume {
        task_id: String,
    },
    /// Start a stopped task over in a new session, from its first brief.
    Restart {
        task_id: String,
    },
    /// Add a channel under a group: by `group_id` (the apps), or by the group's name, made when
    /// missing (the CLI).
    AddChannel {
        #[serde(default)]
        group: String,
        name: String,
        /// The worker's folder. None: the host makes one under `~/.hoomate/channels`.
        #[serde(default)]
        folder: Option<String>,
        /// The channel's emoji; empty draws 📁.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        emoji: String,
        /// One line under the channel's name.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        description: String,
        /// The group's emoji, used when the group is made for this channel; empty draws 🗂️.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        group_emoji: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group_id: Option<String>,
    },
    /// Move a group to `to_index` among the groups the sidebar shows.
    MoveGroup {
        group_id: String,
        to_index: u32,
    },
    /// Move a channel into `group_id`, at `to_index` among that group's channels.
    MoveChannel {
        channel_id: String,
        group_id: String,
        to_index: u32,
    },
    /// Rename a task. The agent never renames it again ([`Task::named_by_you`]).
    RenameTask {
        task_id: String,
        title: String,
    },
    /// Replace the host's settings (Settings > Agents, Approvals, phone alerts).
    SetSettings {
        settings: Settings,
    },
    /// Add an empty group, with an emoji if given.
    AddGroup {
        name: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        emoji: String,
    },
    /// Rename a group, change its emoji, or archive or restore it. The host takes `name`,
    /// `emoji` and `archived`.
    EditGroup {
        group: Group,
    },
    /// Change a channel from Settings. The host takes `name`, `group_id`, `emoji`,
    /// `description`, `folder`, `model`, `effort`, `approvals` and `archived`, and keeps the
    /// rest. Archiving is refused while one of its tasks is working.
    EditChannel {
        channel: Box<Channel>,
    },
    /// Read the channel's standing instructions (its folder's AGENTS.md). The host answers this
    /// client alone with [`HostMessage::Instructions`].
    ReadInstructions {
        channel_id: String,
    },
    /// Write the channel's AGENTS.md.
    WriteInstructions {
        channel_id: String,
        text: String,
    },
    /// Read a document in a channel's folder (a result file). The host answers this client only,
    /// with [`HostMessage::Document`] or [`HostMessage::DocumentRefused`].
    OpenDocument {
        channel_id: String,
        /// Relative to the channel folder.
        path: String,
    },
    Ping,
}

/// A file sent with a message: the name it had where the person picked it, and its bytes in
/// base64.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub data: String,
}

/// What the composer asks of the channel agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskMode {
    /// The agent answers short things and starts a task for real work.
    #[default]
    Auto,
    /// Answer in the channel; start no task.
    Answer,
    /// Start a task for this.
    Task,
}

impl AskMode {
    pub fn is_auto(&self) -> bool {
        *self == AskMode::Auto
    }
}

/// Host to client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostMessage {
    Welcome {
        protocol: u32,
        host: String,
        rev: u64,
        snapshot: Snapshot,
    },
    /// One change, `rev` one more than the last.
    Changed {
        rev: u64,
        change: Change,
    },
    /// A request was refused; the text says why in plain words.
    Refused {
        reason: String,
    },
    /// A channel's standing instructions, for the client that asked.
    Instructions {
        channel_id: String,
        /// The file they are in.
        path: String,
        text: String,
    },
    /// The text of a document a client opened. Sent to that client only.
    Document {
        channel_id: String,
        path: String,
        text: String,
        /// For a picture: its bytes, base64, and `text` is empty. Older hosts never send it.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        picture: String,
    },
    /// A document could not be opened; the reason is in plain words. Sent to that client only.
    DocumentRefused {
        channel_id: String,
        path: String,
        reason: String,
    },
    Pong,
}

/// One change to the tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Workstation {
        workstation: Workstation,
    },
    Group {
        group: Group,
    },
    Channel {
        channel: Channel,
    },
    Task {
        task: Task,
    },
    Message {
        place: Place,
        message: Message,
    },
    Settings {
        settings: Settings,
    },
    Models {
        models: Vec<ModelChoice>,
    },
    /// The order of the groups, and of the channels (ids). An empty list leaves that order as
    /// it is; ids a list leaves out keep their order after the listed ones.
    Order {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        groups: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        channels: Vec<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_messages_are_tagged() {
        let m = ClientMessage::Answer {
            task_id: "t".into(),
            ask_id: "a".into(),
            option_id: "approve".into(),
        };
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["type"], "answer");
        assert_eq!(serde_json::from_value::<ClientMessage>(v).unwrap(), m);
    }

    #[test]
    fn ask_task_id_is_optional() {
        let m: ClientMessage =
            serde_json::from_str(r#"{"type":"ask","channel_id":"c","text":"hi"}"#).unwrap();
        assert_eq!(
            m,
            ClientMessage::Ask {
                channel_id: "c".into(),
                text: "hi".into(),
                task_id: None,
                mode: AskMode::Auto,
                attachments: Vec::new(),
            }
        );
        // No files: the field stays off the wire, so an older host reads it as before.
        let v = serde_json::to_value(&m).unwrap();
        assert!(v.get("attachments").is_none());
        let m: ClientMessage =
            serde_json::from_str(r#"{"type":"ask","channel_id":"c","text":"hi","mode":"task"}"#)
                .unwrap();
        assert!(matches!(
            m,
            ClientMessage::Ask {
                mode: AskMode::Task,
                ..
            }
        ));
    }

    #[test]
    fn files_ride_with_a_reply() {
        let m = ClientMessage::Reply {
            task_id: "t".into(),
            text: "See this".into(),
            attachments: vec![Attachment {
                name: "plan.pdf".into(),
                data: "aGk=".into(),
            }],
        };
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["attachments"][0]["name"], "plan.pdf");
        assert_eq!(serde_json::from_value::<ClientMessage>(v).unwrap(), m);
        let old: ClientMessage =
            serde_json::from_str(r#"{"type":"reply","task_id":"t","text":"hi"}"#).unwrap();
        assert!(matches!(old, ClientMessage::Reply { attachments, .. } if attachments.is_empty()));
    }

    #[test]
    fn documents_round_trip() {
        let m: ClientMessage = serde_json::from_str(
            r#"{"type":"open_document","channel_id":"c","path":"notes/plan.md"}"#,
        )
        .unwrap();
        assert_eq!(
            m,
            ClientMessage::OpenDocument {
                channel_id: "c".into(),
                path: "notes/plan.md".into()
            }
        );
        let h = HostMessage::Document {
            channel_id: "c".into(),
            path: "plan.md".into(),
            text: "# Plan".into(),
            picture: String::new(),
        };
        let v = serde_json::to_value(&h).unwrap();
        assert_eq!(v["type"], "document");
        // Text alone, as older apps read it.
        assert!(v.get("picture").is_none());
        assert_eq!(serde_json::from_value::<HostMessage>(v).unwrap(), h);
    }
}

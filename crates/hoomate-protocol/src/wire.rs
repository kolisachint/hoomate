//! Messages on the wire.

use serde::{Deserialize, Serialize};

use crate::model::{Channel, Group, Message, Place, Snapshot, Task, Workstation};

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
    /// Ask in a channel: the coordinator starts a task for it (or passes it to the task the
    /// person names with `task_id`).
    Ask {
        channel_id: String,
        text: String,
        #[serde(default)]
        task_id: Option<String>,
    },
    /// Reply in a task's thread: the worker gets it as the next turn.
    Reply {
        task_id: String,
        text: String,
    },
    /// Press an answer button on a task's ask.
    Answer {
        task_id: String,
        ask_id: String,
        option_id: String,
    },
    /// Close a task (the person's word that it is done).
    MarkDone {
        task_id: String,
    },
    /// Stop a task's worker.
    Stop {
        task_id: String,
    },
    /// Add a channel under a group (the group is made when missing).
    AddChannel {
        group: String,
        name: String,
        /// The worker's folder. None: the host makes one under `~/.hoomate/channels`.
        #[serde(default)]
        folder: Option<String>,
    },
    Ping,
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
    Pong,
}

/// One change to the tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Workstation { workstation: Workstation },
    Group { group: Group },
    Channel { channel: Channel },
    Task { task: Task },
    Message { place: Place, message: Message },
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
                task_id: None
            }
        );
    }
}

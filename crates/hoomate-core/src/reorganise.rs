//! Reorganising the tree: what a row's menu offers, and the request each action sends.
//!
//! - A group can be added, renamed, given an emoji, moved up or down, and removed only while it
//!   holds no channel that is not archived. A removed group is archived: Settings › Channels
//!   lists it to restore.
//! - A channel can be renamed (its folder keeps its name), given an emoji, moved within its group
//!   or into another, archived (not while one of its tasks works) and deleted. A chat has the same
//!   lines, without the groups, and can become a channel. General stays where it is.
//! - A task can be renamed, repeated on a schedule and dropped. It does not move between channels.
//! - An artefact can be renamed, moved, pinned and removed.
//! - What can be taken back offers Undo ([`undo`]).
//!
//! Every app (GPUI and the iPhone app through `hoomate-ffi`) builds its menus, its drag and drop
//! and its checks from here, and the host checks the same rules again.

use hoomate_protocol::{Author, ClientMessage, ContextKind, Place, TaskState};

use crate::Workspace;
use crate::artefacts::FileKind;
use crate::words::count_of;

/// The longest name, in characters.
pub const MAX_NAME: usize = 80;

/// Emoji offered in the picker grid. Any other emoji can be typed in the picker's field.
pub const EMOJI: &[&str] = &[
    "📁",
    "🏠",
    "💼",
    "🧑‍💻",
    "🛠️",
    "📦",
    "🚀",
    "🧪",
    "📝",
    "📚",
    "🎓",
    "💡",
    "📊",
    "💰",
    "🧾",
    "🏦",
    "🛒",
    "🍳",
    "🌱",
    "🌻",
    "🐶",
    "🏃",
    "🧘",
    "❤️",
    "👪",
    "✈️",
    "🗺️",
    "🚗",
    "🎵",
    "🎨",
    "📷",
    "🎮",
    "⚽",
    "🏡",
    "🔧",
    "🧹",
    "📅",
    "⭐",
    "🔥",
    "🌙",
];

/// A thing with a menu. A chat is a [`Node::Channel`] too: it has the same lines in the same order,
/// without those about groups.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Node {
    Group(String),
    Channel(String),
    Task(String),
    Artefact(String),
    Checkpoint {
        channel: String,
        id: String,
    },
    /// Something the person said and its answer, in a chat's or channel's context.
    Talk {
        channel: String,
        id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Rename,
    ChangeEmoji,
    /// Open the new-channel sheet with this group picked.
    NewChannel,
    /// Open the channel's (or chat's) settings.
    Settings,
    MoveUp,
    MoveDown,
    /// Pick a group for a channel, or a channel for an artefact.
    MoveTo,
    /// Remove an empty group.
    Remove,
    Archive,
    Delete,
    StartFresh,
    /// Open what the agent remembers.
    Context,
    SaveCheckpoint,
    /// Open the channel's artefacts.
    Artefacts,
    /// Turn a chat into a channel.
    MakeChannel,
    Stop,
    Resume,
    /// Ask hoocode how it is.
    Check,
    /// Start a task over in a new session.
    Restart,
    /// Open the schedule form with the task's words.
    Repeat,
    /// Copy the line that opens the task's session in hoocode.
    CopySession,
    /// Put a stopped task away.
    Drop,
    Pin,
    Unpin,
    /// Take it out of the context, or put it back.
    Forget,
    PutBack,
    /// Open the task that made an artefact.
    OpenTask,
    CopyText,
    /// Save an artefact as a file where the person picks.
    SaveCopy,
    /// Hand an artefact to another app or person, the device's own way.
    Share,
    RemoveArtefact,
    GoBack,
    /// Start a chat from a checkpoint.
    Branch,
    DeleteCheckpoint,
}

/// One line of a menu. A disabled line says why in `why`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub action: Action,
    pub label: String,
    pub enabled: bool,
    pub why: Option<String>,
    /// A thin line goes above this one.
    pub line_above: bool,
    /// It removes, deletes or drops: drawn in red.
    pub danger: bool,
}

fn item(action: Action, label: &str, refusal: Option<String>) -> MenuItem {
    MenuItem {
        action,
        label: label.to_string(),
        enabled: refusal.is_none(),
        why: refusal,
        line_above: false,
        danger: matches!(
            action,
            Action::Remove
                | Action::Delete
                | Action::Drop
                | Action::RemoveArtefact
                | Action::DeleteCheckpoint
        ),
    }
}

fn above(mut m: MenuItem) -> MenuItem {
    m.line_above = true;
    m
}

/// The menu of a thing, top down. Empty for what has none.
pub fn menu(ws: &Workspace, node: &Node) -> Vec<MenuItem> {
    let at_edge = |pos: Option<(usize, usize)>, down: bool| match pos {
        Some((i, n)) if (!down && i > 0) || (down && i + 1 < n) => None,
        _ => Some(if down {
            "It is already at the bottom.".to_string()
        } else {
            "It is already at the top.".to_string()
        }),
    };
    match node {
        Node::Group(g) if ws.group(g).is_some_and(|g| !g.archived) => {
            let pos = group_position(ws, g);
            let in_use = group_in_use(ws, g);
            let remove = if in_use.is_some() {
                "Remove group (move its channels first)"
            } else {
                "Remove group"
            };
            vec![
                item(Action::NewChannel, "New channel here", None),
                item(Action::Rename, "Rename", None),
                item(Action::ChangeEmoji, "Change emoji", None),
                above(item(Action::MoveUp, "Move up", at_edge(pos, false))),
                item(Action::MoveDown, "Move down", at_edge(pos, true)),
                above(item(Action::Remove, remove, in_use)),
            ]
        }
        Node::Channel(id) if ws.is_live(id) => {
            let Some(c) = ws.channel(id) else {
                return vec![];
            };
            let word = if c.chat { "chat" } else { "channel" };
            let fresh = c.context.items.iter().all(|i| i.pinned);
            let mut m = vec![
                item(
                    Action::StartFresh,
                    "Start fresh",
                    fresh.then(|| "It is already fresh.".to_string()),
                ),
                item(Action::Context, "Context and checkpoints", None),
                item(
                    Action::SaveCheckpoint,
                    "Save a checkpoint",
                    c.context
                        .items
                        .is_empty()
                        .then(|| "There is nothing to save yet.".to_string()),
                ),
                above(item(Action::Artefacts, "Artefacts", None)),
                item(
                    Action::Settings,
                    if c.chat {
                        "Chat settings"
                    } else {
                        "Channel settings"
                    },
                    None,
                ),
                item(Action::Rename, "Rename", None),
            ];
            if c.chat {
                m.push(item(Action::MakeChannel, "Make it a channel…", None));
            } else {
                m.push(item(Action::ChangeEmoji, "Change emoji", None));
            }
            if c.home {
                return m;
            }
            if !c.chat {
                let pos = channel_position(ws, id);
                m.push(item(Action::MoveUp, "Move up", at_edge(pos, false)));
                m.push(item(Action::MoveDown, "Move down", at_edge(pos, true)));
                if other_groups(ws, id).next().is_some() {
                    m.push(item(Action::MoveTo, "Move to a group…", None));
                }
            }
            m.push(above(item(
                Action::Archive,
                &format!("Archive {word}"),
                task_running(ws, id),
            )));
            m.push(item(Action::Delete, &format!("Delete {word}"), None));
            m
        }
        Node::Task(t) => {
            let Some(task) = ws.task(t) else {
                return vec![];
            };
            let mut m = Vec::new();
            match task.state {
                TaskState::Working | TaskState::NeedsYou if !task.closed => {
                    if task.state == TaskState::Working && !task.queued {
                        m.push(item(Action::Check, "Check on it", None));
                    }
                    m.push(item(Action::Stop, "Stop", None));
                }
                TaskState::Stopped => m.push(item(Action::Resume, "Resume", None)),
                _ => {}
            }
            m.extend(context_lines(ws, &task.channel_id, t));
            m.push(item(Action::Repeat, "Repeat on a schedule…", None));
            m.push(item(Action::Rename, "Rename", None));
            m.push(item(Action::Restart, "Start again in a new session", None));
            m.push(item(
                Action::CopySession,
                "Copy session line",
                task.session
                    .is_none()
                    .then(|| "The task has no session yet.".to_string()),
            ));
            if task.state == TaskState::Stopped && !task.closed {
                m.push(above(item(Action::Drop, "Drop it", None)));
            }
            m
        }
        Node::Artefact(a) => {
            let Some(a) = ws.artefact(a).filter(|a| a.removed_at.is_none()) else {
                return vec![];
            };
            let mut m = Vec::new();
            if a.task_id
                .as_deref()
                .and_then(|t| ws.task(t))
                .is_some_and(|t| ws.is_live(&t.channel_id))
            {
                m.push(item(Action::OpenTask, "Open its task", None));
            }
            m.push(item(Action::Rename, "Rename", None));
            m.push(item(Action::MoveTo, "Move to a channel…", None));
            if ws.is_live(&a.channel_id) {
                let name = ws
                    .channel(&a.channel_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                m.push(if is_pinned(ws, &a.channel_id, &a.id) {
                    item(Action::Unpin, &format!("Unpin from {name}"), None)
                } else {
                    item(Action::Pin, &format!("Pin in {name}"), None)
                });
            }
            if !matches!(FileKind::of(&a.path), FileKind::Picture | FileKind::Video) {
                m.push(item(Action::CopyText, "Copy the text", None));
            }
            m.push(above(item(Action::SaveCopy, "Save a copy…", None)));
            m.push(item(Action::Share, "Share…", None));
            m.push(above(item(Action::RemoveArtefact, "Remove", None)));
            m
        }
        Node::Checkpoint { channel, id } => {
            let there = ws
                .channel(channel)
                .is_some_and(|c| c.context.checkpoints.iter().any(|p| p.id == *id));
            if !there {
                return vec![];
            }
            vec![
                item(Action::GoBack, "Go back to this", None),
                item(Action::Branch, "New chat from here", None),
                item(Action::Rename, "Rename", None),
                above(item(Action::DeleteCheckpoint, "Delete checkpoint", None)),
            ]
        }
        Node::Talk { channel, id } => {
            let mut m = context_lines(ws, channel, id);
            m.push(above(item(Action::CopyText, "Copy the answer", None)));
            m
        }
        _ => vec![],
    }
}

/// The words "Copy the answer" puts on the clipboard: what the agent said after the question.
pub fn answer_text(ws: &Workspace, channel: &str, question: &str) -> Option<String> {
    let list = ws.messages(&Place::Channel(channel.to_string()));
    let at = list.iter().position(|m| m.id == question)?;
    let words: Vec<String> = list[at + 1..]
        .iter()
        .take_while(|m| m.author != Author::You)
        .filter(|m| m.author == Author::Coordinator && !m.step && !m.text.is_empty())
        .map(|m| crate::shown::text(ws, m).into_owned())
        .collect();
    (!words.is_empty()).then(|| words.join("\n\n"))
}

fn is_pinned(ws: &Workspace, channel: &str, id: &str) -> bool {
    ws.channel(channel)
        .and_then(|c| c.context.find(id))
        .is_some_and(|i| i.pinned)
}

/// Pin or Unpin, and Remove from context or Put back.
fn context_lines(ws: &Workspace, channel: &str, id: &str) -> Vec<MenuItem> {
    let found = ws.channel(channel).and_then(|c| c.context.find(id));
    vec![
        if found.is_some_and(|i| i.pinned) {
            item(Action::Unpin, "Unpin", None)
        } else {
            item(Action::Pin, "Pin, keep it in context", None)
        },
        if found.is_some() {
            item(Action::Forget, "Remove from context", None)
        } else {
            item(Action::PutBack, "Put back in context", None)
        },
    ]
}

/// The request a menu line sends at once, or `None` for a line that opens something first
/// (Rename, Move to, Settings and the like) or is off.
pub fn request(ws: &Workspace, node: &Node, line: &MenuItem) -> Option<ClientMessage> {
    if !line.enabled {
        return None;
    }
    use Action as A;
    Some(match (line.action, node) {
        (A::MoveUp, _) => return move_step(ws, node, false),
        (A::MoveDown, _) => return move_step(ws, node, true),
        (A::Remove | A::Archive, _) => return remove(ws, node),
        (A::Delete, Node::Channel(c)) => ClientMessage::Delete {
            channel_id: c.clone(),
        },
        (A::StartFresh, Node::Channel(c)) => ClientMessage::StartFresh {
            channel_id: c.clone(),
        },
        (A::SaveCheckpoint, Node::Channel(c)) => ClientMessage::SaveCheckpoint {
            channel_id: c.clone(),
            name: String::new(),
        },
        (A::Stop, Node::Task(t)) => ClientMessage::Stop { task_id: t.clone() },
        (A::Resume, Node::Task(t)) => ClientMessage::Resume { task_id: t.clone() },
        (A::Check, Node::Task(t)) => ClientMessage::Check { task_id: t.clone() },
        (A::Restart, Node::Task(t)) => ClientMessage::Restart { task_id: t.clone() },
        (A::Drop, Node::Task(t)) => ClientMessage::Close { task_id: t.clone() },
        (A::Pin | A::Unpin, _) => {
            let (channel_id, kind, id) = in_context(ws, node)?;
            ClientMessage::Pin {
                channel_id,
                kind,
                id,
                on: line.action == A::Pin,
            }
        }
        (A::Forget | A::PutBack, _) => {
            let (channel_id, kind, id) = in_context(ws, node)?;
            ClientMessage::Remember {
                channel_id,
                kind,
                id,
                on: line.action == A::PutBack,
            }
        }
        (A::RemoveArtefact, Node::Artefact(a)) => ClientMessage::RemoveArtefact {
            artefact_id: a.clone(),
        },
        (A::GoBack, Node::Checkpoint { channel, id }) => ClientMessage::GoBack {
            channel_id: channel.clone(),
            checkpoint_id: id.clone(),
        },
        (A::DeleteCheckpoint, Node::Checkpoint { channel, id }) => {
            ClientMessage::DeleteCheckpoint {
                channel_id: channel.clone(),
                checkpoint_id: id.clone(),
            }
        }
        _ => return None,
    })
}

/// Where a thing sits in a context: its channel, kind and id.
pub fn in_context(ws: &Workspace, node: &Node) -> Option<(String, ContextKind, String)> {
    match node {
        Node::Task(t) => Some((ws.task(t)?.channel_id.clone(), ContextKind::Task, t.clone())),
        Node::Artefact(a) => Some((
            ws.artefact(a)?.channel_id.clone(),
            ContextKind::Artefact,
            a.clone(),
        )),
        Node::Talk { channel, id } => Some((channel.clone(), ContextKind::Talk, id.clone())),
        _ => None,
    }
}

/// What "Move to…" offers: the groups for a channel, or the channels and the newest chats for an
/// artefact. Id, words, and whether it is there now.
pub fn move_targets(ws: &Workspace, node: &Node) -> Vec<(String, String, bool)> {
    match node {
        Node::Channel(c) => {
            let own = ws.channel(c).map(|c| c.group_id.clone());
            ws.live_groups()
                .map(|g| {
                    (
                        g.id.clone(),
                        format!("{} {}", Workspace::group_emoji(g), g.name),
                        own.as_ref() == Some(&g.id),
                    )
                })
                .collect()
        }
        Node::Artefact(a) => {
            let own = ws.artefact(a).map(|a| a.channel_id.clone());
            ws.work_channels()
                .into_iter()
                .chain(ws.chats().into_iter().take(5))
                .map(|c| {
                    (
                        c.id.clone(),
                        crate::words::channel_name(c),
                        own.as_ref() == Some(&c.id),
                    )
                })
                .collect()
        }
        _ => vec![],
    }
}

/// The request for the target the person picked in "Move to…".
pub fn move_to(ws: &Workspace, node: &Node, target: &str) -> Option<ClientMessage> {
    match node {
        Node::Channel(c) => move_to_group(ws, c, target),
        Node::Artefact(a) => {
            let now = ws.artefact(a)?;
            (now.channel_id != target && ws.is_live(target)).then(|| ClientMessage::MoveArtefact {
                artefact_id: a.clone(),
                channel_id: target.into(),
            })
        }
        _ => None,
    }
}

/// What to say once `m` is sent, and the request that takes it back, when there is one. Read it
/// before sending: it is about how things stand now.
pub fn undo(ws: &Workspace, m: &ClientMessage) -> Option<(String, ClientMessage)> {
    let channel_name = |id: &str| ws.channel(id).map(|c| c.name.clone());
    let task_title = |id: &str| ws.task(id).map(|t| t.title.clone());
    let artefact_name = |id: &str| ws.artefact(id).map(|a| crate::document::file_name(&a.path));
    let context = |words: String, id: &str| {
        Some((
            words,
            ClientMessage::UndoContext {
                channel_id: id.to_string(),
            },
        ))
    };
    match m {
        ClientMessage::EditChannel { channel } if channel.archived => {
            let old = ws.channel(&channel.id).filter(|c| !c.archived)?;
            Some((
                format!("Archived {}.", old.name),
                ClientMessage::EditChannel {
                    channel: Box::new(old.clone()),
                },
            ))
        }
        ClientMessage::EditGroup { group } if group.archived => {
            let old = ws.group(&group.id).filter(|g| !g.archived)?;
            Some((
                format!("Removed {}.", old.name),
                ClientMessage::EditGroup { group: old.clone() },
            ))
        }
        ClientMessage::Delete { channel_id } => Some((
            format!(
                "Deleted {}.{}",
                channel_name(channel_id)?,
                if ws.artefacts.iter().any(|a| a.channel_id == *channel_id) {
                    " Its artefacts stay."
                } else {
                    ""
                }
            ),
            ClientMessage::Undelete {
                channel_id: channel_id.clone(),
            },
        )),
        ClientMessage::MoveChannel {
            channel_id,
            group_id,
            ..
        } => {
            let c = ws.channel(channel_id)?;
            if c.group_id == *group_id {
                return None;
            }
            Some((
                format!("Moved {}.", c.name),
                ClientMessage::MoveChannel {
                    channel_id: channel_id.clone(),
                    group_id: c.group_id.clone(),
                    to_index: channel_position(ws, channel_id)?.0 as u32,
                },
            ))
        }
        ClientMessage::StartFresh { channel_id } => {
            let words = match ws.channel(channel_id)?.context.pinned() {
                0 => "Started fresh.".to_string(),
                n => format!(
                    "Started fresh. {} stayed.",
                    count_of(n, "pinned thing", "pinned things")
                ),
            };
            context(words, channel_id)
        }
        ClientMessage::GoBack {
            channel_id,
            checkpoint_id,
        } => {
            let c = ws.channel(channel_id)?;
            let p = c
                .context
                .checkpoints
                .iter()
                .find(|p| p.id == *checkpoint_id)?;
            context(format!("Back at: {}", p.name), channel_id)
        }
        ClientMessage::DeleteCheckpoint { channel_id, .. } => {
            context("Checkpoint deleted.".into(), channel_id)
        }
        ClientMessage::Remember {
            channel_id,
            id,
            on: false,
            ..
        } => {
            let item = ws.channel(channel_id)?.context.find(id)?;
            context(
                format!(
                    "The agent no longer has: {}",
                    crate::context::short(&item.title, 60)
                ),
                channel_id,
            )
        }
        ClientMessage::Stop { task_id } => Some((
            format!("Stopped: {}", task_title(task_id)?),
            ClientMessage::Resume {
                task_id: task_id.clone(),
            },
        )),
        ClientMessage::Close { task_id } => Some((
            format!("Dropped: {}", task_title(task_id)?),
            ClientMessage::Reopen {
                task_id: task_id.clone(),
            },
        )),
        ClientMessage::RemoveArtefact { artefact_id } => Some((
            format!("Removed {}.", artefact_name(artefact_id)?),
            ClientMessage::RestoreArtefact {
                artefact_id: artefact_id.clone(),
            },
        )),
        ClientMessage::MoveArtefact {
            artefact_id,
            channel_id,
        } => {
            let from = ws.artefact(artefact_id)?.channel_id.clone();
            if !ws.is_live(&from) {
                return None;
            }
            Some((
                format!(
                    "Moved {} to {}.",
                    artefact_name(artefact_id)?,
                    channel_name(channel_id)?
                ),
                ClientMessage::MoveArtefact {
                    artefact_id: artefact_id.clone(),
                    channel_id: from,
                },
            ))
        }
        ClientMessage::DeleteSchedule { schedule_id } => {
            let s = ws.schedule(schedule_id)?;
            Some((
                format!("Removed the schedule: {}", s.title),
                ClientMessage::SetSchedule {
                    schedule_id: None,
                    channel_id: s.channel_id.clone(),
                    text: s.text.clone(),
                    rule: s.rule,
                    post: false,
                },
            ))
        }
        _ => None,
    }
}

/// The group's place among the groups the sidebar shows, and how many there are.
pub fn group_position(ws: &Workspace, group_id: &str) -> Option<(usize, usize)> {
    let list: Vec<_> = ws.live_groups().collect();
    let i = list.iter().position(|g| g.id == group_id)?;
    Some((i, list.len()))
}

/// The channel's place among its group's channels (archived and home left out), and how many
/// there are.
pub fn channel_position(ws: &Workspace, channel_id: &str) -> Option<(usize, usize)> {
    let c = ws.channel(channel_id)?;
    let list: Vec<_> = ws.channels_in(&c.group_id).collect();
    let i = list.iter().position(|x| x.id == channel_id)?;
    Some((i, list.len()))
}

/// Why a group cannot be removed now, or `None` when it can.
pub fn group_in_use(ws: &Workspace, group_id: &str) -> Option<String> {
    let n = ws.channels_in(group_id).count();
    match n {
        0 => None,
        1 => Some("Move or archive its channel first.".into()),
        _ => Some(format!("Move or archive its {n} channels first.")),
    }
}

/// Why a channel cannot be archived now, or `None` when it can.
pub fn task_running(ws: &Workspace, channel_id: &str) -> Option<String> {
    if ws.channel(channel_id).is_some_and(|c| c.home) {
        return Some("General cannot be archived.".into());
    }
    let n = ws
        .tasks_in(channel_id)
        .filter(|t| t.state == TaskState::Working)
        .count();
    match n {
        0 => None,
        1 => Some("A task is running in this channel. Stop it first.".into()),
        _ => Some(format!(
            "{n} tasks are running in this channel. Stop them first."
        )),
    }
}

/// A name as it is kept: trimmed, one line, at most [`MAX_NAME`] characters. `None` when empty.
pub fn clean_name(name: &str) -> Option<String> {
    let one_line = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = one_line.chars().take(MAX_NAME).collect();
    let cut = cut.trim().to_string();
    (!cut.is_empty()).then_some(cut)
}

/// An emoji as it is kept: trimmed, no spaces, at most 8 characters (a flag or a family is
/// several). Empty means "use the default". `None` when it is not something to keep.
pub fn clean_emoji(emoji: &str) -> Option<String> {
    let e = emoji.trim();
    if e.chars().any(char::is_whitespace) || e.chars().count() > 8 {
        return None;
    }
    if e.chars().any(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(e.to_string())
}

/// The request that renames a row.
pub fn rename(ws: &Workspace, node: &Node, name: &str) -> Option<ClientMessage> {
    let name = clean_name(name)?;
    match node {
        Node::Group(g) => {
            let mut group = ws.group(g)?.clone();
            group.name = name;
            Some(ClientMessage::EditGroup { group })
        }
        Node::Channel(c) => {
            let mut channel = ws.channel(c)?.clone();
            channel.name = name;
            Some(ClientMessage::EditChannel {
                channel: Box::new(channel),
            })
        }
        Node::Task(t) => Some(ClientMessage::RenameTask {
            task_id: t.clone(),
            title: name,
        }),
        Node::Artefact(a) => {
            let old = &ws.artefact(a)?.path;
            let name = crate::artefacts::renamed(old, &name)?;
            Some(ClientMessage::RenameArtefact {
                artefact_id: a.clone(),
                name,
            })
        }
        Node::Checkpoint { channel, id } => Some(ClientMessage::RenameCheckpoint {
            channel_id: channel.clone(),
            checkpoint_id: id.clone(),
            name,
        }),
        Node::Talk { .. } => None,
    }
}

/// The name a thing has now, for its rename field.
pub fn name_of(ws: &Workspace, node: &Node) -> String {
    match node {
        Node::Group(g) => ws.group(g).map(|g| g.name.clone()),
        Node::Channel(c) => ws.channel(c).map(|c| c.name.clone()),
        Node::Task(t) => ws.task(t).map(|t| t.title.clone()),
        Node::Artefact(a) => ws.artefact(a).map(|a| crate::document::file_name(&a.path)),
        Node::Checkpoint { channel, id } => ws.channel(channel).and_then(|c| {
            c.context
                .checkpoints
                .iter()
                .find(|p| p.id == *id)
                .map(|p| p.name.clone())
        }),
        Node::Talk { .. } => None,
    }
    .unwrap_or_default()
}

/// The request that sets a row's emoji. An empty emoji goes back to the default.
pub fn set_emoji(ws: &Workspace, node: &Node, emoji: &str) -> Option<ClientMessage> {
    let emoji = clean_emoji(emoji)?;
    match node {
        Node::Group(g) => {
            let mut group = ws.group(g)?.clone();
            group.emoji = emoji;
            Some(ClientMessage::EditGroup { group })
        }
        Node::Channel(c) => {
            let mut channel = ws.channel(c)?.clone();
            channel.emoji = emoji;
            Some(ClientMessage::EditChannel {
                channel: Box::new(channel),
            })
        }
        _ => None,
    }
}

/// The request for Remove (group) or Archive (channel or chat).
pub fn remove(ws: &Workspace, node: &Node) -> Option<ClientMessage> {
    match node {
        Node::Group(g) => {
            let mut group = ws.group(g)?.clone();
            group.archived = true;
            Some(ClientMessage::EditGroup { group })
        }
        Node::Channel(c) => {
            let mut channel = ws.channel(c).filter(|c| !c.home)?.clone();
            channel.archived = true;
            Some(ClientMessage::EditChannel {
                channel: Box::new(channel),
            })
        }
        _ => None,
    }
}

/// The request for Move up or Move down. `None` at the edge.
pub fn move_step(ws: &Workspace, node: &Node, down: bool) -> Option<ClientMessage> {
    let step = |(i, n): (usize, usize)| -> Option<u32> {
        let to = if down { i + 1 } else { i.checked_sub(1)? };
        (to < n).then_some(to as u32)
    };
    match node {
        Node::Group(g) => Some(ClientMessage::MoveGroup {
            group_id: g.clone(),
            to_index: step(group_position(ws, g)?)?,
        }),
        Node::Channel(c) => Some(ClientMessage::MoveChannel {
            channel_id: c.clone(),
            group_id: ws.channel(c)?.group_id.clone(),
            to_index: step(channel_position(ws, c)?)?,
        }),
        _ => None,
    }
}

/// The groups a channel can move to: every group the sidebar shows but its own.
pub fn other_groups<'a>(
    ws: &'a Workspace,
    channel_id: &str,
) -> impl Iterator<Item = &'a hoomate_protocol::Group> + 'a {
    let own = ws
        .channel(channel_id)
        .map(|c| c.group_id.clone())
        .unwrap_or_default();
    ws.live_groups().filter(move |g| g.id != own)
}

/// The request that moves a channel to the bottom of another group.
pub fn move_to_group(ws: &Workspace, channel_id: &str, group_id: &str) -> Option<ClientMessage> {
    let c = ws.channel(channel_id)?;
    if c.home || c.chat || c.archived || c.group_id == group_id || ws.group(group_id)?.archived {
        return None;
    }
    Some(ClientMessage::MoveChannel {
        channel_id: channel_id.into(),
        group_id: group_id.into(),
        to_index: ws.channels_in(group_id).count() as u32,
    })
}

/// Whether a row can be dragged at all.
pub fn can_drag(ws: &Workspace, node: &Node) -> bool {
    match node {
        Node::Group(g) => ws.group(g).is_some_and(|g| !g.archived),
        Node::Channel(c) => ws
            .channel(c)
            .is_some_and(|c| !c.home && !c.archived && !c.chat),
        _ => false,
    }
}

/// The request for dropping `dragged` on the row `onto`, or `None` where it does not land.
///
/// - A group dropped on a group takes that group's place.
/// - A channel dropped on a channel takes that channel's place, in that channel's group.
/// - A channel dropped on a group goes to the bottom of that group.
pub fn drop_on(ws: &Workspace, dragged: &Node, onto: &Node) -> Option<ClientMessage> {
    if dragged == onto || !can_drag(ws, dragged) {
        return None;
    }
    match (dragged, onto) {
        (Node::Group(g), Node::Group(target)) => Some(ClientMessage::MoveGroup {
            group_id: g.clone(),
            to_index: group_position(ws, target)?.0 as u32,
        }),
        (Node::Channel(c), Node::Channel(target)) => {
            let t = ws.channel(target)?;
            if t.home || t.archived || t.chat {
                return None;
            }
            Some(ClientMessage::MoveChannel {
                channel_id: c.clone(),
                group_id: t.group_id.clone(),
                to_index: channel_position(ws, target)?.0 as u32,
            })
        }
        (Node::Channel(c), Node::Group(target)) => {
            if ws.channel(c)?.group_id == *target {
                // Already in it: dropping on its own group moves it to the bottom.
                let n = ws.channels_in(target).count();
                let (i, _) = channel_position(ws, c)?;
                return (i + 1 < n).then(|| ClientMessage::MoveChannel {
                    channel_id: c.clone(),
                    group_id: target.clone(),
                    to_index: (n - 1) as u32,
                });
            }
            move_to_group(ws, c, target)
        }
        _ => None,
    }
}

/// Puts `id` into the full list `all` at `to_index` of the shown items `shown` (`all` in order,
/// with what is hidden left out). Everything hidden keeps its place.
fn place_among(all: &[String], shown: &[String], id: &str, to_index: usize) -> Vec<String> {
    let shown: Vec<&String> = shown.iter().filter(|x| *x != id).collect();
    if shown.is_empty() && all.iter().any(|x| x == id) {
        // Nothing else shows there: it stays where it is.
        return all.to_vec();
    }
    let mut out: Vec<String> = all.iter().filter(|x| *x != id).cloned().collect();
    let at = match shown.get(to_index) {
        Some(before) => out.iter().position(|x| x == *before).unwrap_or(out.len()),
        None => match shown.last() {
            Some(last) => out
                .iter()
                .position(|x| x == *last)
                .map_or(out.len(), |p| p + 1),
            None => out.len(),
        },
    };
    out.insert(at, id.to_string());
    out
}

/// The whole channel order after moving `channel_id` to `to_index` of `group_id`. The host keeps
/// one list of channels for every group, so a move inside a group is a move in that list.
pub fn channel_order_after_move(
    ws: &Workspace,
    channel_id: &str,
    group_id: &str,
    to_index: usize,
) -> Vec<String> {
    let all: Vec<String> = ws.channels.iter().map(|c| c.id.clone()).collect();
    let shown: Vec<String> = ws.channels_in(group_id).map(|c| c.id.clone()).collect();
    place_among(&all, &shown, channel_id, to_index)
}

/// The whole group order after moving `group_id` to `to_index` of the groups the sidebar shows.
pub fn group_order_after_move(ws: &Workspace, group_id: &str, to_index: usize) -> Vec<String> {
    let all: Vec<String> = ws.groups.iter().map(|g| g.id.clone()).collect();
    let shown: Vec<String> = ws.live_groups().map(|g| g.id.clone()).collect();
    place_among(&all, &shown, group_id, to_index)
}

impl Node {
    /// The row of the tree, if it has a menu.
    pub fn from_sidebar(id: &crate::sidebar::NodeId) -> Option<Node> {
        use crate::sidebar::NodeId as S;
        match id {
            S::Group(g) => Some(Node::Group(g.clone())),
            S::Channel(c) => Some(Node::Channel(c.clone())),
            S::Task(t) => Some(Node::Task(t.clone())),
            S::Finished(_) => None,
        }
    }
}

/// What to say for a request that has no Undo but leaves nothing to see where the person is.
pub fn said(ws: &Workspace, m: &ClientMessage) -> Option<String> {
    let name = |id: &str| ws.channel(id).map(|c| c.name.clone());
    Some(match m {
        ClientMessage::SaveCheckpoint { .. } => "Checkpoint saved.".into(),
        ClientMessage::Pin { id, on, .. } => {
            let artefact = ws.artefact(id).is_some();
            match (on, artefact) {
                (true, true) => "Pinned. The agent keeps it in mind.".into(),
                (false, true) => "Unpinned.".into(),
                _ => return None,
            }
        }
        ClientMessage::EditChannel { channel }
            if !channel.archived && ws.channel(&channel.id).is_some_and(|c| c.archived) =>
        {
            format!("{} is back.", channel.name)
        }
        ClientMessage::TakeOffer { channel_id, .. } => {
            format!("Handed to {}.", name(channel_id)?)
        }
        ClientMessage::Check { .. } => "Asking its agent how it is.".into(),
        ClientMessage::Resume { task_id } if ws.task(task_id)?.state == TaskState::Working => {
            "Stopped that step. It goes on from there.".into()
        }
        ClientMessage::RunSchedule { schedule_id } => {
            format!("Started: {}", ws.schedule(schedule_id)?.title)
        }
        ClientMessage::AddArtefacts { channel_id, files } => format!(
            "Added {} to {}.",
            count_of(files.len(), "file", "files"),
            name(channel_id)?
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::sample;
    use hoomate_protocol::{Change, Channel};

    fn enabled(ws: &Workspace, node: &Node) -> Vec<(Action, bool)> {
        menu(ws, node)
            .into_iter()
            .map(|m| (m.action, m.enabled))
            .collect()
    }

    fn ch(id: &str) -> Node {
        Node::Channel(id.into())
    }

    fn gr(id: &str) -> Node {
        Node::Group(id.into())
    }

    fn labels(ws: &Workspace, node: &Node) -> Vec<String> {
        menu(ws, node).into_iter().map(|m| m.label).collect()
    }

    #[test]
    fn a_groups_menu_follows_the_rules() {
        let ws = sample();
        // Personal is the first group and holds channels.
        assert_eq!(
            enabled(&ws, &gr("personal")),
            [
                (Action::NewChannel, true),
                (Action::Rename, true),
                (Action::ChangeEmoji, true),
                (Action::MoveUp, false),
                (Action::MoveDown, true),
                (Action::Remove, false),
            ]
        );
        let last = menu(&ws, &gr("personal")).pop().unwrap();
        assert_eq!(last.label, "Remove group (move its channels first)");
        assert_eq!(
            last.why.as_deref(),
            Some("Move or archive its 2 channels first.")
        );
        assert!(last.line_above && last.danger);
    }

    #[test]
    fn copy_the_answer_takes_the_agents_words_up_to_the_next_question() {
        use crate::context::tests::said;
        let mut ws = sample();
        for (id, who, text) in [
            ("c1", Author::You, "What next?"),
            ("c2", Author::Coordinator, "Water the beds."),
            ("c3", Author::Coordinator, "Then rest."),
            ("c4", Author::You, "And then?"),
        ] {
            said(&mut ws, id, who, text);
        }
        assert_eq!(
            answer_text(&ws, "garden", "c1").as_deref(),
            Some("Water the beds.\n\nThen rest.")
        );
        assert_eq!(answer_text(&ws, "garden", "c4"), None);
        let talk = Node::Talk {
            channel: "garden".into(),
            id: "c1".into(),
        };
        assert_eq!(labels(&ws, &talk).last().unwrap(), "Copy the answer");
    }

    fn chat() -> Channel {
        Channel {
            id: "q1".into(),
            name: "Dates".into(),
            chat: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_chat_and_a_channel_have_the_same_lines_in_the_same_order() {
        let mut ws = sample();
        ws.apply_unchecked(Change::Channel { channel: chat() });
        let of = |id: &str| -> Vec<Action> {
            menu(&ws, &ch(id)).into_iter().map(|m| m.action).collect()
        };
        let (chat, channel) = (of("q1"), of("paperwork"));
        let shared: Vec<Action> = channel
            .iter()
            .copied()
            .filter(|a| chat.contains(a))
            .collect();
        assert_eq!(
            chat.iter()
                .copied()
                .filter(|a| *a != Action::MakeChannel)
                .collect::<Vec<_>>(),
            shared
        );
        assert_eq!(labels(&ws, &ch("q1")).last().unwrap(), "Delete chat");
        // General stays: it can't be moved, archived or deleted.
        assert!(!of("home").contains(&Action::Delete) && !of("home").contains(&Action::MoveUp));
        // Garden has a working task, so it can't be archived.
        let garden = menu(&ws, &ch("garden"));
        let archive = garden.iter().find(|m| m.action == Action::Archive).unwrap();
        assert!(!archive.enabled && archive.why.is_some());
    }

    #[test]
    fn a_tasks_menu_follows_its_state() {
        let mut ws = sample();
        let of = |ws: &Workspace, t: &str| labels(ws, &Node::Task(t.into()));
        assert_eq!(of(&ws, "t2")[0], "Stop");
        assert!(!of(&ws, "t3").contains(&"Stop".to_string()));
        let mut t = ws.task("t1").unwrap().clone();
        t.state = TaskState::Stopped;
        ws.apply_unchecked(Change::Task { task: t });
        assert_eq!(of(&ws, "t1")[0], "Resume");
        assert_eq!(of(&ws, "t1").last().unwrap(), "Drop it");
    }

    #[test]
    fn menu_lines_send_the_right_request() {
        let ws = sample();
        let line = |n: &Node, a: Action| {
            menu(&ws, n)
                .into_iter()
                .find(|m| m.action == a)
                .and_then(|m| request(&ws, n, &m))
        };
        let node = ch("paperwork");
        assert!(matches!(
            line(&node, Action::MoveUp),
            Some(ClientMessage::MoveChannel { .. })
        ));
        assert_eq!(line(&node, Action::Rename), None);
        assert_eq!(line(&node, Action::MoveDown), None);
        assert_eq!(
            line(&Node::Task("t2".into()), Action::Pin),
            Some(ClientMessage::Pin {
                channel_id: "garden".into(),
                kind: ContextKind::Task,
                id: "t2".into(),
                on: true
            })
        );
        let to: Vec<(String, bool)> = move_targets(&ws, &ch("garden"))
            .into_iter()
            .map(|(id, _, here)| (id, here))
            .collect();
        assert_eq!(to, [("personal".into(), true), ("code".into(), false)]);
        assert!(move_to(&ws, &ch("garden"), "code").is_some());
        assert_eq!(move_to(&ws, &ch("garden"), "personal"), None);
    }

    #[test]
    fn what_can_be_taken_back_says_how() {
        let ws = sample();
        let archive = remove(&ws, &ch("paperwork")).unwrap();
        let (words, back) = undo(&ws, &archive).unwrap();
        assert_eq!(words, "Archived paperwork.");
        assert!(matches!(back, ClientMessage::EditChannel { channel } if !channel.archived));
        let (words, back) = undo(
            &ws,
            &ClientMessage::Stop {
                task_id: "t1".into(),
            },
        )
        .unwrap();
        assert_eq!(words, "Stopped: Task t1");
        assert_eq!(
            back,
            ClientMessage::Resume {
                task_id: "t1".into()
            }
        );
        let (words, _) = undo(
            &ws,
            &ClientMessage::Delete {
                channel_id: "garden".into(),
            },
        )
        .unwrap();
        assert_eq!(words, "Deleted garden.");
        assert_eq!(undo(&ws, &ClientMessage::Ping), None);
    }

    #[test]
    fn archived_rows_are_left_out() {
        let mut ws = sample();
        let mut code = ws.group("code").unwrap().clone();
        let mut hoomate = ws.channel("hoomate").unwrap().clone();
        hoomate.archived = true;
        ws.apply_unchecked(Change::Channel { channel: hoomate });
        // Code is now empty, so it can be removed; then garden has nowhere to move.
        let code_menu = menu(&ws, &gr("code"));
        let remove = code_menu.last().unwrap();
        assert_eq!((remove.action, remove.enabled), (Action::Remove, true));
        assert_eq!(remove.label, "Remove group");
        assert!(menu(&ws, &ch("hoomate")).is_empty());
        code.archived = true;
        ws.apply_unchecked(Change::Group { group: code });
        assert!(
            !enabled(&ws, &ch("garden"))
                .iter()
                .any(|(a, _)| *a == Action::MoveTo)
        );
        assert_eq!(enabled(&ws, &gr("personal"))[4], (Action::MoveDown, false));
        assert_eq!(other_groups(&ws, "garden").count(), 0);
        assert_eq!(move_to_group(&ws, "garden", "code"), None);
        assert!(!can_drag(&ws, &gr("code")));
        // Moving Personal keeps the archived group where it was.
        assert_eq!(
            group_order_after_move(&ws, "personal", 0),
            ["personal", "code"]
        );
    }

    #[test]
    fn requests_carry_the_whole_row() {
        let ws = sample();
        match rename(&ws, &ch("garden"), "  Yard ") {
            Some(ClientMessage::EditChannel { channel }) => {
                assert_eq!(
                    (channel.name.as_str(), channel.folder.as_str()),
                    ("Yard", "/w/garden")
                );
            }
            other => panic!("{other:?}"),
        }
        match set_emoji(&ws, &gr("code"), "🛠️") {
            Some(ClientMessage::EditGroup { group }) => {
                assert_eq!((group.name.as_str(), group.emoji.as_str()), ("Code", "🛠️"));
            }
            other => panic!("{other:?}"),
        }
        match remove(&ws, &ch("paperwork")) {
            Some(ClientMessage::EditChannel { channel }) => assert!(channel.archived),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            rename(&ws, &Node::Task("t1".into()), "Seed kits"),
            Some(ClientMessage::RenameTask {
                task_id: "t1".into(),
                title: "Seed kits".into()
            })
        );
        assert_eq!(rename(&ws, &ch("garden"), "  "), None);
        assert_eq!(set_emoji(&ws, &ch("garden"), "ab"), None);
        assert_eq!(set_emoji(&ws, &Node::Task("t1".into()), "🌱"), None);
    }

    #[test]
    fn names_and_emoji_are_cleaned() {
        assert_eq!(clean_name("  Garden \n plan "), Some("Garden plan".into()));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"x".repeat(200)).unwrap().len(), MAX_NAME);
        assert_eq!(clean_emoji(" 🌱 "), Some("🌱".into()));
        assert_eq!(clean_emoji(""), Some(String::new()));
        assert_eq!(clean_emoji("🇮🇳"), Some("🇮🇳".into()));
        assert_eq!(clean_emoji("👨‍👩‍👧"), Some("👨‍👩‍👧".into()));
        assert_eq!(clean_emoji("ab"), None);
        assert_eq!(clean_emoji("🌱 🌻"), None);
        assert!(EMOJI.iter().all(|e| clean_emoji(e).as_deref() == Some(*e)));
    }

    #[test]
    fn steps_stop_at_the_edges() {
        let ws = sample();
        assert_eq!(move_step(&ws, &gr("personal"), false), None);
        assert_eq!(
            move_step(&ws, &gr("personal"), true),
            Some(ClientMessage::MoveGroup {
                group_id: "personal".into(),
                to_index: 1
            })
        );
        assert_eq!(
            move_step(&ws, &ch("garden"), true),
            Some(ClientMessage::MoveChannel {
                channel_id: "garden".into(),
                group_id: "personal".into(),
                to_index: 1
            })
        );
        assert_eq!(move_step(&ws, &Node::Task("t1".into()), true), None);
    }

    #[test]
    fn drops_land_where_they_should() {
        let ws = sample();
        // A channel on a channel of another group takes its place there.
        assert_eq!(
            drop_on(&ws, &ch("garden"), &ch("hoomate")),
            Some(ClientMessage::MoveChannel {
                channel_id: "garden".into(),
                group_id: "code".into(),
                to_index: 0
            })
        );
        // A channel on another group goes to its bottom.
        assert_eq!(
            drop_on(&ws, &ch("garden"), &gr("code")),
            Some(ClientMessage::MoveChannel {
                channel_id: "garden".into(),
                group_id: "code".into(),
                to_index: 1
            })
        );
        // On its own group: to the bottom, unless it is there already.
        assert!(drop_on(&ws, &ch("garden"), &gr("personal")).is_some());
        assert_eq!(drop_on(&ws, &ch("paperwork"), &gr("personal")), None);
        // Groups swap places; Home and tasks do not move.
        assert_eq!(
            drop_on(&ws, &gr("code"), &gr("personal")),
            Some(ClientMessage::MoveGroup {
                group_id: "code".into(),
                to_index: 0
            })
        );
        assert_eq!(drop_on(&ws, &ch("home"), &ch("garden")), None);
        assert_eq!(drop_on(&ws, &ch("garden"), &ch("home")), None);
        assert_eq!(drop_on(&ws, &Node::Task("t1".into()), &ch("hoomate")), None);
        assert_eq!(drop_on(&ws, &gr("code"), &ch("garden")), None);
    }

    #[test]
    fn orders_after_a_move() {
        let mut ws = sample();
        // Channels: home, garden, paperwork, hoomate.
        assert_eq!(
            channel_order_after_move(&ws, "hoomate", "personal", 0),
            ["home", "hoomate", "garden", "paperwork"]
        );
        assert_eq!(
            channel_order_after_move(&ws, "garden", "personal", 1),
            ["home", "paperwork", "garden", "hoomate"]
        );
        assert_eq!(
            channel_order_after_move(&ws, "garden", "code", 9),
            ["home", "paperwork", "hoomate", "garden"]
        );
        assert_eq!(
            group_order_after_move(&ws, "personal", 5),
            ["code", "personal"]
        );
        // Applying the order moves the rows.
        let order = channel_order_after_move(&ws, "garden", "personal", 1);
        ws.apply_unchecked(Change::Order {
            groups: vec![],
            channels: order,
        });
        let ids: Vec<_> = ws.channels_in("personal").map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["paperwork", "garden"]);
    }
}

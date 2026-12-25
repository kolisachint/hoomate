//! The tree under the places in the desktop's sidebar, as a flat list of rows, and the keyboard
//! moves over them. General comes first, then each group with its channels and their tasks.
//!
//! ```text
//! 📥 General
//! 💻 Development           a group: folds; folded, it shows what waits in it
//! │ 🦉 hoomate          1  a channel: the amber number is what waits; folds its tasks
//! │ │ Pick a font          a task that is not finished
//! │ │ 2 finished           shows or hides the finished ones
//! ```
//!
//! The iPhone's Channels place lists the same groups and channels ([`groups`]). Chats are not in
//! the tree: they are in Chat.

use std::collections::HashSet;

use hoomate_protocol::{Task, TaskState};

use crate::Workspace;
use crate::board::{self, StateMark, mark};
use crate::words::count_of;

/// A row's identity: stays the same across updates, so folding and selection survive them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NodeId {
    Group(String),
    Channel(String),
    Task(String),
    /// The "N finished" row of a channel.
    Finished(String),
}

/// What the tree remembers between updates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SidebarState {
    /// Folded groups and channels.
    pub folded: HashSet<NodeId>,
    /// Channels whose finished tasks are shown.
    pub show_finished: HashSet<String>,
    pub selected: Option<NodeId>,
    /// Settings › Appearance › Show tasks in the sidebar is off: channels list no tasks and do
    /// not fold; their numbers still show.
    pub hide_tasks: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Group,
    Channel,
    Task(StateMark),
    Finished { shown: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: NodeId,
    pub kind: RowKind,
    /// A group's or a channel's emoji; empty for the rest.
    pub emoji: String,
    pub label: String,
    /// 0 for groups and General, 1 for channels, 2 for tasks (1 in General).
    pub depth: u8,
    /// `Some(folded)` for a row that folds.
    pub fold: Option<bool>,
    /// What waits on the person (the amber number).
    pub waits: usize,
    pub selected: bool,
}

/// A task's state in words, for its own page.
pub fn state_label(t: &Task) -> &'static str {
    match t.state {
        TaskState::Stopped if t.closed => "Dropped",
        _ => crate::ask::state_words(mark(t)),
    }
}

/// The rows to draw, top down.
pub fn rows(ws: &Workspace, st: &SidebarState) -> Vec<Row> {
    let mut out = Vec::new();
    if let Some(home) = ws.home() {
        push_channel(ws, st, &home.id, 0, &mut out);
    }
    for g in ws.live_groups() {
        let id = NodeId::Group(g.id.clone());
        let folded = st.folded.contains(&id);
        out.push(Row {
            selected: st.selected.as_ref() == Some(&id),
            id,
            kind: RowKind::Group,
            emoji: Workspace::group_emoji(g).into(),
            label: g.name.clone(),
            depth: 0,
            fold: Some(folded),
            waits: if folded {
                ws.needs_you_in_group(&g.id)
            } else {
                0
            },
        });
        if folded {
            continue;
        }
        for c in ws.shown_channels_in(&g.id) {
            push_channel(ws, st, &c.id, 1, &mut out);
        }
    }
    out
}

fn push_channel(ws: &Workspace, st: &SidebarState, channel: &str, depth: u8, out: &mut Vec<Row>) {
    let Some(c) = ws.channel(channel) else {
        return;
    };
    let id = NodeId::Channel(c.id.clone());
    let has_tasks = !st.hide_tasks && ws.tasks_in(&c.id).next().is_some();
    let folded = st.folded.contains(&id);
    out.push(Row {
        selected: st.selected.as_ref() == Some(&id),
        id,
        kind: RowKind::Channel,
        emoji: Workspace::channel_emoji(c).into(),
        label: c.name.clone(),
        depth,
        fold: has_tasks.then_some(folded),
        waits: ws.needs_you_in_channel(&c.id),
    });
    if folded || !has_tasks {
        return;
    }
    let depth = depth + 1;
    let shown = st.show_finished.contains(channel);
    let (finished, mut open): (Vec<&Task>, Vec<&Task>) =
        ws.tasks_in(channel).partition(|t| t.is_finished());
    // What waits comes first, then what works, then what is new; the oldest first within each,
    // so a row keeps its place while its task goes on.
    open.sort_by_key(|t| {
        let first = match t.state {
            TaskState::NeedsYou => 0,
            TaskState::Stopped => 1,
            TaskState::Working => 2,
            TaskState::Done => 3,
        };
        (first, t.created_at, t.id.clone())
    });
    let mut task = |t: &Task| {
        let id = NodeId::Task(t.id.clone());
        out.push(Row {
            selected: st.selected.as_ref() == Some(&id),
            id,
            kind: RowKind::Task(mark(t)),
            emoji: String::new(),
            label: t.title.clone(),
            depth,
            fold: None,
            waits: 0,
        });
    };
    open.into_iter().for_each(&mut task);
    if shown {
        finished.iter().copied().for_each(&mut task);
    }
    if !finished.is_empty() {
        let id = NodeId::Finished(channel.to_string());
        out.push(Row {
            selected: st.selected.as_ref() == Some(&id),
            id,
            kind: RowKind::Finished { shown },
            emoji: String::new(),
            label: if shown {
                "Hide finished".into()
            } else {
                format!("{} finished", finished.len())
            },
            depth,
            fold: None,
            waits: 0,
        });
    }
}

/// The one row to mark for what is open: the task when the tree shows it, else its channel.
pub fn marked(
    ws: &Workspace,
    st: &SidebarState,
    channel: Option<&str>,
    task: Option<&str>,
) -> Option<NodeId> {
    let rows = rows(ws, st);
    let has = |id: &NodeId| rows.iter().any(|r| r.id == *id);
    task.map(|t| NodeId::Task(t.to_string()))
        .filter(&has)
        .or_else(|| channel.map(|c| NodeId::Channel(c.to_string())).filter(&has))
}

/// The line under a channel in the lists: "1 needs you, 2 working, 1 new", else what it is for.
pub fn channel_line(ws: &Workspace, channel_id: &str) -> String {
    let mut parts = Vec::new();
    match ws.needs_you_in_channel(channel_id) {
        0 => {}
        1 => parts.push("1 needs you".to_string()),
        n => parts.push(format!("{n} need you")),
    }
    match board::working(ws, Some(channel_id), 0).len() {
        0 => {}
        n => parts.push(format!("{n} working")),
    }
    match ws
        .tasks_in(channel_id)
        .filter(|t| mark(t) == StateMark::New)
        .count()
    {
        0 => {}
        n => parts.push(format!("{n} new")),
    }
    if parts.is_empty() {
        ws.channel(channel_id)
            .map(|c| c.description.clone())
            .unwrap_or_default()
    } else {
        parts.join(", ")
    }
}

/// A channel in the Channels place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelRow {
    pub id: String,
    pub emoji: String,
    pub name: String,
    pub detail: String,
    pub waits: u32,
}

/// A group in the Channels place. General is first, in a group with no id and no name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRow {
    pub id: String,
    pub emoji: String,
    pub name: String,
    pub waits: u32,
    pub channels: Vec<ChannelRow>,
}

pub fn groups(ws: &Workspace) -> Vec<GroupRow> {
    let row = |c: &hoomate_protocol::Channel| ChannelRow {
        id: c.id.clone(),
        emoji: Workspace::channel_emoji(c).into(),
        name: c.name.clone(),
        detail: channel_line(ws, &c.id),
        waits: ws.needs_you_in_channel(&c.id) as u32,
    };
    let general = ws.home().map(|c| GroupRow {
        id: String::new(),
        emoji: String::new(),
        name: String::new(),
        waits: ws.needs_you_in_channel(&c.id) as u32,
        channels: vec![row(c)],
    });
    general
        .into_iter()
        .chain(ws.live_groups().map(|g| GroupRow {
            id: g.id.clone(),
            emoji: Workspace::group_emoji(g).into(),
            name: g.name.clone(),
            waits: ws.needs_you_in_group(&g.id) as u32,
            channels: ws.shown_channels_in(&g.id).map(row).collect(),
        }))
        .collect()
}

/// A chat in the Chat place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRow {
    pub id: String,
    pub name: String,
    /// The last thing said in it.
    pub detail: String,
    /// "5m".
    pub age: String,
}

/// The person's chats, the newest first; with `archived`, the ones put away.
pub fn chats(ws: &Workspace, archived: bool, now: i64) -> Vec<ChatRow> {
    let list = if archived {
        ws.archived_chats()
    } else {
        ws.chats()
    };
    list.into_iter()
        .map(|c| ChatRow {
            id: c.id.clone(),
            name: c.name.clone(),
            detail: last_words(ws, &c.id),
            age: crate::time::ago(c.used_at, now),
        })
        .collect()
}

fn last_words(ws: &Workspace, channel_id: &str) -> String {
    use hoomate_protocol::{Note, Place};
    let Some(m) = ws.messages(&Place::Channel(channel_id.into())).last() else {
        return "Nothing yet".into();
    };
    if let Some(Note::Fresh { .. }) = m.note {
        return "Started fresh".into();
    }
    if let Some(d) = m.documents.first() {
        return crate::document::file_name(&d.path);
    }
    let text = crate::shown::text(ws, m);
    match crate::context::short(&text, 120) {
        t if t.is_empty() => "A file".into(),
        t => t,
    }
}

/// The line under the archived chats: when they archive themselves.
pub fn archive_note(ws: &Workspace) -> Option<String> {
    let keep = ws.settings.agents.keep_chats;
    keep.after()?;
    Some(format!(
        "Chats archive themselves after {} without a message. Nothing in them is lost. You can \
         change this in Settings, Agents.",
        crate::choices::keep_label(keep).to_lowercase()
    ))
}

/// A keyboard move over the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    /// Fold the row, or go to its parent.
    Left,
    /// Unfold the row, or go to its first child.
    Right,
    First,
    Last,
}

/// What clicking a row, or Enter on it, asks the app to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Open {
    Channel(String),
    /// A task beside its channel.
    Task {
        channel: String,
        task: String,
    },
    /// The row only folds (a group), or shows or hides finished tasks.
    Nothing,
}

/// Moves the selection; Left and Right fold and unfold.
pub fn step(ws: &Workspace, st: &mut SidebarState, m: Move) {
    let rows = rows(ws, st);
    if rows.is_empty() {
        st.selected = None;
        return;
    }
    let Some(i) = st
        .selected
        .as_ref()
        .and_then(|s| rows.iter().position(|r| &r.id == s))
    else {
        st.selected = Some(rows[0].id.clone());
        return;
    };
    let pick = |j: usize| Some(rows[j].id.clone());
    match m {
        Move::Up => st.selected = pick(i.saturating_sub(1)),
        Move::Down => st.selected = pick((i + 1).min(rows.len() - 1)),
        Move::First => st.selected = pick(0),
        Move::Last => st.selected = pick(rows.len() - 1),
        Move::Left => {
            let row = &rows[i];
            if row.fold == Some(false) {
                st.folded.insert(row.id.clone());
            } else if let Some(p) = (0..i).rev().find(|&j| rows[j].depth < row.depth) {
                st.selected = pick(p);
            }
        }
        Move::Right => {
            let row = &rows[i];
            if row.fold == Some(true) {
                st.folded.remove(&row.id);
            } else if row.fold == Some(false)
                && let Some(next) = rows.get(i + 1)
                && next.depth > row.depth
            {
                st.selected = Some(next.id.clone());
            }
        }
    }
}

/// What the selected row opens (Enter).
pub fn open(ws: &Workspace, st: &mut SidebarState) -> Open {
    let Some(sel) = st.selected.clone() else {
        return Open::Nothing;
    };
    if rows(ws, st).iter().any(|r| r.id == sel) {
        activate(ws, st, &sel)
    } else {
        Open::Nothing
    }
}

/// What clicking a row opens. A group folds; "N finished" shows or hides the finished tasks.
pub fn activate(ws: &Workspace, st: &mut SidebarState, id: &NodeId) -> Open {
    st.selected = Some(id.clone());
    match id {
        NodeId::Group(_) => {
            toggle(&mut st.folded, id.clone());
            Open::Nothing
        }
        NodeId::Finished(c) => {
            toggle(&mut st.show_finished, c.clone());
            Open::Nothing
        }
        NodeId::Channel(c) => Open::Channel(c.clone()),
        NodeId::Task(t) => match ws.task(t) {
            Some(task) => Open::Task {
                channel: task.channel_id.clone(),
                task: t.clone(),
            },
            None => Open::Nothing,
        },
    }
}

/// Folds or unfolds a row.
pub fn toggle_fold(st: &mut SidebarState, id: &NodeId) {
    toggle(&mut st.folded, id.clone());
}

fn toggle<T: std::hash::Hash + Eq>(set: &mut HashSet<T>, x: T) {
    if !set.remove(&x) {
        set.insert(x);
    }
}

/// The task before or after `task` as the tree lists its channel, for the arrows in an open task.
pub fn neighbour_task(ws: &Workspace, task: &str, next: bool) -> Option<String> {
    let channel = ws.task(task)?.channel_id.clone();
    let st = SidebarState {
        show_finished: HashSet::from([channel.clone()]),
        ..Default::default()
    };
    let list: Vec<String> = rows(ws, &st)
        .into_iter()
        .filter_map(|r| match r.id {
            NodeId::Task(t) if ws.task(&t).is_some_and(|t| t.channel_id == channel) => Some(t),
            _ => None,
        })
        .collect();
    let i = list.iter().position(|t| t == task)?;
    let j = if next { i + 1 } else { i.checked_sub(1)? };
    list.get(j).cloned()
}

/// "3 channels, 1 working" for a group, in Settings.
pub fn group_line(ws: &Workspace, group_id: &str) -> String {
    count_of(ws.channels_in(group_id).count(), "channel", "channels")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::{sample, task};
    use hoomate_protocol::{Author, Change, Channel, Message, Place};

    fn draw(ws: &Workspace, st: &SidebarState) -> Vec<String> {
        rows(ws, st)
            .iter()
            .map(|r| {
                let fold = match r.fold {
                    Some(true) => "+",
                    Some(false) => "-",
                    None => "",
                };
                let waits = if r.waits > 0 {
                    format!(" !{}", r.waits)
                } else {
                    String::new()
                };
                format!("{}{fold}{}{waits}", "  ".repeat(r.depth as usize), r.label)
            })
            .collect()
    }

    #[test]
    fn the_tree_lists_open_tasks_and_counts_the_finished() {
        let ws = sample();
        let mut st = SidebarState::default();
        assert_eq!(
            draw(&ws, &st),
            [
                "home",
                "-Personal",
                "  -garden !1",
                "    Task t2",
                "    Task t1",
                "    1 finished",
                "  paperwork",
                "-Code",
                "  -hoomate !1",
                "    Task t4",
            ]
        );
        activate(&ws, &mut st, &NodeId::Finished("garden".into()));
        assert!(draw(&ws, &st).contains(&"    Task t3".to_string()));
        assert!(draw(&ws, &st).contains(&"    Hide finished".to_string()));
        activate(&ws, &mut st, &NodeId::Group("code".into()));
        assert!(draw(&ws, &st).contains(&"+Code !1".to_string()));
        st.hide_tasks = true;
        assert!(!draw(&ws, &st).iter().any(|r| r.contains("Task")));
    }

    #[test]
    fn a_result_you_have_seen_folds_away() {
        let mut ws = sample();
        let mut t = task("t3", "garden", TaskState::Done, 5);
        t.closed = false;
        ws.apply_unchecked(Change::Task { task: t.clone() });
        let st = SidebarState::default();
        assert!(draw(&ws, &st).contains(&"    Task t3".to_string()));
        assert_eq!(channel_line(&ws, "garden"), "1 needs you, 1 working, 1 new");
        t.seen = true;
        ws.apply_unchecked(Change::Task { task: t });
        assert!(!draw(&ws, &st).contains(&"    Task t3".to_string()));
    }

    #[test]
    fn one_row_is_marked() {
        let ws = sample();
        let mut st = SidebarState::default();
        let at = |st: &SidebarState, t| marked(&ws, st, Some("garden"), t);
        assert_eq!(at(&st, Some("t1")), Some(NodeId::Task("t1".into())));
        assert_eq!(
            at(&st, Some("t3")),
            Some(NodeId::Channel("garden".into())),
            "a finished task marks its channel"
        );
        st.folded.insert(NodeId::Group("personal".into()));
        assert_eq!(at(&st, None), None);
    }

    #[test]
    fn keys_move_fold_and_open() {
        let ws = sample();
        let mut st = SidebarState::default();
        step(&ws, &mut st, Move::Down);
        assert_eq!(st.selected, Some(NodeId::Channel("home".into())));
        step(&ws, &mut st, Move::Down);
        step(&ws, &mut st, Move::Right);
        assert_eq!(st.selected, Some(NodeId::Channel("garden".into())));
        assert_eq!(open(&ws, &mut st), Open::Channel("garden".into()));
        step(&ws, &mut st, Move::Right);
        assert_eq!(
            open(&ws, &mut st),
            Open::Task {
                channel: "garden".into(),
                task: "t2".into()
            }
        );
        step(&ws, &mut st, Move::Left);
        step(&ws, &mut st, Move::Left);
        assert!(st.folded.contains(&NodeId::Channel("garden".into())));
        step(&ws, &mut st, Move::Last);
        assert_eq!(st.selected, Some(NodeId::Task("t4".into())));
        assert_eq!(neighbour_task(&ws, "t2", true).as_deref(), Some("t1"));
        assert_eq!(neighbour_task(&ws, "t2", false), None);
    }

    #[test]
    fn chats_are_apart_and_say_their_last_words() {
        let mut ws = sample();
        for (id, at, archived) in [("q1", 5, false), ("q2", 9, false), ("q3", 1, true)] {
            ws.apply_unchecked(Change::Channel {
                channel: Channel {
                    id: id.into(),
                    name: id.into(),
                    chat: true,
                    used_at: at,
                    archived,
                    ..Default::default()
                },
            });
        }
        ws.apply_unchecked(Change::Message {
            place: Place::Channel("q1".into()),
            message: Message {
                id: "m".into(),
                author: Author::Coordinator,
                text: "It is\n**fine**.".into(),
                ..Default::default()
            },
        });
        assert!(
            !draw(&ws, &SidebarState::default())
                .iter()
                .any(|r| r.contains("q1"))
        );
        let list = chats(&ws, false, 60_005);
        let ids: Vec<&str> = list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["q2", "q1"]);
        assert_eq!(
            (list[1].detail.as_str(), list[1].age.as_str()),
            ("It is **fine**.", "1m")
        );
        assert_eq!(list[0].detail, "Nothing yet");
        assert_eq!(chats(&ws, true, 0).len(), 1);
        assert!(archive_note(&ws).unwrap().contains("after a month"));
        assert_eq!(groups(&ws).len(), 3);
        assert_eq!(groups(&ws)[1].channels[0].detail, "1 needs you, 1 working");
    }
}

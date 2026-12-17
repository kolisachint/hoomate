//! The v2 sidebar as a flat list of rows, and the keyboard moves over them (desktop).
//!
//! ```text
//! 🏠 Home               4   the home channel: every channel's asks and results; grey = open tasks
//!   🔄 Plan the week         its own open tasks
//! 🙋 Needs you          2   every open ask, from all channels (amber)
//! 💻 Code                    a group: folds; folded, it shows its asks (amber)
//! │ 🦉 hoomate          1   a channel: amber = asks, else grey = open tasks; folds its tasks
//! │ │ 🙋 Pick a font          an open task: its state emoji
//! │ │ ✅ Release notes        Done, not yet closed
//! │ │ 2 closed                shows or hides the channel's closed tasks
//! ```
//!
//! The iPhone app draws the same rows through `hoomate-ffi` (`sidebar_rows`), so both apps
//! list the same groups, channels, tasks and counts.

use std::collections::HashSet;

use hoomate_protocol::{Task, TaskState};

use crate::Workspace;

/// A row's identity: stays the same across updates, so folding and selection survive them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NodeId {
    Home,
    NeedsYou,
    /// Every file sent and made, with where it came from.
    Files,
    Group(String),
    Channel(String),
    Task(String),
    /// The "N closed" row of a channel.
    Closed(String),
}

/// What the sidebar remembers between updates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SidebarState {
    /// Folded Home, groups and channels.
    pub folded: HashSet<NodeId>,
    /// Channels whose closed tasks are shown.
    pub show_closed: HashSet<String>,
    pub selected: Option<NodeId>,
    /// Settings › Appearance › Show tasks in sidebar is off: Home and the channels list no tasks
    /// and do not fold; their counts still show, and 🙋 Needs you still lists what waits.
    pub hide_tasks: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Home,
    NeedsYou,
    Files,
    Group,
    Channel,
    Task { state: TaskState, closed: bool },
    Closed { count: usize, shown: bool },
}

/// The count beside a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Badge {
    #[default]
    None,
    /// Asks that wait on the person.
    Amber(usize),
    /// Open tasks.
    Grey(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: NodeId,
    pub kind: RowKind,
    /// The emoji before the label: the row's own, or a task's state emoji. Empty for the
    /// "N closed" row.
    pub emoji: String,
    pub label: String,
    /// 0 for Home, Needs you and groups, 1 for channels and Home's tasks, 2 for tasks.
    pub depth: u8,
    /// `Some(folded)` for a row that folds.
    pub fold: Option<bool>,
    pub badge: Badge,
    pub selected: bool,
}

/// A task's state emoji: 🔄 Working, 🙋 Needs you, ⏸️ Stopped, ✅ Done (closed too, drawn dimmed).
pub fn state_emoji(state: TaskState) -> &'static str {
    match state {
        TaskState::Working => "🔄",
        TaskState::NeedsYou => "🙋",
        TaskState::Stopped => "⏸️",
        TaskState::Done => "✅",
    }
}

/// A task's state in words, for beside its emoji: "Queued", "Closed" and "Failed" are
/// how a queued, closed or failed task reads.
pub fn state_label(t: &Task) -> &'static str {
    match t.state {
        TaskState::Working if t.queued => "Queued",
        TaskState::Stopped if t.failure.is_some() => "Failed",
        TaskState::Done if t.closed => "Closed",
        s => s.label(),
    }
}

/// The rows to draw, top down.
pub fn rows(ws: &Workspace, st: &SidebarState) -> Vec<Row> {
    let mut out = Vec::new();
    let sel = |id: &NodeId| st.selected.as_ref() == Some(id);

    if let Some(home) = ws.home() {
        let id = NodeId::Home;
        let has_tasks = !st.hide_tasks && ws.tasks_in(&home.id).next().is_some();
        let folded = st.folded.contains(&id);
        let open = ws.open_tasks();
        out.push(Row {
            selected: sel(&id),
            id,
            kind: RowKind::Home,
            emoji: "🏠".into(),
            label: "Home".into(),
            depth: 0,
            fold: has_tasks.then_some(folded),
            badge: if open > 0 {
                Badge::Grey(open)
            } else {
                Badge::None
            },
        });
        if !folded && has_tasks {
            push_tasks(ws, st, &home.id, 1, &mut out);
        }
    }

    let needs = ws.needs_you();
    out.push(Row {
        selected: sel(&NodeId::NeedsYou),
        id: NodeId::NeedsYou,
        kind: RowKind::NeedsYou,
        emoji: "🙋".into(),
        label: "Needs you".into(),
        depth: 0,
        fold: None,
        badge: if needs > 0 {
            Badge::Amber(needs)
        } else {
            Badge::None
        },
    });
    out.push(Row {
        selected: sel(&NodeId::Files),
        id: NodeId::Files,
        kind: RowKind::Files,
        emoji: "📎".into(),
        label: "Files".into(),
        depth: 0,
        fold: None,
        badge: Badge::None,
    });

    for g in ws.live_groups() {
        let gid = NodeId::Group(g.id.clone());
        let g_folded = st.folded.contains(&gid);
        let g_needs = ws.needs_you_in_group(&g.id);
        out.push(Row {
            selected: sel(&gid),
            id: gid,
            kind: RowKind::Group,
            emoji: Workspace::group_emoji(g).into(),
            label: g.name.clone(),
            depth: 0,
            fold: Some(g_folded),
            badge: if g_folded && g_needs > 0 {
                Badge::Amber(g_needs)
            } else {
                Badge::None
            },
        });
        if g_folded {
            continue;
        }
        for c in ws.shown_channels_in(&g.id) {
            let cid = NodeId::Channel(c.id.clone());
            let has_tasks = !st.hide_tasks && ws.tasks_in(&c.id).next().is_some();
            let c_folded = st.folded.contains(&cid);
            let c_needs = ws.needs_you_in_channel(&c.id);
            let c_open = ws.open_tasks_in(&c.id).count();
            out.push(Row {
                selected: sel(&cid),
                id: cid,
                kind: RowKind::Channel,
                emoji: Workspace::channel_emoji(c).into(),
                label: c.name.clone(),
                depth: 1,
                fold: has_tasks.then_some(c_folded),
                badge: if c_needs > 0 {
                    Badge::Amber(c_needs)
                } else if c_open > 0 {
                    Badge::Grey(c_open)
                } else {
                    Badge::None
                },
            });
            if !c_folded && has_tasks {
                push_tasks(ws, st, &c.id, 2, &mut out);
            }
        }
    }
    out
}

fn push_tasks(ws: &Workspace, st: &SidebarState, channel: &str, depth: u8, out: &mut Vec<Row>) {
    let shown = st.show_closed.contains(channel);
    let mut closed = 0;
    for t in ws.tasks_in(channel) {
        if t.closed {
            closed += 1;
            if !shown {
                continue;
            }
        }
        let id = NodeId::Task(t.id.clone());
        out.push(Row {
            selected: st.selected.as_ref() == Some(&id),
            id,
            kind: RowKind::Task {
                state: t.state,
                closed: t.closed,
            },
            emoji: state_emoji(t.state).into(),
            label: t.title.clone(),
            depth,
            fold: None,
            badge: Badge::None,
        });
    }
    if closed > 0 {
        let id = NodeId::Closed(channel.to_string());
        out.push(Row {
            selected: st.selected.as_ref() == Some(&id),
            id,
            kind: RowKind::Closed {
                count: closed,
                shown,
            },
            emoji: String::new(),
            label: if shown {
                "Hide closed".to_string()
            } else {
                format!("{closed} closed")
            },
            depth,
            fold: None,
            badge: Badge::None,
        });
    }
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
    /// Home: the home channel's feed with every channel's asks and results.
    Home,
    /// Every open ask, from all channels.
    NeedsYou,
    /// Every file sent and made ([`crate::files::list`]).
    Files,
    Channel(String),
    /// A task in the task view, beside its channel.
    Task {
        channel: String,
        task: String,
    },
    /// The row only folds (a group), or shows or hides closed tasks.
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
    match rows(ws, st).into_iter().find(|r| r.id == sel) {
        Some(row) => activate(ws, st, &row),
        None => Open::Nothing,
    }
}

/// What clicking `row` opens. A group folds; an "N closed" row shows or hides closed tasks.
pub fn activate(ws: &Workspace, st: &mut SidebarState, row: &Row) -> Open {
    st.selected = Some(row.id.clone());
    match &row.id {
        NodeId::Home => Open::Home,
        NodeId::NeedsYou => Open::NeedsYou,
        NodeId::Files => Open::Files,
        NodeId::Group(_) => {
            toggle(&mut st.folded, row.id.clone());
            Open::Nothing
        }
        NodeId::Closed(c) => {
            toggle(&mut st.show_closed, c.clone());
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

/// The open task after (or before) `current` in sidebar order, for ↓ and ↑ in the task view.
pub fn next_task(
    ws: &Workspace,
    st: &SidebarState,
    current: &str,
    forward: bool,
) -> Option<String> {
    let tasks: Vec<String> = rows(ws, st)
        .into_iter()
        .filter_map(|r| match r.id {
            NodeId::Task(t) => Some(t),
            _ => None,
        })
        .collect();
    let i = tasks.iter().position(|t| t == current)?;
    let j = if forward { i + 1 } else { i.checked_sub(1)? };
    tasks.get(j).cloned()
}

fn toggle<T: std::hash::Hash + Eq>(set: &mut HashSet<T>, v: T) {
    if !set.remove(&v) {
        set.insert(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::{sample, task};
    use hoomate_protocol::{Ask, AskKind, Change};

    fn lines(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| {
                let badge = match r.badge {
                    Badge::None => String::new(),
                    Badge::Amber(n) => format!(" !{n}"),
                    Badge::Grey(n) => format!(" {n}"),
                };
                format!(
                    "{}{}{}{badge}",
                    "  ".repeat(r.depth as usize),
                    if r.emoji.is_empty() {
                        String::new()
                    } else {
                        format!("{} ", r.emoji)
                    },
                    r.label
                )
            })
            .collect()
    }

    /// The sample, with garden's Done task closed.
    fn ws() -> Workspace {
        let mut ws = sample();
        let mut t3 = ws.task("t3").unwrap().clone();
        t3.closed = true;
        ws.apply_unchecked(Change::Task { task: t3 });
        ws
    }

    #[test]
    fn hidden_tasks_leave_counts_and_no_folds() {
        let ws = sample();
        let st = SidebarState {
            hide_tasks: true,
            ..SidebarState::default()
        };
        let r = rows(&ws, &st);
        assert!(
            r.iter()
                .all(|r| !matches!(r.kind, RowKind::Task { .. } | RowKind::Closed { .. }))
        );
        assert!(
            r.iter()
                .all(|r| r.fold.is_none() || r.kind == RowKind::Group)
        );
        let needs = r.iter().find(|r| r.kind == RowKind::NeedsYou).unwrap();
        assert_eq!(needs.badge, Badge::Amber(ws.needs_you()));
    }

    #[test]
    fn archived_groups_and_channels_leave_the_sidebar() {
        let mut ws = sample();
        let code = ws.groups.iter().position(|g| g.id == "code").unwrap();
        ws.groups[code].archived = true;
        let garden = ws.channels.iter().position(|c| c.id == "garden").unwrap();
        ws.channels[garden].archived = true;
        let r = rows(&ws, &SidebarState::default());
        assert!(r.iter().all(|r| r.label != "Code" && r.label != "garden"));
        assert!(r.iter().any(|r| r.label == "paperwork"));
    }

    #[test]
    fn full_sidebar() {
        let r = rows(&ws(), &SidebarState::default());
        assert_eq!(
            lines(&r),
            [
                "🏠 Home 3",
                "🙋 Needs you !2",
                "📎 Files",
                "🗂️ Personal",
                "  📁 garden !1",
                "    🙋 Task t2",
                "    🔄 Task t1",
                "    1 closed",
                "  📁 paperwork",
                "💻 Code",
                "  📁 hoomate !1",
                "    🙋 Task t4",
            ]
        );
        // paperwork has no tasks: nothing to fold. Home has none either.
        assert_eq!(r[0].fold, None);
        assert_eq!(r[7].fold, None);
        assert_eq!(r[3].fold, Some(false));
    }

    #[test]
    fn grey_count_when_nothing_waits_and_done_stays_until_closed() {
        let mut ws = ws();
        let mut t5 = task("t5", "paperwork", TaskState::Done, 50);
        t5.closed = false;
        ws.apply_unchecked(Change::Task { task: t5 });
        let r = rows(&ws, &SidebarState::default());
        let l = lines(&r);
        assert!(l.contains(&"  📁 paperwork 1".to_string()), "{l:?}");
        assert!(l.contains(&"    ✅ Task t5".to_string()), "{l:?}");
    }

    #[test]
    fn folded_group_shows_its_asks() {
        let mut st = SidebarState::default();
        st.folded.insert(NodeId::Group("code".into()));
        st.folded.insert(NodeId::Channel("garden".into()));
        let l = lines(&rows(&ws(), &st));
        assert_eq!(
            l,
            [
                "🏠 Home 3",
                "🙋 Needs you !2",
                "📎 Files",
                "🗂️ Personal",
                "  📁 garden !1",
                "  📁 paperwork",
                "💻 Code !1",
            ]
        );
    }

    #[test]
    fn closed_tasks_show_and_hide() {
        let ws = ws();
        let mut st = SidebarState::default();
        let row = rows(&ws, &st)
            .into_iter()
            .find(|r| r.id == NodeId::Closed("garden".into()))
            .unwrap();
        assert_eq!(activate(&ws, &mut st, &row), Open::Nothing);
        let r = rows(&ws, &st);
        let t3 = r
            .iter()
            .find(|r| r.id == NodeId::Task("t3".into()))
            .unwrap();
        assert_eq!(
            t3.kind,
            RowKind::Task {
                state: TaskState::Done,
                closed: true
            }
        );
        assert!(lines(&r).contains(&"    Hide closed".to_string()));
    }

    #[test]
    fn channel_agent_question_counts_as_an_ask() {
        let mut ws = ws();
        let mut c = ws.channel("paperwork").unwrap().clone();
        c.ask = Some(Ask {
            id: "a1".into(),
            kind: AskKind::Input,
            question: "Which year?".into(),
            detail: String::new(),
            options: vec![],
        });
        c.emoji = "🧾".into();
        ws.apply_unchecked(Change::Channel { channel: c });
        let l = lines(&rows(&ws, &SidebarState::default()));
        assert!(l.contains(&"  🧾 paperwork !1".to_string()), "{l:?}");
        assert!(l.contains(&"🙋 Needs you !3".to_string()), "{l:?}");
    }

    #[test]
    fn home_lists_its_tasks_and_folds() {
        let mut ws = ws();
        ws.apply_unchecked(Change::Task {
            task: task("h1", "home", TaskState::Stopped, 99),
        });
        let mut st = SidebarState::default();
        let r = rows(&ws, &st);
        assert_eq!(r[0].fold, Some(false));
        assert_eq!(lines(&r)[1], "  ⏸️ Task h1");
        st.folded.insert(NodeId::Home);
        assert_eq!(lines(&rows(&ws, &st))[1], "🙋 Needs you !2");
    }

    #[test]
    fn keys_walk_fold_and_open() {
        let ws = ws();
        let mut st = SidebarState::default();
        step(&ws, &mut st, Move::Down);
        assert_eq!(st.selected, Some(NodeId::Home));
        step(&ws, &mut st, Move::Down);
        assert_eq!(open(&ws, &mut st), Open::NeedsYou);
        step(&ws, &mut st, Move::Down);
        assert_eq!(open(&ws, &mut st), Open::Files);
        step(&ws, &mut st, Move::Down);
        step(&ws, &mut st, Move::Down);
        assert_eq!(open(&ws, &mut st), Open::Channel("garden".into()));
        step(&ws, &mut st, Move::Left);
        assert!(st.folded.contains(&NodeId::Channel("garden".into())));
        step(&ws, &mut st, Move::Left);
        assert_eq!(st.selected, Some(NodeId::Group("personal".into())));
        step(&ws, &mut st, Move::Right);
        assert_eq!(st.selected, Some(NodeId::Channel("garden".into())));
        step(&ws, &mut st, Move::Right);
        step(&ws, &mut st, Move::Right);
        assert_eq!(
            open(&ws, &mut st),
            Open::Task {
                channel: "garden".into(),
                task: "t2".into()
            }
        );
        step(&ws, &mut st, Move::Last);
        assert_eq!(st.selected, Some(NodeId::Task("t4".into())));
    }

    #[test]
    fn next_task_follows_the_sidebar() {
        let ws = ws();
        let st = SidebarState::default();
        assert_eq!(next_task(&ws, &st, "t2", true).as_deref(), Some("t1"));
        assert_eq!(next_task(&ws, &st, "t1", true).as_deref(), Some("t4"));
        assert_eq!(next_task(&ws, &st, "t4", true), None);
        assert_eq!(next_task(&ws, &st, "t2", false), None);
    }

    #[test]
    fn state_words() {
        let mut t = task("x", "c", TaskState::Working, 1);
        assert_eq!(state_label(&t), "Working");
        t.queued = true;
        assert_eq!(state_label(&t), "Queued");
        t.state = TaskState::Stopped;
        t.failure = Some("tests failed".into());
        assert_eq!(state_label(&t), "Failed");
        t.state = TaskState::Done;
        t.closed = true;
        assert_eq!(state_label(&t), "Closed");
        assert_eq!(state_emoji(TaskState::Stopped), "⏸️");
    }
}

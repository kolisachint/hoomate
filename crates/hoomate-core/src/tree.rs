//! The sidebar as a flat list of rows.
//!
//! ```text
//! Home                      the home channel, when there is one
//! Personal          (1)     a group: folds; a folded branch shows its needs-you count
//!   Garden plan     (1)     a channel: opens its feed; folds its tasks
//!     ● Pick seed kits      a task: one dot for its state
//!     ○ Order compost
//!     2 done                shows or hides the channel's finished tasks
//! ```
//!
//! With the "needs you" filter on, only the tasks waiting on the person are listed, under their
//! channels and groups, and nothing folds them away.

use std::collections::HashSet;

use hoomate_protocol::TaskState;

use crate::Workspace;

/// A row's identity: stays the same across updates, so folding and selection survive them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NodeId {
    Home,
    Group(String),
    Channel(String),
    Task(String),
    /// The "N done" row of a channel.
    Done(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    NeedsYou,
}

/// What the sidebar remembers between updates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreeState {
    pub filter: Filter,
    /// Folded groups and channels.
    pub folded: HashSet<NodeId>,
    /// Channels whose finished tasks are shown.
    pub show_done: HashSet<String>,
    pub selected: Option<NodeId>,
    /// Settings > Appearance "Show tasks in sidebar" off: channels list no tasks (the
    /// needs-you filter still does).
    pub hide_tasks: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Home,
    Group,
    Channel,
    Task(TaskState),
    Done { count: usize, shown: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: NodeId,
    pub kind: RowKind,
    pub label: String,
    /// 0 for Home and groups, 1 for channels, 2 for tasks and "done" rows.
    pub depth: u8,
    /// `Some(folded)` for a row that folds.
    pub fold: Option<bool>,
    /// The needs-you count to show beside the row: on a folded group or channel, on Home, and
    /// on a channel whose tasks are listed only when the count is not shown on them already.
    pub badge: usize,
    pub selected: bool,
    /// The group's or channel's emoji, shown before the label. Empty: none.
    pub emoji: String,
}

impl Row {
    /// The channel this row belongs to or is, for the main pane.
    pub fn channel_id(&self, ws: &Workspace) -> Option<String> {
        match &self.id {
            NodeId::Home => ws.home().map(|c| c.id.clone()),
            NodeId::Group(_) => None,
            NodeId::Channel(c) | NodeId::Done(c) => Some(c.clone()),
            NodeId::Task(t) => ws.task(t).map(|t| t.channel_id.clone()),
        }
    }
}

/// The rows to draw, top down.
pub fn rows(ws: &Workspace, st: &TreeState) -> Vec<Row> {
    let mut out = Vec::new();
    let needs = st.filter == Filter::NeedsYou;
    let sel = |id: &NodeId| st.selected.as_ref() == Some(id);

    if let Some(home) = ws.home() {
        let id = NodeId::Home;
        // Home folds like a channel; its tasks sit right under it.
        let has_tasks = !st.hide_tasks && ws.tasks_in(&home.id).next().is_some();
        let folded = !needs && st.folded.contains(&id);
        out.push(Row {
            selected: sel(&id),
            id,
            kind: RowKind::Home,
            label: "Home".to_string(),
            depth: 0,
            fold: (!needs && has_tasks).then_some(folded),
            badge: if folded || (st.hide_tasks && !needs) {
                ws.needs_you_in_channel(&home.id)
            } else {
                0
            },
            emoji: home.emoji.clone(),
        });
        if !folded && (needs || !st.hide_tasks) {
            push_tasks(ws, st, &home.id, needs, 1, &mut out);
        }
    }

    for g in ws.live_groups() {
        let gid = NodeId::Group(g.id.clone());
        let channels: Vec<_> = ws.channels_in(&g.id).collect();
        let g_needs = ws.needs_you_in_group(&g.id);
        if needs && g_needs == 0 {
            continue;
        }
        let g_folded = !needs && st.folded.contains(&gid);
        out.push(Row {
            selected: sel(&gid),
            id: gid,
            kind: RowKind::Group,
            label: g.name.clone(),
            depth: 0,
            fold: (!needs).then_some(g_folded),
            badge: if g_folded { g_needs } else { 0 },
            emoji: g.emoji.clone(),
        });
        if g_folded {
            continue;
        }
        for c in channels {
            let c_needs = ws.needs_you_in_channel(&c.id);
            if needs && c_needs == 0 {
                continue;
            }
            let cid = NodeId::Channel(c.id.clone());
            let has_tasks = !st.hide_tasks && ws.tasks_in(&c.id).next().is_some();
            let c_folded = !needs && st.folded.contains(&cid);
            out.push(Row {
                selected: sel(&cid),
                id: cid,
                kind: RowKind::Channel,
                label: c.name.clone(),
                depth: 1,
                fold: (!needs && has_tasks).then_some(c_folded),
                badge: if c_folded || (st.hide_tasks && !needs) {
                    c_needs
                } else {
                    0
                },
                emoji: c.emoji.clone(),
            });
            if !c_folded && (needs || !st.hide_tasks) {
                push_tasks(ws, st, &c.id, needs, 2, &mut out);
            }
        }
    }
    out
}

fn push_tasks(
    ws: &Workspace,
    st: &TreeState,
    channel: &str,
    needs_only: bool,
    depth: u8,
    out: &mut Vec<Row>,
) {
    let mut done = 0;
    let shown = st.show_done.contains(channel);
    for t in ws.tasks_in(channel) {
        if needs_only && t.state != TaskState::NeedsYou {
            continue;
        }
        if t.closed {
            done += 1;
            if !shown {
                continue;
            }
        }
        let id = NodeId::Task(t.id.clone());
        out.push(Row {
            selected: st.selected.as_ref() == Some(&id),
            id,
            kind: RowKind::Task(t.state),
            label: t.title.clone(),
            depth,
            fold: None,
            badge: 0,
            emoji: String::new(),
        });
    }
    if done > 0 && !needs_only {
        let id = NodeId::Done(channel.to_string());
        out.push(Row {
            selected: st.selected.as_ref() == Some(&id),
            id,
            kind: RowKind::Done { count: done, shown },
            label: if shown {
                "Hide done".to_string()
            } else {
                format!("{done} done")
            },
            depth,
            fold: None,
            badge: 0,
            emoji: String::new(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::sample;

    fn labels(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| format!("{}{}", "  ".repeat(r.depth as usize), r.label))
            .collect()
    }

    #[test]
    fn full_tree() {
        let ws = sample();
        let r = rows(&ws, &TreeState::default());
        assert_eq!(
            labels(&r),
            [
                "Home",
                "Personal",
                "  garden",
                "    Task t2",
                "    Task t1",
                "    1 done",
                "  paperwork",
                "Code",
                "  hoomate",
                "    Task t4"
            ]
        );
        // paperwork has no tasks: nothing to fold.
        assert_eq!(r[6].fold, None);
        assert_eq!(r[2].fold, Some(false));
    }

    #[test]
    fn archived_groups_and_channels_leave_the_tree() {
        let mut ws = sample();
        let garden = ws.channels.iter().position(|c| c.name == "garden").unwrap();
        ws.channels[garden].archived = true;
        let code = ws.groups.iter().position(|g| g.name == "Code").unwrap();
        ws.groups[code].archived = true;
        let l = labels(&rows(&ws, &TreeState::default()));
        assert_eq!(l, ["Home", "Personal", "  paperwork"]);
        // Their asks no longer count, and search leaves them out.
        assert_eq!(ws.needs_you(), 0);
        let found = crate::palette::items(&ws, "garden", &[]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn hidden_tasks_leave_counts_on_channels() {
        let ws = sample();
        let st = TreeState {
            hide_tasks: true,
            ..TreeState::default()
        };
        let r = rows(&ws, &st);
        assert!(r.iter().all(|r| !matches!(r.kind, RowKind::Task(_))));
        assert!(
            r.iter()
                .all(|r| r.fold.is_none() || r.kind == RowKind::Group)
        );
        let needs: usize = r.iter().map(|r| r.badge).sum();
        assert_eq!(needs, ws.needs_you());
    }

    #[test]
    fn folded_branches_show_counts() {
        let ws = sample();
        let mut st = TreeState::default();
        st.folded.insert(NodeId::Group("code".into()));
        st.folded.insert(NodeId::Channel("garden".into()));
        let r = rows(&ws, &st);
        assert_eq!(
            labels(&r),
            ["Home", "Personal", "  garden", "  paperwork", "Code"]
        );
        assert_eq!(r[2].badge, 1);
        assert_eq!(r[4].badge, 1);
        assert_eq!(r[1].badge, 0);
    }

    #[test]
    fn needs_you_filter_lists_only_waiting_tasks() {
        let ws = sample();
        let mut st = TreeState {
            filter: Filter::NeedsYou,
            ..TreeState::default()
        };
        // Folding is ignored under the filter.
        st.folded.insert(NodeId::Group("personal".into()));
        let r = rows(&ws, &st);
        assert_eq!(
            labels(&r),
            [
                "Home",
                "Personal",
                "  garden",
                "    Task t2",
                "Code",
                "  hoomate",
                "    Task t4"
            ]
        );
        assert!(r.iter().all(|r| r.fold.is_none()));
    }

    #[test]
    fn done_rows_toggle() {
        let ws = sample();
        let mut st = TreeState::default();
        st.show_done.insert("garden".into());
        let r = rows(&ws, &st);
        let l = labels(&r);
        assert!(l.contains(&"    Task t3".to_string()));
        assert!(l.contains(&"    Hide done".to_string()));
    }

    #[test]
    fn home_lists_its_tasks_and_folds() {
        use hoomate_protocol::{Change, TaskState};
        let mut ws = crate::workspace::tests::sample();
        let home = ws.home().unwrap().id.clone();
        ws.apply_unchecked(Change::Task {
            task: crate::workspace::tests::task("h1", &home, TaskState::NeedsYou, 99),
        });
        let mut st = TreeState::default();
        let r = rows(&ws, &st);
        assert_eq!(r[0].kind, RowKind::Home);
        assert_eq!(r[0].fold, Some(false));
        assert_eq!(r[1].id, NodeId::Task("h1".into()));
        assert_eq!(r[1].depth, 1);
        st.folded.insert(NodeId::Home);
        let r = rows(&ws, &st);
        assert_ne!(r[1].id, NodeId::Task("h1".into()));
        assert!(r[0].badge >= 1);
    }
}

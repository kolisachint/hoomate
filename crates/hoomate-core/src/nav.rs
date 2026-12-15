//! Keyboard moves over the sidebar rows (arrow keys or j/k/h/l on the desktop).

use crate::Workspace;
use crate::tree::{self, NodeId, Row, RowKind, TreeState};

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

/// Where the Mac app opens (Settings › General › On open, show), from
/// [`crate::choices::OPEN_TO`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Home,
    NeedsYou,
    Channel(String),
}

/// What to show when the app opens: `open_to` indexes [`crate::choices::OPEN_TO`]. "Last
/// channel" opens `last` while it is still live and not Home; anything else opens Home.
pub fn start(ws: &Workspace, open_to: usize, last: Option<&str>) -> Start {
    match crate::choices::OPEN_TO.get(open_to).copied() {
        Some("Needs you") => Start::NeedsYou,
        Some("Last channel") => match last {
            Some(c) if ws.is_live(c) && ws.home().is_none_or(|h| h.id != c) => {
                Start::Channel(c.to_string())
            }
            _ => Start::Home,
        },
        _ => Start::Home,
    }
}

/// What pressing Enter (or clicking) on a row asks the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Open {
    /// Show this channel's feed (and close the task pane).
    Channel(String),
    /// Show this task beside its channel.
    Task {
        channel: String,
        task: String,
    },
    /// The row only folds (a group).
    Fold,
    /// The row shows or hides finished tasks.
    ToggleDone,
    Nothing,
}

/// Moves the selection; folds and unfolds on Left and Right. Returns the new rows.
pub fn step(ws: &Workspace, st: &mut TreeState, m: Move) -> Vec<Row> {
    let rows = tree::rows(ws, st);
    if rows.is_empty() {
        st.selected = None;
        return rows;
    }
    let at = st
        .selected
        .as_ref()
        .and_then(|s| rows.iter().position(|r| &r.id == s));
    let Some(i) = at else {
        st.selected = Some(rows[0].id.clone());
        return tree::rows(ws, st);
    };
    match m {
        Move::Up => st.selected = Some(rows[i.saturating_sub(1)].id.clone()),
        Move::Down => st.selected = Some(rows[(i + 1).min(rows.len() - 1)].id.clone()),
        Move::First => st.selected = Some(rows[0].id.clone()),
        Move::Last => st.selected = Some(rows[rows.len() - 1].id.clone()),
        Move::Left => {
            let row = &rows[i];
            if row.fold == Some(false) {
                st.folded.insert(row.id.clone());
            } else if let Some(p) = parent(&rows, i) {
                st.selected = Some(rows[p].id.clone());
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
    tree::rows(ws, st)
}

/// The nearest row above `i` that is less deep.
fn parent(rows: &[Row], i: usize) -> Option<usize> {
    let d = rows[i].depth;
    (0..i).rev().find(|&j| rows[j].depth < d)
}

/// What the selected row opens.
pub fn open(ws: &Workspace, st: &mut TreeState) -> Open {
    let Some(sel) = st.selected.clone() else {
        return Open::Nothing;
    };
    let rows = tree::rows(ws, st);
    let Some(row) = rows.iter().find(|r| r.id == sel) else {
        return Open::Nothing;
    };
    activate(ws, st, row)
}

/// What clicking `row` opens. Folding rows fold; "done" rows toggle.
pub fn activate(ws: &Workspace, st: &mut TreeState, row: &Row) -> Open {
    st.selected = Some(row.id.clone());
    match (&row.id, row.kind) {
        (NodeId::Group(_), _) => {
            if !st.folded.remove(&row.id) {
                st.folded.insert(row.id.clone());
            }
            Open::Fold
        }
        (NodeId::Done(c), RowKind::Done { .. }) => {
            if !st.show_done.remove(c) {
                st.show_done.insert(c.clone());
            }
            Open::ToggleDone
        }
        (NodeId::Task(t), _) => match ws.task(t) {
            Some(task) => Open::Task {
                channel: task.channel_id.clone(),
                task: t.clone(),
            },
            None => Open::Nothing,
        },
        _ => match row.channel_id(ws) {
            Some(c) => Open::Channel(c),
            None => Open::Nothing,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_opens_where_settings_say() {
        let ws = crate::workspace::tests::sample();
        assert_eq!(start(&ws, 0, Some("garden")), Start::Home);
        assert_eq!(start(&ws, 2, None), Start::NeedsYou);
        let live = ws
            .channels
            .iter()
            .find(|c| !c.home)
            .map(|c| c.id.clone())
            .unwrap();
        assert_eq!(start(&ws, 1, Some(&live)), Start::Channel(live.clone()));
        assert_eq!(start(&ws, 1, Some("gone")), Start::Home);
        assert_eq!(start(&ws, 1, None), Start::Home);
        assert_eq!(start(&ws, 9, Some(&live)), Start::Home);
    }
    use crate::workspace::tests::sample;

    fn sel(st: &TreeState) -> NodeId {
        st.selected.clone().unwrap()
    }

    #[test]
    fn walks_down_and_up() {
        let ws = sample();
        let mut st = TreeState::default();
        step(&ws, &mut st, Move::Down);
        assert_eq!(sel(&st), NodeId::Home);
        step(&ws, &mut st, Move::Down);
        step(&ws, &mut st, Move::Down);
        assert_eq!(sel(&st), NodeId::Channel("garden".into()));
        step(&ws, &mut st, Move::Up);
        assert_eq!(sel(&st), NodeId::Group("personal".into()));
        step(&ws, &mut st, Move::Last);
        assert_eq!(sel(&st), NodeId::Task("t4".into()));
        step(&ws, &mut st, Move::Down);
        assert_eq!(sel(&st), NodeId::Task("t4".into()));
    }

    #[test]
    fn left_folds_then_climbs_right_unfolds_then_descends() {
        let ws = sample();
        let mut st = TreeState {
            selected: Some(NodeId::Task("t1".into())),
            ..TreeState::default()
        };
        step(&ws, &mut st, Move::Left);
        assert_eq!(sel(&st), NodeId::Channel("garden".into()));
        step(&ws, &mut st, Move::Left);
        assert!(st.folded.contains(&NodeId::Channel("garden".into())));
        step(&ws, &mut st, Move::Left);
        assert_eq!(sel(&st), NodeId::Group("personal".into()));
        step(&ws, &mut st, Move::Down);
        step(&ws, &mut st, Move::Right);
        assert!(!st.folded.contains(&NodeId::Channel("garden".into())));
        step(&ws, &mut st, Move::Right);
        assert_eq!(sel(&st), NodeId::Task("t2".into()));
    }

    #[test]
    fn open_rows() {
        let ws = sample();
        let mut st = TreeState {
            selected: Some(NodeId::Task("t2".into())),
            ..TreeState::default()
        };
        assert_eq!(
            open(&ws, &mut st),
            Open::Task {
                channel: "garden".into(),
                task: "t2".into()
            }
        );
        st.selected = Some(NodeId::Home);
        assert_eq!(open(&ws, &mut st), Open::Channel("home".into()));
        st.selected = Some(NodeId::Group("code".into()));
        assert_eq!(open(&ws, &mut st), Open::Fold);
        assert!(st.folded.contains(&NodeId::Group("code".into())));
        st.selected = Some(NodeId::Done("garden".into()));
        assert_eq!(open(&ws, &mut st), Open::ToggleDone);
        assert!(st.show_done.contains("garden"));
    }

    #[test]
    fn empty_tree_clears_selection() {
        let ws = Workspace::default();
        let mut st = TreeState {
            selected: Some(NodeId::Home),
            ..TreeState::default()
        };
        assert!(step(&ws, &mut st, Move::Down).is_empty());
        assert_eq!(st.selected, None);
    }
}

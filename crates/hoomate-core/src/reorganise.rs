//! Reorganising the tree: what a row's menu offers, and the request each action sends.
//!
//! The rules (v2 spec, section 7):
//!
//! - A group can be added, renamed, given an emoji, moved up or down, and removed only while it
//!   holds no channel that is not archived. A removed group is archived: Settings › Channels
//!   lists it to restore.
//! - A channel can be renamed (its folder keeps its name), given an emoji, moved within its group
//!   or into another, and archived. Archiving is refused while one of its tasks is working.
//! - A task can be renamed and closed. It does not move between channels.
//! - Home has no menu.
//!
//! Every app (GPUI and the iPhone app through `hoomate-ffi`) builds its menus, its drag and drop
//! and its checks from here, and the host checks the same rules again.

use hoomate_protocol::{ClientMessage, TaskState};

use crate::Workspace;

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

/// A row that can be reorganised. Home and the "N closed" rows are none: the sidebar's and the
/// tree's ids turn into one with `Node::from_sidebar` and `Node::from_tree`, which gives `None` for those.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Node {
    Group(String),
    Channel(String),
    Task(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Rename,
    ChangeEmoji,
    /// Pick another group for a channel.
    MoveToGroup,
    MoveUp,
    MoveDown,
    /// Remove an empty group.
    Remove,
    /// Archive a channel.
    Archive,
    /// Close a task.
    Close,
    /// Put a closed task back on the list.
    Reopen,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Rename => "Rename",
            Action::ChangeEmoji => "Change emoji",
            Action::MoveToGroup => "Move to group",
            Action::MoveUp => "Move up",
            Action::MoveDown => "Move down",
            Action::Remove => "Remove group",
            Action::Archive => "Archive channel",
            Action::Close => "Close task",
            Action::Reopen => "Reopen task",
        }
    }
}

/// One line of a row's menu. A disabled line says why in `why`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub action: Action,
    pub enabled: bool,
    pub why: Option<String>,
}

fn item(action: Action, refusal: Option<String>) -> MenuItem {
    MenuItem {
        action,
        enabled: refusal.is_none(),
        why: refusal,
    }
}

/// The menu for a sidebar row, top down. Empty for Home and the "N closed" rows.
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
            vec![
                item(Action::Rename, None),
                item(Action::ChangeEmoji, None),
                item(Action::MoveUp, at_edge(pos, false)),
                item(Action::MoveDown, at_edge(pos, true)),
                item(Action::Remove, group_in_use(ws, g)),
            ]
        }
        Node::Channel(c) if ws.channel(c).is_some_and(|c| !c.home && !c.archived) => {
            let pos = channel_position(ws, c);
            vec![
                item(Action::Rename, None),
                item(Action::ChangeEmoji, None),
                item(
                    Action::MoveToGroup,
                    (ws.live_groups().count() < 2).then(|| "There is no other group.".to_string()),
                ),
                item(Action::MoveUp, at_edge(pos, false)),
                item(Action::MoveDown, at_edge(pos, true)),
                item(Action::Archive, task_running(ws, c)),
            ]
        }
        Node::Task(t) => match ws.task(t) {
            Some(task) => vec![
                item(Action::Rename, None),
                if is_closed(task) {
                    item(Action::Reopen, None)
                } else {
                    item(Action::Close, None)
                },
            ],
            None => vec![],
        },
        _ => vec![],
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
        return Some("Home cannot be archived.".into());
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
            let mut channel = ws.channel(c).filter(|c| !c.home)?.clone();
            channel.name = name;
            Some(ClientMessage::EditChannel {
                channel: Box::new(channel),
            })
        }
        Node::Task(t) => Some(ClientMessage::RenameTask {
            task_id: t.clone(),
            title: name,
        }),
    }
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
            let mut channel = ws.channel(c).filter(|c| !c.home)?.clone();
            channel.emoji = emoji;
            Some(ClientMessage::EditChannel {
                channel: Box::new(channel),
            })
        }
        _ => None,
    }
}

/// The request for Remove (group), Archive (channel), or Close or Reopen (task).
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
        Node::Task(t) => close_or_reopen(ws.task(t)?),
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
    if c.home || c.archived || c.group_id == group_id || ws.group(group_id)?.archived {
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
        Node::Channel(c) => ws.channel(c).is_some_and(|c| !c.home && !c.archived),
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
            if t.home || t.archived {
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
    /// The row of the v2 desktop sidebar, if it can be reorganised.
    pub fn from_sidebar(id: &crate::sidebar::NodeId) -> Option<Node> {
        use crate::sidebar::NodeId as S;
        match id {
            S::Group(g) => Some(Node::Group(g.clone())),
            S::Channel(c) => Some(Node::Channel(c.clone())),
            S::Task(t) => Some(Node::Task(t.clone())),
            S::Home | S::NeedsYou | S::Closed(_) => None,
        }
    }

    /// The row of the iPhone's tree, if it can be reorganised.
    pub fn from_tree(id: &crate::tree::NodeId) -> Option<Node> {
        use crate::tree::NodeId as T;
        match id {
            T::Group(g) => Some(Node::Group(g.clone())),
            T::Channel(c) => Some(Node::Channel(c.clone())),
            T::Task(t) => Some(Node::Task(t.clone())),
            T::Home | T::Done(_) => None,
        }
    }
}

fn is_closed(t: &hoomate_protocol::Task) -> bool {
    t.closed
}

fn close_or_reopen(t: &hoomate_protocol::Task) -> Option<ClientMessage> {
    let task_id = t.id.clone();
    Some(if t.closed {
        ClientMessage::Reopen { task_id }
    } else {
        ClientMessage::Close { task_id }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::sample;
    use hoomate_protocol::Change;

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

    #[test]
    fn menus_follow_the_rules() {
        let ws = sample();
        // Personal is the first group and holds channels.
        assert_eq!(
            enabled(&ws, &gr("personal")),
            [
                (Action::Rename, true),
                (Action::ChangeEmoji, true),
                (Action::MoveUp, false),
                (Action::MoveDown, true),
                (Action::Remove, false),
            ]
        );
        let why = menu(&ws, &gr("personal")).pop().unwrap().why.unwrap();
        assert_eq!(why, "Move or archive its 2 channels first.");
        // Garden has a working task: it cannot be archived.
        let garden = enabled(&ws, &ch("garden"));
        assert_eq!(garden.last(), Some(&(Action::Archive, false)));
        assert_eq!(garden[2], (Action::MoveToGroup, true));
        // Paperwork is idle and last in its group.
        let paper = enabled(&ws, &ch("paperwork"));
        assert_eq!(paper[4], (Action::MoveDown, false));
        assert_eq!(paper[5], (Action::Archive, true));
        // Home has no menu.
        assert!(menu(&ws, &ch("home")).is_empty());
        // A task is renamed and closed; a closed one comes back with Reopen.
        assert_eq!(
            enabled(&ws, &Node::Task("t2".into())),
            [(Action::Rename, true), (Action::Close, true)]
        );
        assert_eq!(
            enabled(&ws, &Node::Task("t3".into())),
            [(Action::Rename, true), (Action::Reopen, true)]
        );
    }

    #[test]
    fn archived_rows_are_left_out() {
        let mut ws = sample();
        let mut code = ws.group("code").unwrap().clone();
        let mut hoomate = ws.channel("hoomate").unwrap().clone();
        hoomate.archived = true;
        ws.apply_unchecked(Change::Channel { channel: hoomate });
        // Code is now empty, so it can be removed; then garden has nowhere to move.
        assert_eq!(enabled(&ws, &gr("code"))[4], (Action::Remove, true));
        assert!(menu(&ws, &ch("hoomate")).is_empty());
        code.archived = true;
        ws.apply_unchecked(Change::Group { group: code });
        assert_eq!(enabled(&ws, &ch("garden"))[2], (Action::MoveToGroup, false));
        assert_eq!(enabled(&ws, &gr("personal"))[3], (Action::MoveDown, false));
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
        assert_eq!(rename(&ws, &ch("home"), "Inbox"), None);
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

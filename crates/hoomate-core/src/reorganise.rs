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

use hoomate_protocol::ClientMessage;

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
/// tree's ids turn into one with `Node::from`, which gives `None` for those.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Node {
    Group(String),
    Channel(String),
    Task(String),
}

/// The group's place among the groups the sidebar shows, and how many there are.
pub fn group_position(ws: &Workspace, group_id: &str) -> Option<(usize, usize)> {
    let list: Vec<_> = shown_groups(ws).collect();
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

/// The request that moves a channel to the bottom of another group.
pub fn move_to_group(ws: &Workspace, channel_id: &str, group_id: &str) -> Option<ClientMessage> {
    let c = ws.channel(channel_id)?;
    if c.home || c.group_id == group_id || ws.group(group_id).is_none() {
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
        Node::Group(g) => ws.group(g).is_some(),
        Node::Channel(c) => ws.channel(c).is_some_and(|c| !c.home),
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
            if t.home {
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
    let shown: Vec<String> = shown_groups(ws).map(|g| g.id.clone()).collect();
    place_among(&all, &shown, group_id, to_index)
}

/// The groups the sidebar shows, in order.
fn shown_groups(ws: &Workspace) -> impl Iterator<Item = &hoomate_protocol::Group> {
    ws.groups.iter()
}

impl Node {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::sample;
    use hoomate_protocol::Change;

    fn ch(id: &str) -> Node {
        Node::Channel(id.into())
    }

    fn gr(id: &str) -> Node {
        Node::Group(id.into())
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

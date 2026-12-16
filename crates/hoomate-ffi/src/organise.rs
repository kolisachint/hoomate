//! Reorganising the sidebar from the iPhone: each row's menu, add, rename, emoji, move, drag and
//! drop, and remove. Thin wrappers: the rules and the requests come from
//! `hoomate_core::reorganise`, so the iPhone offers exactly what the Mac and Linux apps offer.
//!
//! A row is named by the same key the sidebar gives (`SidebarRow::key`): "group:<id>",
//! "channel:<id>" or "task:<id>". Home, Needs you and the "N closed" rows have no menu.
//!
//! A call that the rules refuse before sending returns `HoomateError::Refused`. A request the
//! host refuses comes back through `ClientListener::on_refused`.

use hoomate_core::Workspace;
use hoomate_core::reorganise::{self as rules, Action, Node};
use hoomate_protocol::ClientMessage;

use crate::{HoomateClient, HoomateError, count, node};

/// What a menu line does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OrganiseAction {
    /// Opens the rename field.
    Rename,
    /// Opens the emoji picker.
    ChangeEmoji,
    /// Opens the new-channel sheet with this group picked.
    NewChannel,
    /// Opens the channel in Settings › Channels.
    Settings,
    MoveUp,
    MoveDown,
    /// Moves a channel into the group in `MenuEntry::target`.
    MoveToGroup,
    /// Removes an empty group.
    Remove,
    /// Archives a channel.
    Archive,
    /// Stops a working task.
    Stop,
    /// Starts the task over in a new session.
    Restart,
    /// Copies the line that opens the task's session (`TaskInfo::session_command`).
    CopySession,
    /// Closes a task.
    Close,
    /// Puts a closed task back.
    Reopen,
}

impl From<Action> for OrganiseAction {
    fn from(a: Action) -> Self {
        match a {
            Action::Rename => OrganiseAction::Rename,
            Action::ChangeEmoji => OrganiseAction::ChangeEmoji,
            Action::NewChannel => OrganiseAction::NewChannel,
            Action::Settings => OrganiseAction::Settings,
            Action::MoveToGroup => OrganiseAction::MoveToGroup,
            Action::MoveUp => OrganiseAction::MoveUp,
            Action::MoveDown => OrganiseAction::MoveDown,
            Action::Remove => OrganiseAction::Remove,
            Action::Archive => OrganiseAction::Archive,
            Action::Stop => OrganiseAction::Stop,
            Action::Restart => OrganiseAction::Restart,
            Action::CopySession => OrganiseAction::CopySession,
            Action::Close => OrganiseAction::Close,
            Action::Reopen => OrganiseAction::Reopen,
        }
    }
}

/// One line of a row's menu. A disabled line says why in `why`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MenuEntry {
    pub action: OrganiseAction,
    pub label: String,
    pub enabled: bool,
    pub why: Option<String>,
    /// The group id of a "Move to" line.
    pub target: Option<String>,
    /// A thin line goes above this entry.
    pub line_above: bool,
    /// It removes, archives or stops: drawn in red.
    pub danger: bool,
}

impl From<rules::MenuItem> for MenuEntry {
    fn from(m: rules::MenuItem) -> Self {
        MenuEntry {
            action: m.action.into(),
            label: m.label,
            enabled: m.enabled,
            why: m.why,
            target: m.target,
            line_above: m.line_above,
            danger: m.danger,
        }
    }
}

/// A group the sidebar shows, for the add-channel sheet and "Move to group".
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GroupInfo {
    pub id: String,
    pub name: String,
    /// Empty: the app's default.
    pub emoji: String,
    /// Channels in it that are not archived.
    pub channels: u32,
}

/// The emoji grid of the picker. Any other emoji can be typed in its field.
#[uniffi::export]
pub fn emoji_grid() -> Vec<String> {
    rules::EMOJI.iter().map(|e| e.to_string()).collect()
}

/// A name as the host keeps it (one line, trimmed, at most 80 characters), or `None` when
/// nothing is left. The sheets grey out Save on `None`.
#[uniffi::export]
pub fn clean_name(name: String) -> Option<String> {
    rules::clean_name(&name)
}

/// An emoji as the host keeps it, or `None` when it is not an emoji.
#[uniffi::export]
pub fn clean_emoji(emoji: String) -> Option<String> {
    rules::clean_emoji(&emoji)
}

fn organise_node(key: &str) -> Option<Node> {
    Node::from_sidebar(&node(key)?)
}

fn group_info(ws: &Workspace, g: &hoomate_protocol::Group) -> GroupInfo {
    GroupInfo {
        id: g.id.clone(),
        name: g.name.clone(),
        emoji: g.emoji.clone(),
        channels: count(ws.channels_in(&g.id).count()),
    }
}

fn refused(reason: &str) -> HoomateError {
    HoomateError::Refused {
        reason: reason.to_string(),
    }
}

#[uniffi::export]
impl HoomateClient {
    /// The menu for a tree row, top down. Empty for Home and the "N done" rows.
    pub fn row_menu(&self, row_key: String) -> Vec<MenuEntry> {
        let Some(n) = organise_node(&row_key) else {
            return Vec::new();
        };
        self.client.with_workspace(|ws| {
            rules::menu(ws, &n)
                .into_iter()
                .map(MenuEntry::from)
                .collect()
        })
    }

    /// Runs a menu entry that acts at once (move, move to group, remove, archive, stop,
    /// restart, close, reopen). Rename, Change emoji, New channel here, Channel settings and
    /// Copy session line open something in the app first, so they are refused here.
    pub fn run_menu_entry(&self, row_key: String, entry: MenuEntry) -> Result<(), HoomateError> {
        let n = organise_node(&row_key).ok_or_else(|| refused("This row has no menu."))?;
        let m = self.client.with_workspace(|ws| {
            let line = rules::menu(ws, &n).into_iter().find(|l| {
                OrganiseAction::from(l.action) == entry.action && l.target == entry.target
            })?;
            if !line.enabled {
                return Some(Err(line.why.unwrap_or_default()));
            }
            rules::request(ws, &n, &line).map(Ok)
        });
        match m {
            Some(Ok(m)) => self.send(m),
            Some(Err(why)) => Err(refused(&why)),
            None => Err(refused("The app opens this one itself.")),
        }
    }

    /// The groups the tree shows, in order.
    pub fn groups(&self) -> Vec<GroupInfo> {
        self.client
            .with_workspace(|ws| ws.live_groups().map(|g| group_info(ws, g)).collect())
    }

    /// The groups a channel can move to: every shown group but its own.
    pub fn other_groups(&self, channel_id: String) -> Vec<GroupInfo> {
        self.client.with_workspace(|ws| {
            rules::other_groups(ws, &channel_id)
                .map(|g| group_info(ws, g))
                .collect()
        })
    }

    /// Adds a group at the bottom of the tree.
    pub fn add_group(&self, name: String, emoji: String) -> Result<(), HoomateError> {
        let name = rules::clean_name(&name).ok_or_else(|| refused("A group needs a name."))?;
        let emoji = rules::clean_emoji(&emoji).ok_or_else(|| refused("That is not an emoji."))?;
        self.send(ClientMessage::AddGroup { name, emoji })
    }

    /// Adds a channel to a group, with an emoji and a one-line description (both may be empty).
    /// hoomate makes its folder; Settings › Channels changes it.
    pub fn add_channel(
        &self,
        group_id: String,
        name: String,
        emoji: String,
        description: String,
    ) -> Result<(), HoomateError> {
        let name = rules::clean_name(&name).ok_or_else(|| refused("A channel needs a name."))?;
        let emoji = rules::clean_emoji(&emoji).ok_or_else(|| refused("That is not an emoji."))?;
        self.send(ClientMessage::AddChannel {
            group: String::new(),
            name,
            folder: None,
            group_id: Some(group_id),
            emoji,
            description: description.trim().to_string(),
            group_emoji: String::new(),
        })
    }

    /// Renames a group, a channel (its folder keeps its name) or a task.
    pub fn rename_row(&self, row_key: String, name: String) -> Result<(), HoomateError> {
        self.organise(
            &row_key,
            |ws, n| rules::rename(ws, n, &name),
            "A name is needed.",
        )
    }

    /// Sets a group's or a channel's emoji. Empty goes back to the default.
    pub fn set_row_emoji(&self, row_key: String, emoji: String) -> Result<(), HoomateError> {
        self.organise(
            &row_key,
            |ws, n| rules::set_emoji(ws, n, &emoji),
            "That is not an emoji.",
        )
    }

    /// Removes an empty group, archives a channel, or closes or reopens a task.
    pub fn remove_row(&self, row_key: String) -> Result<(), HoomateError> {
        let why = self.client.with_workspace(|ws| {
            let n = organise_node(&row_key)?;
            let last = rules::menu(ws, &n).pop()?;
            (!last.enabled).then(|| last.why.unwrap_or_default())
        });
        if let Some(why) = why {
            return Err(refused(&why));
        }
        self.organise(&row_key, rules::remove, "This row cannot be removed.")
    }

    /// Moves a group or a channel one place up or down.
    pub fn move_row(&self, row_key: String, down: bool) -> Result<(), HoomateError> {
        let edge = if down {
            "It is already at the bottom."
        } else {
            "It is already at the top."
        };
        self.organise(&row_key, |ws, n| rules::move_step(ws, n, down), edge)
    }

    /// Moves a channel into another group, at its end.
    pub fn move_to_group(&self, channel_id: String, group_id: String) -> Result<(), HoomateError> {
        let m = self
            .client
            .with_workspace(|ws| rules::move_to_group(ws, &channel_id, &group_id));
        self.send(m.ok_or_else(|| refused("The channel cannot move there."))?)
    }

    /// Whether a row can be picked up: groups and channels, not Home, tasks or archived rows.
    pub fn can_drag(&self, row_key: String) -> bool {
        organise_node(&row_key)
            .is_some_and(|n| self.client.with_workspace(|ws| rules::can_drag(ws, &n)))
    }

    /// Whether `dragged` would land if dropped on `onto` (the app shows the drop line).
    pub fn can_drop(&self, dragged: String, onto: String) -> bool {
        match (organise_node(&dragged), organise_node(&onto)) {
            (Some(d), Some(o)) => self
                .client
                .with_workspace(|ws| rules::drop_on(ws, &d, &o).is_some()),
            _ => false,
        }
    }

    /// Drops `dragged` on `onto`: a group before another group, a channel before another
    /// channel (in that channel's group), or a channel at the end of a group.
    pub fn drop_row(&self, dragged: String, onto: String) -> Result<(), HoomateError> {
        let m = match (organise_node(&dragged), organise_node(&onto)) {
            (Some(d), Some(o)) => self.client.with_workspace(|ws| rules::drop_on(ws, &d, &o)),
            _ => None,
        };
        self.send(m.ok_or_else(|| refused("It cannot go there."))?)
    }
}

impl HoomateClient {
    fn organise(
        &self,
        row_key: &str,
        build: impl Fn(&Workspace, &Node) -> Option<ClientMessage>,
        why: &str,
    ) -> Result<(), HoomateError> {
        let n = organise_node(row_key).ok_or_else(|| refused("This row has no menu."))?;
        let m = self.client.with_workspace(|ws| build(ws, &n));
        self.send(m.ok_or_else(|| refused(why))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_turn_into_nodes() {
        assert_eq!(organise_node("group:g1"), Some(Node::Group("g1".into())));
        assert_eq!(
            organise_node("channel:c2"),
            Some(Node::Channel("c2".into()))
        );
        assert_eq!(organise_node("task:t3"), Some(Node::Task("t3".into())));
        assert_eq!(organise_node("home"), None);
        assert_eq!(organise_node("done:c2"), None);
        assert!(emoji_grid().len() >= 30);
        assert_eq!(
            clean_name("  Seed   kits ".into()).as_deref(),
            Some("Seed kits")
        );
        assert_eq!(clean_emoji("abc".into()), None);
    }
}

//! Add channels, move groups and channels, and rename tasks.
//!
//! The rules live in `hoomate_core::reorganise`, so the apps grey out what the host would refuse.
//! The host checks them again here. A refusal goes back, in plain words, to the client that
//! asked.

use hoomate_core::reorganise as rules;
use hoomate_protocol::{Author, Change, Channel, ClientMessage, Group, Place};

use super::Host;

type Done = Result<(), String>;

/// How a new channel (and the group made for it) looks in the apps.
#[derive(Debug, Default)]
struct Looks {
    emoji: String,
    description: String,
    group_emoji: String,
}

impl Host {
    /// Handles one reorganise request. `Some` is the refusal for the client that asked.
    pub(super) fn reorganise(&mut self, m: ClientMessage) -> Option<String> {
        let done = match m {
            ClientMessage::AddChannel {
                group,
                name,
                folder,
                group_id,
                emoji,
                description,
                group_emoji,
            } => self.add_channel(
                group_id.as_deref(),
                &group,
                &name,
                folder.as_deref(),
                Looks {
                    emoji,
                    description,
                    group_emoji,
                },
            ),
            ClientMessage::MoveGroup { group_id, to_index } => {
                self.move_group(&group_id, to_index as usize)
            }
            ClientMessage::MoveChannel {
                channel_id,
                group_id,
                to_index,
            } => self.move_channel(&channel_id, &group_id, to_index as usize),
            ClientMessage::RenameTask { task_id, title } => self.rename_task(&task_id, &title),
            _ => Ok(()),
        };
        done.err()
    }

    /// A refusal when `m` would start or wake work in an archived channel. An archived channel
    /// keeps its history; Settings › Channels restores it.
    pub(super) fn archived_target(&self, m: &ClientMessage) -> Option<String> {
        let ws = &self.store.ws;
        let channel_id = match m {
            ClientMessage::Ask {
                task_id: Some(t), ..
            }
            | ClientMessage::Reply { task_id: t, .. }
            | ClientMessage::Answer { task_id: t, .. }
            | ClientMessage::Resume { task_id: t }
            | ClientMessage::Restart { task_id: t }
            | ClientMessage::Reopen { task_id: t } => ws.task(t)?.channel_id.clone(),
            ClientMessage::Ask { channel_id, .. }
            | ClientMessage::AnswerChannel { channel_id, .. }
            | ClientMessage::StartFresh { channel_id }
            | ClientMessage::GoBack { channel_id, .. }
            | ClientMessage::AddArtefacts { channel_id, .. } => channel_id.clone(),
            _ => return None,
        };
        let c = ws.channel(&channel_id)?;
        let place = if c.chat {
            "Chat"
        } else {
            "Settings › Channels"
        };
        (!ws.is_live(&channel_id)).then(|| match c.deleted_at {
            Some(_) => format!("{} was deleted.", c.name),
            None => format!("{} is archived. Restore it in {place} first.", c.name),
        })
    }

    /// A group that takes channels: it exists and is not archived.
    pub(super) fn group_or_refuse(&self, group_id: &str) -> Result<Group, String> {
        let g = self.store.ws.group(group_id).cloned().ok_or_else(|| {
            "That group is gone. It may have changed on another device.".to_string()
        })?;
        if g.archived {
            return Err(format!("{} is archived. Restore it first.", g.name));
        }
        Ok(g)
    }

    fn channel_or_refuse(&self, channel_id: &str) -> Result<Channel, String> {
        let c = self.store.ws.channel(channel_id).cloned().ok_or_else(|| {
            "That channel is gone. It may have changed on another device.".to_string()
        })?;
        if c.chat {
            return Err("A chat is in no group.".into());
        }
        if c.home {
            return Err("General stays where it is.".into());
        }
        Ok(c)
    }

    pub(super) fn channel_name_free(&self, group_id: &str, name: &str, except: &str) -> Done {
        let taken = self
            .store
            .ws
            .channels_in(group_id)
            .any(|c| c.id != except && c.name.eq_ignore_ascii_case(name));
        if taken {
            let group = self
                .store
                .ws
                .group(group_id)
                .map(|g| g.name.clone())
                .unwrap_or_default();
            return Err(format!("{group} has a channel called {name} already."));
        }
        Ok(())
    }

    // ---- channels -----------------------------------------------------------------------

    /// Adds a channel to a group: by id (the apps), or by name, made when missing (the CLI).
    fn add_channel(
        &mut self,
        group_id: Option<&str>,
        group: &str,
        name: &str,
        folder: Option<&str>,
        looks: Looks,
    ) -> Done {
        let name = rules::clean_name(name).ok_or("A channel needs a name.")?;
        let group_id = match group_id {
            Some(id) => self.group_or_refuse(id)?.id,
            None => {
                let group = rules::clean_name(group).ok_or("Pick a group for the channel.")?;
                let found = self
                    .store
                    .ws
                    .live_groups()
                    .find(|g| g.name.eq_ignore_ascii_case(&group))
                    .map(|g| g.id.clone());
                match found {
                    Some(id) => id,
                    None => {
                        let id = self.store.id("g");
                        self.store.commit(Change::Group {
                            group: Group {
                                id: id.clone(),
                                name: group,
                                emoji: rules::clean_emoji(&looks.group_emoji).unwrap_or_default(),
                                ..Default::default()
                            },
                        });
                        id
                    }
                }
            }
        };
        self.channel_name_free(&group_id, &name, "")?;
        let group_name = self.group_or_refuse(&group_id)?.name;
        let folder = match folder.map(str::trim).filter(|f| !f.is_empty()) {
            Some(f) => {
                let path = crate::config::expand_home(f);
                let _ = std::fs::create_dir_all(&path);
                path.to_string_lossy().into_owned()
            }
            None => self.free_folder(&format!("{group_name}-{name}")),
        };
        let id = self.store.id("c");
        self.store.commit(Change::Channel {
            channel: Channel {
                id: id.clone(),
                group_id,
                name,
                folder: folder.clone(),
                emoji: rules::clean_emoji(&looks.emoji).unwrap_or_default(),
                description: looks.description.trim().to_string(),
                ..Default::default()
            },
        });
        self.say(
            Place::Channel(id),
            Author::Coordinator,
            "Tell me what you want done here. Work happens in this channel's own folder, which its settings show.",
            None,
        );
        Ok(())
    }

    /// A folder for a new channel that no other channel uses and that holds nothing: a renamed
    /// channel keeps its folder, and a deleted one leaves its artefacts. The next one gets `-2`.
    pub(super) fn free_folder(&self, name: &str) -> String {
        let used = |f: &str| {
            let ws = &self.store.ws;
            ws.channels.iter().any(|c| c.folder == f)
                || ws.artefacts.iter().any(|a| a.folder == f)
                || std::fs::read_dir(f).is_ok_and(|mut d| d.next().is_some())
        };
        let name = match (1..)
            .map(|n| match n {
                1 => name.to_string(),
                n => format!("{name}-{n}"),
            })
            .find(|n| !used(&self.folder_path(n)))
        {
            Some(n) => n,
            None => name.to_string(),
        };
        self.folder_for(&name)
    }

    fn move_channel(&mut self, channel_id: &str, group_id: &str, to: usize) -> Done {
        let mut c = self.channel_or_refuse(channel_id)?;
        self.group_or_refuse(group_id)?;
        if c.group_id != group_id {
            self.channel_name_free(group_id, &c.name, channel_id)?;
        }
        let channels = rules::channel_order_after_move(&self.store.ws, channel_id, group_id, to);
        if c.group_id != group_id {
            c.group_id = group_id.into();
            self.store.commit(Change::Channel { channel: c });
        }
        let now: Vec<String> = self
            .store
            .ws
            .channels
            .iter()
            .map(|c| c.id.clone())
            .collect();
        if channels != now {
            self.store.commit(Change::Order {
                groups: vec![],
                channels,
            });
        }
        Ok(())
    }

    // ---- groups -------------------------------------------------------------------------

    fn move_group(&mut self, group_id: &str, to: usize) -> Done {
        self.group_or_refuse(group_id)?;
        let groups = rules::group_order_after_move(&self.store.ws, group_id, to);
        let now: Vec<String> = self.store.ws.groups.iter().map(|g| g.id.clone()).collect();
        if groups != now {
            self.store.commit(Change::Order {
                groups,
                channels: vec![],
            });
        }
        Ok(())
    }

    // ---- tasks --------------------------------------------------------------------------

    /// Names you set win: the task keeps its place in the list, and the agent never renames it
    /// again.
    fn rename_task(&mut self, task_id: &str, title: &str) -> Done {
        let mut t = self.task(task_id).ok_or("That task is gone.")?;
        let title = rules::clean_name(title).ok_or("A task needs a name.")?;
        if t.title == title && t.named_by_you {
            return Ok(());
        }
        t.title = title;
        t.named_by_you = true;
        self.put_as_is(t);
        Ok(())
    }
}

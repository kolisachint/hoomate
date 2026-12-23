//! What a channel's or chat's agent remembers: the host keeps the list, clears it, goes back to a
//! checkpoint, and hands it to a new session.
//!
//! hoocode's session holds the conversation. When the person changes the list, the session goes
//! and the next message carries what is left, as text ([`context::hand_over`]). The messages in
//! the feed never change.

use hoomate_core::context;
use hoomate_engine::channel_key;
use hoomate_protocol::{
    Author, Change, Channel, ClientMessage, Context, ContextItem, ContextKind, Message, Note,
    Place, SessionRef,
};

use super::{EngineCmd, Host};

type Done = Result<(), String>;

/// How the context stood before the last change, for Undo.
pub(super) struct Before {
    context: Context,
    session: Option<SessionRef>,
    /// The line the change left in the feed.
    line: Option<String>,
}

impl Host {
    /// Changes a channel or chat in place, if it is there.
    pub(crate) fn change_channel(&mut self, id: &str, how: impl FnOnce(&mut Channel)) {
        let Some(old) = self.store.ws.channel(id) else {
            return;
        };
        let mut c = old.clone();
        how(&mut c);
        if c != *old {
            self.store.commit(Change::Channel { channel: c });
        }
    }

    /// Handles a request about the context. `Err` is the refusal.
    pub(super) fn memory(&mut self, m: ClientMessage) -> Done {
        match m {
            ClientMessage::StartFresh { channel_id } => self.start_fresh(&channel_id),
            ClientMessage::SaveCheckpoint { channel_id, name } => {
                self.save_checkpoint(&channel_id, &name)
            }
            ClientMessage::GoBack {
                channel_id,
                checkpoint_id,
            } => self.go_back(&channel_id, &checkpoint_id),
            ClientMessage::RenameCheckpoint {
                channel_id,
                checkpoint_id,
                name,
            } => {
                let name = context::short(&name, 60);
                if name.is_empty() {
                    return Err("Give it a name first.".into());
                }
                self.change_channel(&channel_id, |c| {
                    for p in &mut c.context.checkpoints {
                        if p.id == checkpoint_id {
                            p.name = name.clone();
                            p.auto = false;
                        }
                    }
                });
                Ok(())
            }
            ClientMessage::DeleteCheckpoint {
                channel_id,
                checkpoint_id,
            } => {
                self.keep_before(&channel_id, None);
                self.change_channel(&channel_id, |c| {
                    c.context.checkpoints.retain(|p| p.id != checkpoint_id);
                });
                Ok(())
            }
            ClientMessage::Pin {
                channel_id,
                kind,
                id,
                on,
            } => self.pin(&channel_id, kind, &id, on),
            ClientMessage::Remember {
                channel_id,
                kind,
                id,
                on,
            } => self.remember_or_not(&channel_id, kind, &id, on),
            ClientMessage::UndoContext { channel_id } => self.undo_context(&channel_id),
            _ => Ok(()),
        }
    }

    fn keep_before(&mut self, channel_id: &str, line: Option<String>) {
        if let Some(c) = self.store.ws.channel(channel_id) {
            self.before.insert(
                channel_id.to_string(),
                Before {
                    context: c.context.clone(),
                    session: c.session.clone(),
                    line,
                },
            );
        }
    }

    /// The session goes; the next message tells a new one what `context` holds.
    pub(super) fn new_session(&mut self, channel_id: &str) {
        self.engine(EngineCmd::Forget {
            task_id: channel_key(channel_id),
        });
        self.cards.remove(channel_id);
        self.asked.remove(channel_id);
        // Its turn went with it, and never says that it finished.
        self.offered.remove(channel_id);
        self.written.remove(&channel_key(channel_id));
        let dropped = self
            .store
            .ws
            .channel(channel_id)
            .is_some_and(|c| c.ask.is_some());
        self.change_channel(channel_id, |c| {
            c.session = None;
            c.ask = None;
            c.context.hand_over = !c.context.items.is_empty();
        });
        if dropped {
            self.settle(
                &Place::Channel(channel_id.into()),
                None,
                "Dropped for a fresh start.",
            );
        }
    }

    /// Clears everything that is not pinned. A checkpoint is kept first, so Go back can undo it.
    pub(super) fn start_fresh(&mut self, channel_id: &str) -> Done {
        let c = self.channel_here(channel_id)?;
        if c.context.items.iter().all(|i| i.pinned) {
            return Err("It is already fresh.".into());
        }
        self.keep_before(channel_id, None);
        let id = self.store.id("p");
        let now = self.now();
        self.change_channel(channel_id, |c| {
            context::checkpoint(&mut c.context, id.clone(), "", true, now);
            c.context.items.retain(|i| i.pinned);
        });
        self.new_session(channel_id);
        self.fresh_line(channel_id, Some(id), None);
        Ok(())
    }

    fn save_checkpoint(&mut self, channel_id: &str, name: &str) -> Done {
        let c = self.channel_here(channel_id)?;
        if c.context.items.is_empty() {
            return Err("There is nothing to save yet.".into());
        }
        let id = self.store.id("p");
        let now = self.now();
        self.change_channel(channel_id, |c| {
            context::checkpoint(&mut c.context, id, name, false, now);
        });
        Ok(())
    }

    fn go_back(&mut self, channel_id: &str, checkpoint_id: &str) -> Done {
        let c = self.channel_here(channel_id)?;
        let Some(to) = c
            .context
            .checkpoints
            .iter()
            .find(|p| p.id == checkpoint_id)
            .cloned()
        else {
            return Err("That checkpoint is gone.".into());
        };
        self.keep_before(channel_id, None);
        // What would be lost on the way is kept as a checkpoint of its own.
        let loses = c
            .context
            .items
            .iter()
            .any(|i| !to.items.iter().any(|o| o.id == i.id));
        let kept = loses.then(|| self.store.id("p"));
        let now = self.now();
        self.change_channel(channel_id, |c| {
            if let Some(id) = kept.clone() {
                context::checkpoint(&mut c.context, id, "", true, now);
            }
            c.context.items = to.items.clone();
        });
        self.new_session(channel_id);
        self.fresh_line(channel_id, kept, Some(to.name));
        Ok(())
    }

    /// The line in the feed that says from where on the agent remembers.
    fn fresh_line(
        &mut self,
        channel_id: &str,
        checkpoint_id: Option<String>,
        back: Option<String>,
    ) {
        let kept = self
            .store
            .ws
            .channel(channel_id)
            .map_or(0, |c| c.context.items.len()) as u32;
        let text = match &back {
            Some(name) => format!("Back at “{name}”."),
            None => "Started fresh.".into(),
        };
        let id = self.note(
            channel_id,
            Author::Activity,
            &text,
            Note::Fresh {
                checkpoint_id,
                back,
                kept,
            },
        );
        if let Some(b) = self.before.get_mut(channel_id) {
            b.line = Some(id);
        }
    }

    /// Posts a line that is more than words.
    pub(super) fn note(
        &mut self,
        channel_id: &str,
        author: Author,
        text: &str,
        note: Note,
    ) -> String {
        let id = self.store.id("m");
        let message = Message {
            id: id.clone(),
            author,
            text: text.into(),
            at: self.now(),
            note: Some(note),
            ..Default::default()
        };
        self.store.commit(Change::Message {
            place: Place::Channel(channel_id.into()),
            message,
        });
        id
    }

    fn pin(&mut self, channel_id: &str, kind: ContextKind, id: &str, on: bool) -> Done {
        let c = self.channel_here(channel_id)?;
        if c.context.find(id).is_some() {
            self.change_channel(channel_id, |c| {
                for i in &mut c.context.items {
                    if i.id == id {
                        i.pinned = on;
                    }
                }
            });
            return Ok(());
        }
        if !on {
            return Ok(());
        }
        let Some(item) = context::item_for(&self.store.ws, channel_id, kind, id) else {
            return Err("That is gone.".into());
        };
        // Its session may not have it: the next message says it.
        self.change_channel(channel_id, |c| {
            context::add(
                &mut c.context,
                ContextItem {
                    pinned: true,
                    ..item
                },
            );
            c.context.hand_over = true;
        });
        Ok(())
    }

    fn remember_or_not(&mut self, channel_id: &str, kind: ContextKind, id: &str, on: bool) -> Done {
        self.channel_here(channel_id)?;
        if on {
            let Some(item) = context::item_for(&self.store.ws, channel_id, kind, id) else {
                return Err("That is gone.".into());
            };
            self.change_channel(channel_id, |c| {
                context::add(&mut c.context, item);
                c.context.hand_over = true;
            });
            return Ok(());
        }
        self.keep_before(channel_id, None);
        self.change_channel(channel_id, |c| c.context.items.retain(|i| i.id != id));
        // A session can't unhear something, so a new one takes over with the rest.
        self.new_session(channel_id);
        Ok(())
    }

    /// Takes the last change to the context back. What was said since stays.
    fn undo_context(&mut self, channel_id: &str) -> Done {
        let Some(b) = self.before.remove(channel_id) else {
            return Err("That can't be taken back any more.".into());
        };
        let since = self
            .store
            .ws
            .channel(channel_id)
            .is_some_and(|c| c.session.is_some() && c.session != b.session);
        if since {
            self.engine(EngineCmd::Forget {
                task_id: channel_key(channel_id),
            });
        }
        self.change_channel(channel_id, |c| {
            let now = std::mem::replace(&mut c.context, b.context);
            let new: Vec<ContextItem> = now
                .items
                .into_iter()
                .filter(|i| c.context.find(&i.id).is_none())
                .collect();
            let more = since || !new.is_empty();
            c.context.items.extend(new);
            if more {
                c.session = None;
                c.context.hand_over = true;
            } else {
                c.session = b.session;
            }
        });
        if let Some(id) = b.line {
            self.store.commit(Change::Gone {
                channels: vec![],
                tasks: vec![],
                schedules: vec![],
                messages: vec![(Place::Channel(channel_id.into()), id)],
            });
        }
        Ok(())
    }

    // ---- as the conversation goes on ------------------------------------------------------

    /// The agent is given what the person just said.
    pub(super) fn heard(&mut self, channel_id: &str, message_id: &str, title: &str) {
        let at = self.now();
        self.change_channel(channel_id, |c| {
            context::add(
                &mut c.context,
                ContextItem {
                    id: message_id.into(),
                    kind: ContextKind::Talk,
                    title: context::short(title, 90),
                    note: String::new(),
                    at,
                    pinned: false,
                },
            );
        });
        self.asked
            .insert(channel_id.to_string(), message_id.to_string());
    }

    /// The agent's answer, under what the person said last.
    pub(super) fn answered(&mut self, channel_id: &str, words: &str) {
        let Some(id) = self.asked.get(channel_id).cloned() else {
            return;
        };
        self.change_channel(channel_id, |c| {
            for i in &mut c.context.items {
                if i.id == id {
                    i.note = context::short(words, 160);
                }
            }
        });
    }

    /// A task takes the place of the words it was started from.
    pub(super) fn became_task(&mut self, channel_id: &str, task_id: &str) {
        let Some(t) = self.task(task_id) else {
            return;
        };
        let asked = self.asked.get(channel_id).cloned();
        self.change_channel(channel_id, |c| {
            let pinned = c
                .context
                .items
                .iter()
                .any(|i| Some(&i.id) == asked.as_ref() && i.pinned);
            c.context.items.retain(|i| Some(&i.id) != asked.as_ref());
            context::add(
                &mut c.context,
                ContextItem {
                    id: t.id.clone(),
                    kind: ContextKind::Task,
                    title: t.title.clone(),
                    note: String::new(),
                    at: t.created_at,
                    pinned,
                },
            );
        });
    }

    /// What to tell a session that does not hold the context yet, once. `except` is the message
    /// that goes with it.
    pub(super) fn take_hand_over(&mut self, channel_id: &str, except: &str) -> String {
        let Some(c) = self.store.ws.channel(channel_id) else {
            return String::new();
        };
        if !c.context.hand_over {
            return String::new();
        }
        let items: Vec<ContextItem> = c
            .context
            .items
            .iter()
            .filter(|i| i.id != except)
            .cloned()
            .collect();
        let words = context::hand_over(&self.store.ws, &items);
        self.change_channel(channel_id, |c| c.context.hand_over = false);
        words
    }

    /// The channel or chat, while it is not deleted.
    pub(super) fn channel_here(&self, channel_id: &str) -> Result<Channel, String> {
        self.store
            .ws
            .channel(channel_id)
            .filter(|c| c.deleted_at.is_none())
            .cloned()
            .ok_or_else(|| "That is gone. It may have changed on another device.".into())
    }
}

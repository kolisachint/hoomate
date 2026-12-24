//! Chats: plain conversations that answer and write artefacts. And what a chat and a channel share
//! at the end: archive, delete, and making a channel of a chat.

use hoomate_core::{ask, attach, reorganise as rules, when};
use hoomate_engine::channel_key;
use hoomate_protocol::{
    AskMode, Attachment, Author, Change, Channel, ClientMessage, Millis, Note, Place, Rule,
    TaskState,
};

use super::{EngineCmd, Host, title_of};

type Done = Result<(), String>;

/// How long a deleted channel waits before it is gone for good, so Undo can bring it back.
const GONE_AFTER: Millis = 60_000;

/// What a chat says instead of doing what only a channel can.
const NEEDS_CHANNEL: &str =
    "A chat only answers and writes. This needs a channel, where an agent can do it.";
const NEEDS_CHANNEL_TIME: &str = "A chat can't run on a schedule. A channel can.";

impl Host {
    /// Handles a request about a chat, or about deleting. `Err` is the refusal.
    pub(super) fn chats(&mut self, m: ClientMessage) -> Done {
        match m {
            ClientMessage::NewChat {
                chat_id,
                text,
                attachments,
            } => self.new_chat(&chat_id, &text, &attachments),
            ClientMessage::BranchChat {
                chat_id,
                channel_id,
                checkpoint_id,
            } => self.branch(&chat_id, &channel_id, &checkpoint_id),
            ClientMessage::MakeChannel {
                chat_id,
                group_id,
                name,
                emoji,
                description,
            } => self.make_channel(&chat_id, &group_id, &name, &emoji, &description),
            ClientMessage::Delete { channel_id } => self.delete(&channel_id),
            ClientMessage::Undelete { channel_id } => {
                if self.store.ws.channel(&channel_id).is_none() {
                    return Err("It is gone for good now.".into());
                }
                self.change_channel(&channel_id, |c| c.deleted_at = None);
                Ok(())
            }
            ClientMessage::TakeOffer {
                chat_id,
                message_id,
                channel_id,
            } => self.take_offer(&chat_id, &message_id, &channel_id),
            _ => Ok(()),
        }
    }

    /// The app makes the id, so it can show the new chat at once.
    fn free_chat_id(&self, id: &str) -> Done {
        let fits = id.len() > 1
            && id.len() <= 40
            && id.starts_with('q')
            && id.chars().all(|c| c.is_ascii_alphanumeric());
        if !fits || self.store.ws.channel(id).is_some() {
            return Err("That chat could not start. Try again.".into());
        }
        Ok(())
    }

    fn put_chat(&mut self, id: &str, name: &str) {
        let now = self.now();
        let name = hoomate_core::context::short(name, 42);
        let folder = self.free_folder(&format!("chat-{name}"));
        self.store.commit(Change::Channel {
            channel: Channel {
                id: id.into(),
                name,
                folder,
                chat: true,
                used_at: now,
                ..Default::default()
            },
        });
    }

    fn new_chat(&mut self, id: &str, text: &str, files: &[Attachment]) -> Done {
        self.free_chat_id(id)?;
        let text = text.trim();
        let name = match files.first() {
            _ if !text.is_empty() => title_of(text),
            Some(f) => f.name.clone(),
            None => return Err("Write something first.".into()),
        };
        // Files that can't be kept leave no empty chat behind.
        attach::decode(files)?;
        self.put_chat(id, &name);
        let saved = self.save_files(id, files)?;
        self.ask(id, text, AskMode::Auto, &saved, None);
        Ok(())
    }

    fn branch(&mut self, id: &str, from: &str, checkpoint_id: &str) -> Done {
        self.free_chat_id(id)?;
        let source = self.channel_here(from)?;
        let Some(p) = source
            .context
            .checkpoints
            .iter()
            .find(|p| p.id == checkpoint_id)
            .cloned()
        else {
            return Err("That checkpoint is gone.".into());
        };
        self.put_chat(id, &p.name);
        let count = p.items.len() as u32;
        self.change_channel(id, |c| {
            c.context.items = p.items.clone();
            c.context.hand_over = true;
            c.model = source.model.clone();
            c.effort = source.effort.clone();
        });
        // The standing instructions come along.
        if let Some(c) = self.store.ws.channel(id) {
            let file = crate::settings::INSTRUCTIONS;
            let _ = std::fs::copy(
                std::path::Path::new(&source.folder).join(file),
                std::path::Path::new(&c.folder).join(file),
            );
        }
        self.note(
            id,
            Author::Activity,
            &format!("Carries on from {}, at “{}”.", source.name, p.name),
            Note::Carry {
                from: from.into(),
                name: p.name,
                count,
            },
        );
        Ok(())
    }

    /// A chat that lasts becomes a channel. Everything in it comes along.
    fn make_channel(
        &mut self,
        chat_id: &str,
        group_id: &str,
        name: &str,
        emoji: &str,
        description: &str,
    ) -> Done {
        let c = self.channel_here(chat_id)?;
        if !c.chat {
            return Err("It is a channel already.".into());
        }
        let group = self.group_or_refuse(group_id)?.id;
        let name = rules::clean_name(name).unwrap_or(c.name);
        self.channel_name_free(&group, &name, chat_id)?;
        let emoji = rules::clean_emoji(emoji).unwrap_or_default();
        self.change_channel(chat_id, |c| {
            c.chat = false;
            c.archived = false;
            c.group_id = group;
            c.name = name;
            c.emoji = emoji;
            c.description = description.trim().to_string();
        });
        // A channel's agent works another way, so a new session takes over.
        self.new_session(chat_id);
        self.say(
            Place::Channel(chat_id.into()),
            Author::Activity,
            "This is a channel now. It can run tasks and schedules.",
            None,
        );
        Ok(())
    }

    // ---- what a chat can't do -------------------------------------------------------------

    /// The time that repeats in the words, which a chat can't do. `leads`: only when the words start
    /// with it. A story about someone who runs every morning is no schedule.
    pub(super) fn repeats(&self, text: &str, leads: bool) -> Option<Rule> {
        when::scan(text, self.now(), &self.zone)
            .filter(|f| f.leads || !leads)
            .map(|f| f.rule)
            .filter(|r| !matches!(r, Rule::Once { .. }))
    }

    /// The files that came with the words an offer hands on, to send them along.
    fn files_of_offer(&self, chat_id: &str, message_id: &str) -> Vec<Attachment> {
        let folder = self
            .store
            .ws
            .channel(chat_id)
            .map(|c| c.folder.clone())
            .unwrap_or_default();
        self.store
            .ws
            .messages(&Place::Channel(chat_id.into()))
            .iter()
            .take_while(|m| m.id != message_id)
            .filter(|m| m.author == Author::You)
            .last()
            .map(|m| m.attachments.as_slice())
            .unwrap_or_default()
            .iter()
            .filter_map(|f| {
                let bytes = std::fs::read(std::path::Path::new(&folder).join(f)).ok()?;
                Some(attach::attachment(attach::shown_name(f), &bytes))
            })
            .collect()
    }

    /// Offers to hand the words to the channel they fit best.
    pub(super) fn offer(&mut self, chat_id: &str, text: &str, rule: Option<Rule>) {
        let Some(to) = ask::guess_channel(&self.store.ws, text, None)
            .or_else(|| self.store.ws.home().map(|c| c.id.clone()))
        else {
            return;
        };
        let words = if rule.is_some() {
            NEEDS_CHANNEL_TIME
        } else {
            NEEDS_CHANNEL
        };
        self.note(
            chat_id,
            Author::Coordinator,
            words,
            Note::Offer {
                channel_id: to,
                text: text.into(),
                rule,
                settled: None,
            },
        );
    }

    fn take_offer(&mut self, chat_id: &str, message_id: &str, channel_id: &str) -> Done {
        let place = Place::Channel(chat_id.into());
        let Some(mut m) = self
            .store
            .ws
            .messages(&place)
            .iter()
            .find(|m| m.id == message_id)
            .cloned()
        else {
            return Err("That is gone.".into());
        };
        let Some(Note::Offer {
            text,
            rule,
            settled,
            ..
        }) = &mut m.note
        else {
            return Err("That is gone.".into());
        };
        if settled.is_some() {
            return Ok(()); // Taken already, maybe on another device.
        }
        let to = self.channel_here(channel_id)?;
        if to.chat || !self.store.ws.is_live(channel_id) {
            return Err("Pick a channel for it.".into());
        }
        *settled = Some(format!("Handed to {}", to.name));
        let (text, rule) = (text.clone(), *rule);
        match rule {
            Some(rule) => {
                let what = when::scan(&text, self.now(), &self.zone)
                    .map(|f| f.rest)
                    .filter(|r| !r.is_empty())
                    .unwrap_or(text);
                self.set_schedule(None, channel_id, &what, rule, true)?;
            }
            None => {
                let sent = self.files_of_offer(chat_id, message_id);
                let files = self.save_files(channel_id, &sent)?;
                self.ask(channel_id, &text, AskMode::Task, &files, None);
            }
        }
        self.store.commit(Change::Message { place, message: m });
        Ok(())
    }

    // ---- the end of one -------------------------------------------------------------------

    fn delete(&mut self, channel_id: &str) -> Done {
        let c = self.channel_here(channel_id)?;
        if c.home {
            return Err("General stays.".into());
        }
        let running: Vec<String> = self
            .store
            .ws
            .tasks_in(channel_id)
            .filter(|t| matches!(t.state, TaskState::Working | TaskState::NeedsYou))
            .map(|t| t.id.clone())
            .collect();
        for t in running {
            self.stop(&t, "You deleted its channel.");
        }
        self.engine(EngineCmd::Forget {
            task_id: channel_key(channel_id),
        });
        self.drop_channel_ask(channel_id, "This channel was deleted.");
        let now = self.now();
        self.change_channel(channel_id, |c| c.deleted_at = Some(now));
        Ok(())
    }

    /// Now and then: chats nobody used archive themselves, and what was deleted goes.
    pub(super) fn tidy_channels(&mut self) {
        let now = self.now();
        if let Some(after) = self.store.ws.settings.agents.keep_chats.after() {
            let unused: Vec<String> = self
                .store
                .ws
                .channels
                .iter()
                .filter(|c| c.chat && !c.archived && c.deleted_at.is_none())
                .filter(|c| now - c.used_at > after)
                .map(|c| c.id.clone())
                .collect();
            for id in unused {
                self.engine(EngineCmd::Forget {
                    task_id: channel_key(&id),
                });
                self.drop_channel_ask(&id, "This chat was archived.");
                self.change_channel(&id, |c| c.archived = true);
            }
        }
        let gone: Vec<Channel> = self
            .store
            .ws
            .channels
            .iter()
            .filter(|c| c.deleted_at.is_some_and(|at| now - at > GONE_AFTER))
            .cloned()
            .collect();
        for c in gone {
            // Its artefacts stay, with the folder they are in.
            let kept: Vec<_> = self
                .store
                .ws
                .artefacts
                .iter()
                .filter(|a| a.channel_id == c.id)
                .cloned()
                .collect();
            for mut a in kept {
                if let Some((dir, name)) = a.path.rsplit_once('/')
                    && a.path.starts_with('/')
                {
                    // Made in a task's own folder: the task goes too.
                    (a.folder, a.path) = (dir.to_string(), name.to_string());
                } else if a.folder.is_empty() {
                    a.folder = c.folder.clone();
                }
                a.channel_id = String::new();
                self.store.commit(Change::Artefact { artefact: a });
            }
            let ws = &self.store.ws;
            let tasks: Vec<String> = ws.tasks_in(&c.id).map(|t| t.id.clone()).collect();
            let schedules = ws
                .schedules
                .iter()
                .filter(|s| s.channel_id == c.id)
                .map(|s| s.id.clone())
                .collect();
            for task_id in &tasks {
                self.engine(EngineCmd::Forget {
                    task_id: task_id.clone(),
                });
            }
            self.drop_channel_ask(&c.id, "This channel was deleted.");
            self.before.remove(&c.id);
            self.store.commit(Change::Gone {
                channels: vec![c.id],
                tasks,
                schedules,
                messages: vec![],
            });
        }
    }
}

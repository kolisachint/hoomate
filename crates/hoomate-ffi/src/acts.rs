//! What the person does: write, answer, schedule, use a menu, and take it back.
//!
//! Every call sends one request and returns at once; the change shows when the host has made it.
//! What can be said about it at once comes back as [`Said`], with Undo where there is one.

use hoomate_core::board::{self, ScheduleForm, Turn};
use hoomate_core::nav::{self, ComingChannel};
use hoomate_core::reorganise::{self as rules, Action, MenuItem, Node};
use hoomate_core::{ask::Opened, attach, choices, when};
use hoomate_protocol::{AskMode, Attachment, ClientMessage, ContextKind, Rule};

use crate::{HoomateClient, HoomateError, now};

/// A line to show for a moment, and the number that takes it back.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Said {
    pub text: String,
    pub undo: Option<u64>,
}

/// Who decides how an ask runs.
pub type WhoDecides = AskMode;

#[uniffi::remote(Enum)]
pub enum WhoDecides {
    Auto,
    Answer,
    Task,
}

/// A file picked to send with a message: the name it had, and its bytes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FileToSend {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// A time read from what is typed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BoxTime {
    pub rule: Rule,
    /// "Weekdays, 7:00 AM".
    pub label: String,
    /// The words without the time.
    pub rest: String,
}

/// A line of the clock menu.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QuickTime {
    pub label: String,
    pub rule: Rule,
}

fn attachments(files: &[FileToSend]) -> Vec<Attachment> {
    files
        .iter()
        .map(|f| attach::attachment(&f.name, &f.bytes))
        .collect()
}

fn refused(reason: impl Into<String>) -> HoomateError {
    HoomateError::Refused {
        reason: reason.into(),
    }
}

/// Whether files of these sizes fit in one message: `None` when they do, else the reason in
/// plain words. Ask before reading the files into memory.
#[uniffi::export]
pub fn check_files(sizes: Vec<u64>) -> Option<String> {
    attach::check_sizes(&sizes).err()
}

/// Whether a file goes to the agent as a picture.
#[uniffi::export]
pub fn is_picture(name: String) -> bool {
    attach::is_picture(&name)
}

/// "Let the agent decide", "Just answer", "Always start a task".
#[uniffi::export]
pub fn who_decides_label(who: WhoDecides) -> String {
    choices::WHO_DECIDES
        .iter()
        .find(|(w, _)| *w == who)
        .map(|(_, l)| l.to_string())
        .unwrap_or_default()
}

/// The emoji to pick from.
#[uniffi::export]
pub fn emoji_grid() -> Vec<String> {
    rules::EMOJI.iter().map(|e| e.to_string()).collect()
}

/// A typed emoji, clean; nothing when it is not one.
#[uniffi::export]
pub fn clean_emoji(emoji: String) -> Option<String> {
    rules::clean_emoji(&emoji).filter(|e| !e.is_empty())
}

#[uniffi::export]
impl HoomateClient {
    // ---- the boxes --------------------------------------------------------------------------

    /// Says something in a channel or a chat, or to one of its tasks.
    pub fn write(
        &self,
        channel_id: String,
        text: String,
        task_id: Option<String>,
        who: WhoDecides,
        files: Vec<FileToSend>,
    ) -> Result<(), HoomateError> {
        self.allowed(|ws| ws.cant_write(&channel_id, task_id.as_deref(), &text))?;
        self.send(ClientMessage::Ask {
            channel_id,
            text,
            task_id,
            mode: who,
            attachments: attachments(&files),
        })
    }

    /// Starts a chat with these words and gives its id, to open it at once.
    pub fn start_chat(&self, text: String, files: Vec<FileToSend>) -> Result<String, HoomateError> {
        let chat_id = new_chat_id();
        self.send(ClientMessage::NewChat {
            chat_id: chat_id.clone(),
            text,
            attachments: attachments(&files),
        })?;
        Ok(chat_id)
    }

    /// The box under a task.
    pub fn reply(
        &self,
        task_id: String,
        text: String,
        files: Vec<FileToSend>,
    ) -> Result<(), HoomateError> {
        self.allowed(|ws| ws.cant_write("", Some(&task_id), &text))?;
        self.send(ClientMessage::Reply {
            task_id,
            text,
            attachments: attachments(&files),
        })
    }

    /// The box under an artefact: a question about it, or a change to it.
    pub fn ask_artefact(&self, artefact_id: String, text: String) -> Result<(), HoomateError> {
        self.allowed(|ws| ws.cant_ask_about(&artefact_id, &text))?;
        self.send(ClientMessage::AskArtefact { artefact_id, text })
    }

    /// Presses an answer of a turn.
    pub fn answer(&self, turn: Turn, option_id: String) -> Result<(), HoomateError> {
        let Some(ask_id) = turn.ask_id else {
            return Ok(());
        };
        self.send(match turn.task_id {
            Some(task_id) => ClientMessage::Answer {
                task_id,
                ask_id,
                option_id,
            },
            None => ClientMessage::AnswerChannel {
                channel_id: turn.channel_id,
                ask_id,
                option_id,
            },
        })
    }

    /// What a chat can't do goes to a channel.
    pub fn take_offer(
        &self,
        chat_id: String,
        message_id: String,
        channel_id: String,
    ) -> Result<Said, HoomateError> {
        self.ask_host(ClientMessage::TakeOffer {
            chat_id,
            message_id,
            channel_id,
        })
    }

    /// The new results on a page the person leaves.
    pub fn seen_on(&self, page: Opened) -> Result<(), HoomateError> {
        let task_ids = self.read(|ws| board::fresh_on(ws, &page));
        self.seen(task_ids)
    }

    /// Mark all as seen.
    pub fn seen_all(&self) -> Result<(), HoomateError> {
        let task_ids = self.read(|ws| board::fresh_tasks(ws).map(|t| t.id.clone()).collect());
        self.seen(task_ids)
    }

    // ---- schedules --------------------------------------------------------------------------

    /// The time in what is typed ("every weekday at 7, …"), and the words without it.
    pub fn time_in(&self, text: String) -> Option<BoxTime> {
        when::scan(&text, now(), &self.zone).map(|f| BoxTime {
            rule: f.rule,
            label: when::rule_label(f.rule, now(), &self.zone),
            rest: f.rest,
        })
    }

    /// "Weekdays, 7:00 AM".
    pub fn rule_label(&self, rule: Rule) -> String {
        when::rule_label(rule, now(), &self.zone)
    }

    /// The clock menu: this evening, tomorrow, weekdays.
    pub fn quick_times(&self) -> Vec<QuickTime> {
        board::quick_times(now(), &self.zone)
            .into_iter()
            .map(|(label, rule)| QuickTime { label, rule })
            .collect()
    }

    /// Schedules words. `post` shows it in the channel too: they were written there.
    pub fn schedule(
        &self,
        schedule_id: Option<String>,
        channel_id: String,
        text: String,
        rule: Rule,
        post: bool,
    ) -> Result<Said, HoomateError> {
        let next = when::next_run(rule, now(), &self.zone);
        let at = when::moment_in_words(next, now(), &self.zone);
        let text_said = if schedule_id.is_some() {
            format!("Saved. Next run {at}.")
        } else {
            format!("Scheduled. First run {at}.")
        };
        self.send(ClientMessage::SetSchedule {
            schedule_id,
            channel_id,
            text,
            rule,
            post,
        })?;
        Ok(Said {
            text: text_said,
            undo: None,
        })
    }

    /// Saves the form, or says what is missing.
    pub fn save_schedule(&self, form: ScheduleForm, post: bool) -> Result<Said, HoomateError> {
        let rule = form.rule(now(), &self.zone).map_err(refused)?;
        self.schedule(
            form.schedule_id,
            form.channel_id,
            form.text.trim().to_string(),
            rule,
            post,
        )
    }

    pub fn turn_schedule(&self, schedule_id: String, on: bool) -> Result<Said, HoomateError> {
        self.ask_host(ClientMessage::TurnSchedule { schedule_id, on })
    }

    pub fn run_schedule(&self, schedule_id: String) -> Result<Said, HoomateError> {
        self.ask_host(ClientMessage::RunSchedule { schedule_id })
    }

    pub fn delete_schedule(&self, schedule_id: String) -> Result<Said, HoomateError> {
        self.ask_host(ClientMessage::DeleteSchedule { schedule_id })
    }

    // ---- context ----------------------------------------------------------------------------

    /// Pins something so that it stays when the person starts fresh, or lets it go.
    pub fn pin(
        &self,
        channel_id: String,
        kind: ContextKind,
        id: String,
        on: bool,
    ) -> Result<Said, HoomateError> {
        self.ask_host(ClientMessage::Pin {
            channel_id,
            kind,
            id,
            on,
        })
    }

    /// Takes something out of the context.
    pub fn forget(
        &self,
        channel_id: String,
        kind: ContextKind,
        id: String,
    ) -> Result<Said, HoomateError> {
        self.ask_host(ClientMessage::Remember {
            channel_id,
            kind,
            id,
            on: false,
        })
    }

    /// Starts a chat that carries on from a checkpoint, and gives its id.
    pub fn branch(
        &self,
        channel_id: String,
        checkpoint_id: String,
    ) -> Result<String, HoomateError> {
        let chat_id = new_chat_id();
        self.send(ClientMessage::BranchChat {
            chat_id: chat_id.clone(),
            channel_id,
            checkpoint_id,
        })?;
        Ok(chat_id)
    }

    // ---- the menus --------------------------------------------------------------------------

    /// Runs a line of a menu that acts at once. The app does the rest itself: the lines that open
    /// a page or a form (Rename, Move to, Context, …).
    pub fn act(&self, node: Node, action: Action) -> Result<Said, HoomateError> {
        let line = MenuItem {
            action,
            label: String::new(),
            enabled: true,
            why: None,
            line_above: false,
            danger: false,
        };
        let m = self
            .read(|ws| rules::request(ws, &node, &line))
            .ok_or_else(|| refused("That can't be done now."))?;
        self.ask_host(m)
    }

    pub fn rename(&self, node: Node, name: String) -> Result<Said, HoomateError> {
        let m = self
            .read(|ws| rules::rename(ws, &node, &name))
            .ok_or_else(|| refused("Give it a name first."))?;
        self.ask_host(m)
    }

    pub fn set_emoji(&self, node: Node, emoji: String) -> Result<Said, HoomateError> {
        let m = self
            .read(|ws| rules::set_emoji(ws, &node, &emoji))
            .ok_or_else(|| refused("That is not an emoji."))?;
        self.ask_host(m)
    }

    pub fn move_to(&self, node: Node, target: String) -> Result<Said, HoomateError> {
        let m = self
            .read(|ws| rules::move_to(ws, &node, &target))
            .ok_or_else(|| refused("It can't go there."))?;
        self.ask_host(m)
    }

    /// Drops a group or a channel on another while arranging.
    pub fn drop_on(&self, dragged: Node, onto: Node) -> Result<Said, HoomateError> {
        let m = self
            .read(|ws| rules::drop_on(ws, &dragged, &onto))
            .ok_or_else(|| refused("It can't go there."))?;
        self.ask_host(m)
    }

    /// Takes back what `Said.undo` numbered.
    pub fn undo(&self, number: u64) -> Result<(), HoomateError> {
        let m = {
            let mut kept = self.kept();
            let at = kept.undo.iter().position(|(n, _)| *n == number);
            at.map(|i| kept.undo.remove(i).1)
        };
        match m {
            Some(m) => self.send(m),
            None => Err(refused("It is too late to take that back.")),
        }
    }

    // ---- new things -------------------------------------------------------------------------

    pub fn add_group(&self, name: String, emoji: String) -> Result<(), HoomateError> {
        let name = rules::clean_name(&name).ok_or_else(|| refused("Give it a name first."))?;
        self.send(ClientMessage::AddGroup { name, emoji })
    }

    /// Adds a channel. The host makes its folder; `made_channel` gives its id once it is there.
    pub fn add_channel(
        &self,
        group_id: String,
        name: String,
        emoji: String,
        description: String,
    ) -> Result<(), HoomateError> {
        let name = rules::clean_name(&name).ok_or_else(|| refused("Give it a name first."))?;
        let coming = self.read(|ws| ComingChannel::new(ws, &name));
        // The first channel of all brings a group with it: nobody has to make one before.
        let first = group_id.is_empty();
        self.send(ClientMessage::AddChannel {
            group: if first {
                "Personal".into()
            } else {
                String::new()
            },
            name,
            folder: None,
            group_id: (!first).then_some(group_id),
            emoji,
            description: description.trim().to_string(),
            group_emoji: String::new(),
        })?;
        self.kept().coming = Some(coming);
        Ok(())
    }

    /// The channel that was just added, once: the app opens it.
    pub fn made_channel(&self) -> Option<String> {
        let mut kept = self.kept();
        let id = {
            let coming = kept.coming.as_ref()?;
            self.read(|ws| coming.found(ws))?
        };
        kept.coming = None;
        Some(id)
    }

    /// A chat becomes a channel, with all that is in it.
    pub fn make_channel(
        &self,
        chat_id: String,
        group_id: String,
        name: String,
        emoji: String,
        description: String,
    ) -> Result<(), HoomateError> {
        let name = rules::clean_name(&name).ok_or_else(|| refused("Give it a name first."))?;
        self.send(ClientMessage::MakeChannel {
            chat_id,
            group_id,
            name,
            emoji,
            description: description.trim().to_string(),
        })
    }

    /// Files from the phone become artefacts of a channel; without one, of the channel used last.
    pub fn add_files(
        &self,
        channel_id: Option<String>,
        files: Vec<FileToSend>,
    ) -> Result<Said, HoomateError> {
        let recent = self.kept().recent.clone();
        let channel_id = channel_id
            .or_else(|| self.read(|ws| hoomate_core::ask::last_channel(ws, &recent)))
            .ok_or_else(|| refused("Add a channel first."))?;
        self.ask_host(ClientMessage::AddArtefacts {
            channel_id,
            files: attachments(&files),
        })
    }

    pub fn put_back(&self, artefact_id: String) -> Result<Said, HoomateError> {
        self.ask_host(ClientMessage::RestoreArtefact { artefact_id })
    }
}

fn new_chat_id() -> String {
    let moment = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos());
    nav::new_chat_id(moment)
}

impl HoomateClient {
    /// Sends a request and says what it did, with Undo where there is one. No words: the page
    /// shows it by itself.
    fn ask_host(&self, m: ClientMessage) -> Result<Said, HoomateError> {
        let (undo, said) = self.read(|ws| (rules::undo(ws, &m), rules::said(ws, &m)));
        self.send(m)?;
        Ok(match undo {
            Some((text, back)) => {
                let mut kept = self.kept();
                kept.undo_count += 1;
                let number = kept.undo_count;
                kept.undo.push((number, back));
                let over = kept.undo.len().saturating_sub(10);
                kept.undo.drain(..over);
                Said {
                    text,
                    undo: Some(number),
                }
            }
            None => Said {
                text: said.unwrap_or_default(),
                undo: None,
            },
        })
    }

    fn seen(&self, task_ids: Vec<String>) -> Result<(), HoomateError> {
        if task_ids.is_empty() {
            return Ok(());
        }
        self.send(ClientMessage::Seen { task_ids })
    }
}

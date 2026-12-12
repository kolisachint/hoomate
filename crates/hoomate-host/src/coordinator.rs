//! What the host does with what people say and what workers do.
//!
//! In v1 the coordinator is a plain router, not a model: a message in a channel starts a task
//! with a worker; a message on a task goes to its worker; a worker's question becomes the task's
//! ask, shown with answer buttons in every client; a finished turn asks you to look it over.
//! (A model that reads the channel and decides is later work; see docs/design.)

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use hoomate_engine::{EngineEvent, TaskBrief};
use hoomate_protocol::{
    Ask, AskKind, AskOption, Author, Change, Channel, ClientMessage, Group, Message, OptionStyle,
    Place, Task, TaskState, Workstation,
};

use crate::alert::Alerts;
use crate::store::Store;

/// Work for the engine thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineCmd {
    Start(TaskBrief),
    Reply {
        task_id: String,
        text: String,
    },
    Answer {
        task_id: String,
        ask_id: String,
        option_id: String,
    },
    Stop {
        task_id: String,
    },
}

/// The answer id that closes a task from its review ask.
pub const MARK_DONE: &str = "done";

pub struct Host {
    pub store: Store,
    engine: Sender<EngineCmd>,
    alerts: Box<dyn Alerts>,
    clock: Box<dyn Fn() -> i64 + Send>,
    /// Where channels made without a folder get one, and where the task mirror goes.
    channels_dir: Option<PathBuf>,
    tasks_dir: Option<PathBuf>,
}

impl Host {
    pub fn new(
        store: Store,
        engine: Sender<EngineCmd>,
        alerts: Box<dyn Alerts>,
        clock: Box<dyn Fn() -> i64 + Send>,
    ) -> Host {
        Host {
            store,
            engine,
            alerts,
            clock,
            channels_dir: None,
            tasks_dir: None,
        }
    }

    pub fn with_dirs(mut self, channels: PathBuf, tasks: PathBuf) -> Host {
        self.channels_dir = Some(channels);
        self.tasks_dir = Some(tasks);
        self
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    /// First run: the workstation and the home channel. After a restart: tasks whose worker
    /// was lost are marked stopped (a reply starts them again).
    pub fn boot(&mut self, name: &str) {
        if self.store.ws.workstation.is_none() {
            self.store.commit(Change::Workstation {
                workstation: Workstation {
                    id: "w1".into(),
                    name: name.into(),
                },
            });
        }
        if self.store.ws.home().is_none() {
            let id = self.store.id("c");
            let folder = self.folder_for("Home");
            self.store.commit(Change::Channel {
                channel: Channel {
                    id: id.clone(),
                    group_id: String::new(),
                    name: "Home".into(),
                    folder,
                    home: true,
                },
            });
            self.say(
                Place::Channel(id),
                Author::Coordinator,
                "Hi, I'm hoomate. Tell me what you want done and I'll start a task for it. \
                 Add a channel for each area of your life or work so each gets its own folder.",
                None,
            );
        }
        let lost: Vec<Task> = self
            .store
            .ws
            .tasks()
            .iter()
            .filter(|t| {
                t.state == TaskState::Working
                    || matches!(&t.ask, Some(a) if a.kind == AskKind::Approval)
            })
            .cloned()
            .collect();
        for mut t in lost {
            t.state = TaskState::Stopped;
            t.ask = None;
            self.activity(
                &t.id,
                "The host restarted, so this worker stopped. Reply to go on.",
            );
            self.put(t);
        }
    }

    fn folder_for(&self, name: &str) -> String {
        let Some(dir) = &self.channels_dir else {
            return format!("/tmp/hoomate/{}", slug(name));
        };
        let path = dir.join(slug(name));
        let _ = std::fs::create_dir_all(&path);
        path.to_string_lossy().into_owned()
    }

    // ---- writes -------------------------------------------------------------------------

    fn say(&mut self, place: Place, author: Author, text: &str, task_id: Option<&str>) {
        let id = self.store.id("m");
        let message = Message {
            id,
            author,
            text: text.into(),
            at: self.now(),
            task_id: task_id.map(str::to_string),
        };
        self.store.commit(Change::Message { place, message });
    }

    fn activity(&mut self, task_id: &str, text: &str) {
        self.say(Place::Task(task_id.into()), Author::Activity, text, None);
    }

    fn put(&mut self, mut task: Task) {
        task.updated_at = self.now();
        self.store.commit(Change::Task { task: task.clone() });
        if let Some(dir) = &self.tasks_dir {
            let channel = self
                .store
                .ws
                .channel(&task.channel_id)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            crate::mirror::write(
                dir,
                &task,
                &channel,
                self.store.ws.messages(&Place::Task(task.id.clone())),
            );
        }
    }

    fn engine(&self, cmd: EngineCmd) {
        let _ = self.engine.send(cmd);
    }

    fn task(&self, id: &str) -> Option<Task> {
        self.store.ws.task(id).cloned()
    }

    // ---- from clients -------------------------------------------------------------------

    pub fn client(&mut self, m: ClientMessage) {
        match m {
            ClientMessage::Ask {
                channel_id,
                text,
                task_id: None,
            } => self.ask(&channel_id, &text),
            ClientMessage::Ask {
                text,
                task_id: Some(task_id),
                ..
            }
            | ClientMessage::Reply { task_id, text } => self.reply(&task_id, &text),
            ClientMessage::Answer {
                task_id,
                ask_id,
                option_id,
            } => self.answer(&task_id, &ask_id, &option_id),
            ClientMessage::MarkDone { task_id } => self.mark_done(&task_id),
            ClientMessage::Stop { task_id } => {
                if let Some(mut t) = self.task(&task_id)
                    && t.state != TaskState::Done
                {
                    self.engine(EngineCmd::Stop {
                        task_id: task_id.clone(),
                    });
                    t.state = TaskState::Stopped;
                    t.ask = None;
                    self.activity(&task_id, "You stopped this task.");
                    self.put(t);
                }
            }
            ClientMessage::AddChannel {
                group,
                name,
                folder,
            } => self.add_channel(&group, &name, folder.as_deref()),
            ClientMessage::Hello { .. } | ClientMessage::Ping => {}
        }
    }

    fn ask(&mut self, channel_id: &str, text: &str) {
        let text = text.trim();
        let Some(channel) = self.store.ws.channel(channel_id).cloned() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let task_id = self.store.id("t");
        self.say(Place::Channel(channel.id.clone()), Author::You, text, None);
        let title = title_of(text);
        let now = self.now();
        let task = Task {
            id: task_id.clone(),
            channel_id: channel.id.clone(),
            title: title.clone(),
            state: TaskState::Working,
            summary: "Starting a worker.".into(),
            ask: None,
            steps: Vec::new(),
            session: None,
            created_at: now,
            updated_at: now,
        };
        self.say(Place::Task(task_id.clone()), Author::You, text, None);
        self.put(task);
        self.say(
            Place::Channel(channel.id.clone()),
            Author::Coordinator,
            &format!("I started a task for this: {title}."),
            Some(&task_id),
        );
        self.engine(EngineCmd::Start(TaskBrief {
            task_id,
            title,
            folder: channel.folder,
            prompt: text.into(),
        }));
    }

    fn reply(&mut self, task_id: &str, text: &str) {
        let text = text.trim();
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.say(Place::Task(t.id.clone()), Author::You, text, None);
        // A reply answers a question or a review; an approval still needs its buttons.
        if matches!(&t.ask, Some(a) if a.kind != AskKind::Approval) {
            t.ask = None;
        }
        if t.ask.is_none() {
            t.state = TaskState::Working;
        }
        self.put(t);
        self.engine(EngineCmd::Reply {
            task_id: task_id.into(),
            text: text.into(),
        });
    }

    fn answer(&mut self, task_id: &str, ask_id: &str, option_id: &str) {
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        let Some(ask) = t.ask.clone().filter(|a| a.id == ask_id) else {
            return; // Answered already, maybe from another device.
        };
        let Some(option) = ask.options.iter().find(|o| o.id == option_id) else {
            return;
        };
        if ask.kind == AskKind::Review && option_id == MARK_DONE {
            self.mark_done(task_id);
            return;
        }
        self.activity(task_id, &format!("You chose {}.", option.label));
        t.ask = None;
        t.state = TaskState::Working;
        self.put(t);
        self.engine(EngineCmd::Answer {
            task_id: task_id.into(),
            ask_id: ask_id.into(),
            option_id: option_id.into(),
        });
    }

    fn mark_done(&mut self, task_id: &str) {
        let Some(mut t) = self.task(task_id) else {
            return;
        };
        if t.state == TaskState::Done {
            return;
        }
        if t.state == TaskState::Working {
            self.engine(EngineCmd::Stop {
                task_id: task_id.into(),
            });
        }
        t.state = TaskState::Done;
        t.ask = None;
        self.activity(task_id, "You marked this done.");
        self.put(t);
    }

    fn add_channel(&mut self, group: &str, name: &str, folder: Option<&str>) {
        let (group, name) = (group.trim(), name.trim());
        if group.is_empty() || name.is_empty() {
            return;
        }
        let group_id = match self
            .store
            .ws
            .groups
            .iter()
            .find(|g| g.name.eq_ignore_ascii_case(group))
        {
            Some(g) => g.id.clone(),
            None => {
                let id = self.store.id("g");
                self.store.commit(Change::Group {
                    group: Group {
                        id: id.clone(),
                        name: group.into(),
                    },
                });
                id
            }
        };
        if self
            .store
            .ws
            .channels_in(&group_id)
            .any(|c| c.name.eq_ignore_ascii_case(name))
        {
            return;
        }
        let folder = match folder.map(str::trim).filter(|f| !f.is_empty()) {
            Some(f) => {
                let path = crate::config::expand_home(f);
                let _ = std::fs::create_dir_all(&path);
                path.to_string_lossy().into_owned()
            }
            None => self.folder_for(&format!("{group}-{name}")),
        };
        let id = self.store.id("c");
        self.store.commit(Change::Channel {
            channel: Channel {
                id: id.clone(),
                group_id,
                name: name.into(),
                folder: folder.clone(),
                home: false,
            },
        });
        self.say(
            Place::Channel(id),
            Author::Coordinator,
            &format!("This channel works in {folder}. Tell me what you want done here."),
            None,
        );
    }

    // ---- from workers -------------------------------------------------------------------

    pub fn engine_event(&mut self, e: EngineEvent) {
        match e {
            EngineEvent::Started { task_id, session } => {
                if let Some(mut t) = self.task(&task_id) {
                    t.session = Some(session);
                    if t.summary == "Starting a worker." {
                        t.summary = "Working on it.".into();
                    }
                    self.put(t);
                }
            }
            EngineEvent::Said { task_id, text } => {
                if let Some(mut t) = self.task(&task_id) {
                    self.say(Place::Task(task_id.clone()), Author::Worker, &text, None);
                    t.summary = summary_of(&text);
                    self.put(t);
                }
            }
            EngineEvent::Did { task_id, text } => {
                if let Some(mut t) = self.task(&task_id) {
                    self.activity(&task_id, &text);
                    t.steps.push(hoomate_protocol::Step { text, done: true });
                    let keep = t.steps.len().saturating_sub(50);
                    t.steps.drain(..keep);
                    self.put(t);
                }
            }
            EngineEvent::Asks { task_id, ask } => {
                if let Some(t) = self.task(&task_id)
                    && t.state != TaskState::Done
                {
                    self.waits(t, ask);
                }
            }
            EngineEvent::AskSettled { task_id, ask_id } => {
                if let Some(mut t) = self.task(&task_id)
                    && t.ask.as_ref().is_some_and(|a| a.id == ask_id)
                {
                    t.ask = None;
                    t.state = TaskState::Working;
                    self.put(t);
                }
            }
            EngineEvent::Finished { task_id, result } => {
                let Some(mut t) = self.task(&task_id) else {
                    return;
                };
                if matches!(t.state, TaskState::Done | TaskState::Stopped) {
                    return;
                }
                match result {
                    Ok(()) => {
                        let id = self.store.id("a");
                        let ask = Ask {
                            id,
                            kind: AskKind::Review,
                            question: "Ready for you to look over.".into(),
                            detail: String::new(),
                            options: vec![AskOption {
                                id: MARK_DONE.into(),
                                label: "Mark done".into(),
                                style: OptionStyle::Primary,
                            }],
                        };
                        self.waits(t, ask);
                    }
                    Err(reason) => {
                        self.activity(&task_id, &format!("Stopped: {reason}."));
                        t.state = TaskState::Stopped;
                        t.ask = None;
                        self.put(t);
                    }
                }
            }
        }
    }

    /// An engine call failed (hoocode missing, a crashed server).
    pub fn engine_failed(&mut self, task_id: &str, error: &str) {
        if let Some(mut t) = self.task(task_id) {
            self.activity(task_id, &format!("The worker could not go on: {error}"));
            t.state = TaskState::Stopped;
            t.ask = None;
            self.put(t);
        }
    }

    fn waits(&mut self, mut t: Task, ask: Ask) {
        let line = match ask.kind {
            AskKind::Review => format!("{} is ready for you.", t.title),
            _ => format!("{} needs you: {}", t.title, ask.question),
        };
        self.alerts.needs_you(&t.title, &ask.question);
        t.ask = Some(ask);
        t.state = TaskState::NeedsYou;
        let (channel, id) = (t.channel_id.clone(), t.id.clone());
        self.put(t);
        self.say(
            Place::Channel(channel),
            Author::Coordinator,
            &line,
            Some(&id),
        );
    }
}

/// A task's title: the first line of what was asked, cut at a word near 60 characters.
pub fn title_of(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    cut(line, 60)
}

fn summary_of(text: &str) -> String {
    let para = text.split("\n\n").next().unwrap_or("").replace('\n', " ");
    cut(para.trim(), 160)
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max).collect();
    let at = head
        .rfind(' ')
        .filter(|&i| i > max / 2)
        .unwrap_or(head.len());
    format!(
        "{}…",
        head[..at].trim_end_matches([',', '.', ';', ':', ' '])
    )
}

/// A folder name from a channel name.
pub fn slug(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let s = s
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if s.is_empty() { "channel".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alert::Silent;
    use hoomate_protocol::SessionRef;
    use std::sync::mpsc;

    fn host() -> (Host, mpsc::Receiver<EngineCmd>) {
        let (tx, rx) = mpsc::channel();
        let mut h = Host::new(Store::in_memory(), tx, Box::new(Silent), Box::new(|| 1000));
        h.boot("laptop");
        (h, rx)
    }

    fn home(h: &Host) -> String {
        h.store.ws.home().unwrap().id.clone()
    }

    #[test]
    fn boot_makes_the_home_channel_once() {
        let (mut h, _) = host();
        assert_eq!(h.store.ws.workstation.as_ref().unwrap().name, "laptop");
        let c = home(&h);
        h.boot("laptop");
        assert_eq!(h.store.ws.channels.len(), 1);
        assert_eq!(h.store.ws.messages(&Place::Channel(c)).len(), 1);
    }

    #[test]
    fn an_ask_in_a_channel_becomes_a_task_with_a_worker() {
        let (mut h, eng) = host();
        let c = home(&h);
        h.client(ClientMessage::Ask {
            channel_id: c.clone(),
            text: "Find three homestays in Dapoli for the long weekend\nsea facing".into(),
            task_id: None,
        });
        let t = h.store.ws.tasks()[0].clone();
        assert_eq!(
            t.title,
            "Find three homestays in Dapoli for the long weekend"
        );
        assert_eq!(t.state, TaskState::Working);
        let feed = h.store.ws.messages(&Place::Channel(c));
        assert_eq!(feed.last().unwrap().task_id.as_deref(), Some(t.id.as_str()));
        let EngineCmd::Start(brief) = eng.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(brief.task_id, t.id);
        assert!(brief.prompt.ends_with("sea facing"));
    }

    #[test]
    fn a_task_waits_is_answered_finishes_and_is_reviewed() {
        let (mut h, eng) = host();
        let c = home(&h);
        h.client(ClientMessage::Ask {
            channel_id: c.clone(),
            text: "Plan the trip".into(),
            task_id: None,
        });
        let id = h.store.ws.tasks()[0].id.clone();
        let _ = eng.try_recv();
        h.engine_event(EngineEvent::Started {
            task_id: id.clone(),
            session: SessionRef {
                id: "s1".into(),
                cwd: "/w".into(),
            },
        });
        h.engine_event(EngineEvent::Asks {
            task_id: id.clone(),
            ask: Ask {
                id: "ask1".into(),
                kind: AskKind::Approval,
                question: "Change these files?".into(),
                detail: String::new(),
                options: hoomate_engine::approval_options(),
            },
        });
        let t = h.store.ws.task(&id).unwrap();
        assert_eq!(t.state, TaskState::NeedsYou);
        assert_eq!(t.session.as_ref().unwrap().id, "s1");
        assert_eq!(h.store.ws.needs_you(), 1);

        // A wrong ask id (answered elsewhere) does nothing.
        h.client(ClientMessage::Answer {
            task_id: id.clone(),
            ask_id: "old".into(),
            option_id: "approve".into(),
        });
        assert!(eng.try_recv().is_err());
        // A reply does not settle an approval.
        h.client(ClientMessage::Reply {
            task_id: id.clone(),
            text: "only sea-facing".into(),
        });
        assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::NeedsYou);
        let _ = eng.try_recv();

        h.client(ClientMessage::Answer {
            task_id: id.clone(),
            ask_id: "ask1".into(),
            option_id: "approve".into(),
        });
        assert_eq!(
            eng.try_recv().unwrap(),
            EngineCmd::Answer {
                task_id: id.clone(),
                ask_id: "ask1".into(),
                option_id: "approve".into()
            }
        );
        assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::Working);

        h.engine_event(EngineEvent::Said {
            task_id: id.clone(),
            text: "Found 3 homestays.\n\nDetails follow.".into(),
        });
        h.engine_event(EngineEvent::Finished {
            task_id: id.clone(),
            result: Ok(()),
        });
        let t = h.store.ws.task(&id).unwrap().clone();
        assert_eq!(t.summary, "Found 3 homestays.");
        assert_eq!(t.state, TaskState::NeedsYou);
        let ask = t.ask.unwrap();
        assert_eq!(ask.kind, AskKind::Review);
        h.client(ClientMessage::Answer {
            task_id: id.clone(),
            ask_id: ask.id,
            option_id: MARK_DONE.into(),
        });
        assert_eq!(h.store.ws.task(&id).unwrap().state, TaskState::Done);
        assert_eq!(h.store.ws.needs_you(), 0);
    }

    #[test]
    fn restart_stops_lost_workers() {
        let (mut h, _) = host();
        let c = home(&h);
        h.client(ClientMessage::Ask {
            channel_id: c,
            text: "x".into(),
            task_id: None,
        });
        h.boot("laptop");
        assert_eq!(h.store.ws.tasks()[0].state, TaskState::Stopped);
    }

    #[test]
    fn channels_join_groups_by_name() {
        let (mut h, _) = host();
        h.client(ClientMessage::AddChannel {
            group: "Family".into(),
            name: "Konkan trip".into(),
            folder: None,
        });
        h.client(ClientMessage::AddChannel {
            group: "family".into(),
            name: "School".into(),
            folder: None,
        });
        h.client(ClientMessage::AddChannel {
            group: "Family".into(),
            name: "konkan trip".into(),
            folder: None,
        });
        assert_eq!(h.store.ws.groups.len(), 1);
        assert_eq!(h.store.ws.channels.len(), 3);
        assert!(
            h.store.ws.channels[1]
                .folder
                .ends_with("family-konkan-trip")
        );
    }

    #[test]
    fn titles_and_slugs() {
        assert_eq!(title_of("\n  hello  \nworld"), "hello");
        let long =
            "Book a table for six on Saturday evening somewhere quiet near Bandra with parking";
        let t = title_of(long);
        assert!(t.chars().count() <= 61 && t.ends_with('…'), "{t}");
        assert_eq!(slug("Work / Inkuno!"), "work-inkuno");
        assert_eq!(slug("!!"), "channel");
    }
}

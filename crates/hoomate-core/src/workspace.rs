use std::collections::HashMap;

use hoomate_protocol::{
    Artefact, Ask, Change, Channel, Group, Message, ModelChoice, Place, Schedule, Settings,
    Snapshot, Task, TaskState, Workstation,
};

/// A change came out of order: the client missed one and must ask for a fresh snapshot
/// (reconnect). The workspace is left as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyError {
    pub expected: u64,
    pub got: u64,
}

impl std::fmt::Display for ApplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "expected change {}, got {}", self.expected, self.got)
    }
}

impl std::error::Error for ApplyError {}

/// What a client knows of the host's tree.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Workspace {
    pub rev: u64,
    pub workstation: Option<Workstation>,
    pub groups: Vec<Group>,
    pub channels: Vec<Channel>,
    tasks: Vec<Task>,
    messages: HashMap<Place, Vec<Message>>,
    /// The host's settings.
    pub settings: Settings,
    /// The models hoocode offers.
    pub models: Vec<ModelChoice>,
    pub artefacts: Vec<Artefact>,
    pub schedules: Vec<Schedule>,
    /// The laptop can't be reached: when it was last heard. What is here is how it was then, and an
    /// app says so. The client sets it; it never goes on the wire.
    pub away: Option<hoomate_protocol::Millis>,
    /// This app runs on the laptop itself, so its buttons can answer for what only the person at
    /// the laptop can allow. The desktop app sets it; it never goes on the wire.
    pub at_laptop: bool,
}

impl Workspace {
    /// The groups and channels alone, without tasks or messages: enough for the tree's drop
    /// rules (`reorganise::drop_on`), and cheap to share with every row.
    pub fn shape(&self) -> Workspace {
        Workspace {
            groups: self.groups.clone(),
            channels: self
                .channels
                .iter()
                .map(|c| Channel {
                    id: c.id.clone(),
                    group_id: c.group_id.clone(),
                    home: c.home,
                    archived: c.archived,
                    chat: c.chat,
                    deleted_at: c.deleted_at,
                    ..Default::default()
                })
                .collect(),
            ..Workspace::default()
        }
    }

    pub fn from_snapshot(rev: u64, s: Snapshot) -> Self {
        let mut ws = Workspace {
            rev,
            workstation: s.workstation,
            groups: s.groups,
            channels: s.channels,
            tasks: s.tasks,
            messages: s.messages.into_iter().collect(),
            settings: s.settings,
            models: s.models,
            artefacts: s.artefacts,
            schedules: s.schedules,
            away: None,
            at_laptop: false,
        };
        ws.sort_tasks();
        ws
    }

    /// The snapshot this workspace would be sent as (the host keeps one of these too).
    pub fn to_snapshot(&self, last: usize) -> Snapshot {
        let mut messages: Vec<(Place, Vec<Message>)> = self
            .messages
            .iter()
            .map(|(p, m)| (p.clone(), m[m.len().saturating_sub(last)..].to_vec()))
            .collect();
        messages.sort_by(|a, b| place_key(&a.0).cmp(&place_key(&b.0)));
        Snapshot {
            workstation: self.workstation.clone(),
            groups: self.groups.clone(),
            channels: self.channels.clone(),
            tasks: self.tasks.clone(),
            messages,
            settings: self.settings.clone(),
            models: self.models.clone(),
            artefacts: self.artefacts.clone(),
            schedules: self.schedules.clone(),
        }
    }

    /// Applies change `rev`. It must be the next one.
    pub fn apply(&mut self, rev: u64, change: Change) -> Result<(), ApplyError> {
        if rev != self.rev + 1 {
            return Err(ApplyError {
                expected: self.rev + 1,
                got: rev,
            });
        }
        self.rev = rev;
        self.apply_unchecked(change);
        Ok(())
    }

    /// Applies a change without a revision check (the host's own store).
    pub fn apply_unchecked(&mut self, change: Change) {
        match change {
            Change::Workstation { workstation } => self.workstation = Some(workstation),
            Change::Group { group } => upsert(&mut self.groups, group, |g| &g.id),
            Change::Channel { channel } => {
                if channel.home {
                    for c in &mut self.channels {
                        c.home = false;
                    }
                }
                upsert(&mut self.channels, channel, |c| &c.id)
            }
            Change::Task { task } => {
                upsert(&mut self.tasks, task, |t| &t.id);
                self.sort_tasks();
            }
            Change::Message { place, message } => {
                let list = self.messages.entry(place).or_default();
                match list.iter_mut().find(|m| m.id == message.id) {
                    Some(m) => *m = message,
                    None => list.push(message),
                }
            }
            Change::Settings { settings } => self.settings = settings,
            Change::Models { models } => self.models = models,
            Change::Order { groups, channels } => {
                reorder(&mut self.groups, &groups, |g| &g.id);
                reorder(&mut self.channels, &channels, |c| &c.id);
            }
            Change::Artefact { artefact } => upsert(&mut self.artefacts, artefact, |a| &a.id),
            Change::Schedule { schedule } => upsert(&mut self.schedules, schedule, |s| &s.id),
            Change::Gone {
                channels,
                tasks,
                schedules,
                messages,
            } => {
                self.channels.retain(|c| !channels.contains(&c.id));
                self.tasks.retain(|t| !tasks.contains(&t.id));
                self.schedules.retain(|s| !schedules.contains(&s.id));
                self.messages.retain(|place, _| match place {
                    Place::Channel(c) => !channels.contains(c),
                    Place::Task(t) => !tasks.contains(t),
                });
                for (place, id) in messages {
                    if let Some(list) = self.messages.get_mut(&place) {
                        list.retain(|m| m.id != id);
                    }
                }
            }
        }
    }

    // Newest first within a channel: the tree and the lists read top down.
    fn sort_tasks(&mut self) {
        self.tasks
            .sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
    }

    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn channel(&self, id: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn home(&self) -> Option<&Channel> {
        self.channels.iter().find(|c| c.home)
    }

    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    /// Every task, newest first.
    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    pub fn artefact(&self, id: &str) -> Option<&Artefact> {
        self.artefacts.iter().find(|a| a.id == id)
    }

    pub fn schedule(&self, id: &str) -> Option<&Schedule> {
        self.schedules.iter().find(|s| s.id == id)
    }

    /// The person's chats, the newest said in first.
    pub fn chats(&self) -> Vec<&Channel> {
        self.chats_where(|c| !c.archived)
    }

    /// The chats that archived themselves or were archived by hand, newest first.
    pub fn archived_chats(&self) -> Vec<&Channel> {
        self.chats_where(|c| c.archived)
    }

    fn chats_where(&self, keep: impl Fn(&Channel) -> bool) -> Vec<&Channel> {
        let mut out: Vec<&Channel> = self
            .channels
            .iter()
            .filter(|c| c.chat && c.deleted_at.is_none() && keep(c))
            .collect();
        out.sort_by(|a, b| b.used_at.cmp(&a.used_at).then_with(|| b.id.cmp(&a.id)));
        out
    }

    /// Whether `channel_id` is a chat.
    pub fn is_chat(&self, channel_id: &str) -> bool {
        self.channel(channel_id).is_some_and(|c| c.chat)
    }

    /// Every channel that takes work, in the order the lists show them: General first, then each
    /// group's.
    pub fn work_channels(&self) -> Vec<&Channel> {
        self.home()
            .into_iter()
            .chain(self.live_groups().flat_map(|g| self.channels_in(&g.id)))
            .collect()
    }

    /// The channels of a group, in the order the host keeps them (the home channel is shown on
    /// its own, above the groups, and left out here, and so are archived channels and chats).
    pub fn channels_in<'a>(&'a self, group_id: &'a str) -> impl Iterator<Item = &'a Channel> + 'a {
        self.channels.iter().filter(move |c| {
            c.group_id == group_id && !c.home && !c.archived && !c.chat && c.deleted_at.is_none()
        })
    }

    /// The channels of a group that every app lists (the desktop sidebar and the iPhone list
    /// alike): live ones, in the host's order.
    pub fn shown_channels_in<'a>(
        &'a self,
        group_id: &'a str,
    ) -> impl Iterator<Item = &'a Channel> + 'a {
        self.channels_in(group_id).filter(|c| self.is_live(&c.id))
    }

    /// The groups the sidebar shows: all but the archived ones.
    pub fn live_groups(&self) -> impl Iterator<Item = &Group> {
        self.groups.iter().filter(|g| !g.archived)
    }

    /// A channel or chat the person can open: it exists, is not archived or deleted, and its group
    /// is not archived. Home is always live.
    pub fn is_live(&self, channel_id: &str) -> bool {
        self.channel(channel_id).is_some_and(|c| {
            c.home
                || (!c.archived
                    && c.deleted_at.is_none()
                    && self.group(&c.group_id).is_none_or(|g| !g.archived))
        })
    }

    /// The tasks of a channel, newest first.
    pub fn tasks_in<'a>(&'a self, channel_id: &'a str) -> impl Iterator<Item = &'a Task> + 'a {
        self.tasks
            .iter()
            .filter(move |t| t.channel_id == channel_id)
    }

    /// Every channel feed and task thread the client holds, in no set order.
    pub fn all_messages(&self) -> impl Iterator<Item = (&Place, &[Message])> {
        self.messages.iter().map(|(p, m)| (p, m.as_slice()))
    }

    pub fn messages(&self, place: &Place) -> &[Message] {
        self.messages.get(place).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Why words can't go to a chat, or to a task, right now: an approval needs its buttons, and the
    /// agent would never hear them. The apps ask before they empty the box, and the host refuses.
    pub fn cant_write(
        &self,
        channel_id: &str,
        task_id: Option<&str>,
        text: &str,
    ) -> Option<String> {
        let approval = |a: &Option<Ask>| a.as_ref().is_some_and(Ask::only_buttons);
        let who = match task_id {
            Some(t) => self.task(t).filter(|t| approval(&t.ask))?.title.clone(),
            None => {
                // Words to a channel go to its own agent, which asks for none. A fresh start ends
                // the question.
                self.channel(channel_id)
                    .filter(|c| c.chat && approval(&c.ask) && !crate::context::asks_fresh(text))?;
                "This chat".into()
            }
        };
        Some(format!(
            "{who} is waiting for your approval. Answer it first, then reply."
        ))
    }

    /// The same for a note on an artefact, which goes to the task or the chat that made it.
    pub fn cant_ask_about(&self, artefact_id: &str, text: &str) -> Option<String> {
        let a = self.artefact(artefact_id)?;
        let task = a.task_id.as_deref().filter(|t| self.task(t).is_some());
        self.cant_write(&a.channel_id, task, text)
    }

    /// How many things wait on the person in a channel or a chat: its open decisions (its own
    /// agent's question too) and its stopped tasks. The amber number, the same everywhere.
    pub fn needs_you_in_channel(&self, channel_id: &str) -> usize {
        let agent = self.channel(channel_id).is_some_and(|c| c.ask.is_some());
        self.tasks_in(channel_id).filter(|t| waits(t)).count() + usize::from(agent)
    }

    /// A channel's tasks still on the person's list (not closed), newest first.
    pub fn open_tasks_in<'a>(&'a self, channel_id: &'a str) -> impl Iterator<Item = &'a Task> + 'a {
        self.tasks_in(channel_id).filter(|t| !t.closed)
    }

    /// Every task still on the person's list.
    pub fn open_tasks(&self) -> usize {
        self.tasks.iter().filter(|t| !t.closed).count()
    }

    /// How many tasks wait on the person in a group's channels.
    pub fn needs_you_in_group(&self, group_id: &str) -> usize {
        self.channels_in(group_id)
            .map(|c| self.needs_you_in_channel(&c.id))
            .sum()
    }

    /// How many asks wait on the person anywhere (tasks and channel agents).
    pub fn needs_you(&self) -> usize {
        self.channels
            .iter()
            .filter(|c| self.is_live(&c.id))
            .map(|c| self.needs_you_in_channel(&c.id))
            .sum()
    }

    /// A channel's emoji, or 📁 when the person has not picked one.
    pub fn channel_emoji(c: &Channel) -> &str {
        if c.emoji.is_empty() { "📁" } else { &c.emoji }
    }

    /// A group's emoji, or 🗂️ when the person has not picked one.
    pub fn group_emoji(g: &Group) -> &str {
        if g.emoji.is_empty() {
            "🗂️"
        } else {
            &g.emoji
        }
    }
}

/// Whether a task waits on the person: a decision, or a stop to resume or drop.
pub fn waits(t: &Task) -> bool {
    !t.closed && matches!(t.state, TaskState::NeedsYou | TaskState::Stopped)
}

fn place_key(p: &Place) -> (u8, &str) {
    match p {
        Place::Channel(id) => (0, id),
        Place::Task(id) => (1, id),
    }
}

/// Sorts `list` by the place of each id in `order`. A stable sort keeps the ids `order` leaves
/// out in their old order, after the listed ones.
fn reorder<T>(list: &mut [T], order: &[String], id: impl Fn(&T) -> &String) {
    if order.is_empty() {
        return;
    }
    list.sort_by_key(|x| order.iter().position(|o| o == id(x)).unwrap_or(order.len()));
}

fn upsert<T>(list: &mut Vec<T>, item: T, id: impl Fn(&T) -> &String) {
    match list.iter().position(|x| id(x) == id(&item)) {
        Some(i) => list[i] = item,
        None => list.push(item),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use hoomate_protocol::Author;

    pub fn task(id: &str, channel: &str, state: TaskState, at: i64) -> Task {
        Task {
            work: None,
            took: None,
            id: id.into(),
            channel_id: channel.into(),
            title: format!("Task {id}"),
            state,
            summary: String::new(),
            ask: None,
            steps: vec![],
            session: None,
            created_at: at,
            updated_at: at,
            // The samples' Done tasks are closed ones.
            closed: state == TaskState::Done,
            queued: false,
            failure: None,
            named_by_you: false,
            past_plans: Vec::new(),
            seen: false,
            schedule_id: None,
            started_by: None,
            folder: String::new(),
            after: Vec::new(),
        }
    }

    /// Home, plus Personal (garden, paperwork) and Code (hoomate).
    pub fn sample() -> Workspace {
        let ch = |id: &str, g: &str, home: bool| Channel {
            id: id.into(),
            group_id: g.into(),
            name: id.into(),
            folder: format!("/w/{id}"),
            home,
            session: None,
            ask: None,
            ..Default::default()
        };
        Workspace::from_snapshot(
            0,
            Snapshot {
                workstation: Some(Workstation {
                    id: "w".into(),
                    name: "MacBook".into(),
                    host_version: String::new(),
                    hoocode_version: String::new(),
                    hoocode_trouble: String::new(),
                    mac: false,
                    folders: Vec::new(),
                }),
                groups: vec![
                    Group {
                        id: "personal".into(),
                        name: "Personal".into(),
                        ..Default::default()
                    },
                    Group {
                        id: "code".into(),
                        name: "Code".into(),
                        emoji: "💻".into(),
                        ..Default::default()
                    },
                ],
                channels: vec![
                    ch("home", "personal", true),
                    ch("garden", "personal", false),
                    ch("paperwork", "personal", false),
                    ch("hoomate", "code", false),
                ],
                tasks: vec![
                    task("t1", "garden", TaskState::Working, 10),
                    task("t2", "garden", TaskState::NeedsYou, 20),
                    task("t3", "garden", TaskState::Done, 5),
                    task("t4", "hoomate", TaskState::NeedsYou, 30),
                ],
                messages: vec![],
                ..Default::default()
            },
        )
    }

    #[test]
    fn counts_and_order() {
        let ws = sample();
        assert_eq!(ws.needs_you(), 2);
        assert_eq!(ws.needs_you_in_group("personal"), 1);
        assert_eq!(ws.needs_you_in_channel("hoomate"), 1);
        let ids: Vec<_> = ws.tasks_in("garden").map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["t2", "t1", "t3"]);
        let chans: Vec<_> = ws.channels_in("personal").map(|c| c.id.as_str()).collect();
        assert_eq!(chans, ["garden", "paperwork"]);
        assert_eq!(ws.home().unwrap().id, "home");
    }

    #[test]
    fn apply_in_order_and_refuse_gaps() {
        let mut ws = sample();
        let mut t = task("t1", "garden", TaskState::NeedsYou, 40);
        t.title = "New".into();
        ws.apply(1, Change::Task { task: t }).unwrap();
        assert_eq!(ws.task("t1").unwrap().title, "New");
        assert_eq!(ws.tasks()[0].id, "t1");
        let err = ws
            .apply(
                3,
                Change::Group {
                    group: Group {
                        id: "x".into(),
                        name: "X".into(),
                        ..Default::default()
                    },
                },
            )
            .unwrap_err();
        assert_eq!(
            err,
            ApplyError {
                expected: 2,
                got: 3
            }
        );
        assert!(ws.group("x").is_none());
        assert_eq!(ws.rev, 1);
    }

    #[test]
    fn messages_append_and_replace() {
        let mut ws = sample();
        let place = Place::Task("t1".into());
        let m = |id: &str, text: &str| Message {
            id: id.into(),
            author: Author::Worker,
            text: text.into(),
            at: 1,
            task_id: None,
            item: None,
            attachments: Vec::new(),
            step: false,
            note: None,
            documents: Vec::new(),
        };
        ws.apply_unchecked(Change::Message {
            place: place.clone(),
            message: m("m1", "Look"),
        });
        ws.apply_unchecked(Change::Message {
            place: place.clone(),
            message: m("m1", "Looking"),
        });
        ws.apply_unchecked(Change::Message {
            place: place.clone(),
            message: m("m2", "Done"),
        });
        let texts: Vec<_> = ws
            .messages(&place)
            .iter()
            .map(|m| m.text.as_str())
            .collect();
        assert_eq!(texts, ["Looking", "Done"]);
        let snap = ws.to_snapshot(1);
        assert_eq!(snap.messages[0].1.len(), 1);
        assert_eq!(snap.messages[0].1[0].text, "Done");
    }

    #[test]
    fn a_new_home_replaces_the_old() {
        let mut ws = sample();
        let mut c = ws.channel("paperwork").unwrap().clone();
        c.home = true;
        ws.apply_unchecked(Change::Channel { channel: c });
        assert_eq!(ws.home().unwrap().id, "paperwork");
        assert_eq!(ws.channels.iter().filter(|c| c.home).count(), 1);
    }
}

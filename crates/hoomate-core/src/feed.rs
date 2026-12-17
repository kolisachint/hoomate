//! What the channel feed, Home, Needs you and the task view draw, worked out once for every app.
//!
//! - [`entry`]: one feed message, with its item resolved: the ask it shows, whether its actions
//!   are still live, and the task it is about.
//! - [`home`] and [`needs_you`]: the two views that repeat items from every channel. They hold the
//!   very same messages, so an item settles everywhere at once.
//! - [`open_ask`]: the ask the keys 1, 2 and 3 answer.
//! - [`active`]: the channel's live tasks, for the tray above the composer.
//! - [`checklist`]: a task's steps with hoocode's glyphs (✓ ◉ ○ ⊗).
//! - [`thread`]: a task's conversation, with runs of tool activity folded into one block.
//! - [`task_head`]: the lines at the top of the task view: where it stands, where it lives, who
//!   started it, and where its results go.
//! - [`task_result`]: the task's newest result in its channel, with the documents it made.
//! - [`progress_label`]: "Progress · 2 of 5".

use hoomate_protocol::{
    Ask, Author, Document, ItemKind, Message, Place, StartedBy, Task, TaskState,
};

use crate::{Workspace, shown};

/// One message of a feed, as an app draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<'a> {
    /// The channel the message is in (Home and Needs you mix channels).
    pub channel: &'a str,
    pub message: &'a Message,
    /// The task the message is about.
    pub task: Option<&'a Task>,
    /// The item, when the message is one.
    pub item: Option<ItemView<'a>>,
}

/// A feed item, resolved against the workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemView<'a> {
    pub kind: ItemKind,
    /// For an ask: the question with its buttons, while it still waits.
    pub ask: Option<&'a Ask>,
    /// The line that stays once the person acted ("✓ You approved for this task"). Set by the
    /// host, else "Answered", "Closed" or "Moved on" once the item is over. Both apps fold a
    /// settled item to its head and this line.
    pub settled: Option<String>,
    /// Whether the item's actions are drawn: an ask still waiting, a result not yet closed, a
    /// stop not yet resumed.
    pub live: bool,
    pub documents: &'a [Document],
}

/// Resolves one feed message of `channel`.
pub fn entry<'a>(ws: &'a Workspace, channel: &'a str, m: &'a Message) -> Entry<'a> {
    let task = m.task_id.as_deref().and_then(|t| ws.task(t));
    let item = m.item.as_ref().map(|it| {
        let host_settled = it.settled.clone();
        let (ask, live) = match it.kind {
            ItemKind::Ask => {
                let open = match (&m.task_id, task) {
                    (Some(_), Some(t)) => t.ask.as_ref(),
                    (Some(_), None) => None,
                    (None, _) => ws.channel(channel).and_then(|c| c.ask.as_ref()),
                };
                let open = open.filter(|a| Some(&a.id) == it.ask_id.as_ref());
                (open, open.is_some())
            }
            ItemKind::Result => (
                None,
                task.is_some_and(|t| t.state == TaskState::Done && !t.closed),
            ),
            ItemKind::Stop => (None, task.is_some_and(|t| t.state == TaskState::Stopped)),
        };
        let live = live && host_settled.is_none();
        // An item that is over with no line from the host still settles to one line, so no
        // dead buttons stay: an ask is answered, a result closed, a stop moved on.
        let settled = match (it.kind, &host_settled, live) {
            (ItemKind::Ask, None, false) => Some("Answered".to_string()),
            (ItemKind::Result, None, false) => Some("Closed".to_string()),
            (ItemKind::Stop, None, false) => Some("Moved on".to_string()),
            _ => host_settled,
        };
        ItemView {
            kind: it.kind,
            ask: if live { ask } else { None },
            settled,
            live,
            documents: &it.documents,
        }
    });
    Entry {
        channel,
        message: m,
        task,
        item,
    }
}

/// A channel's feed, oldest first: the messages [`shown::visible`] keeps.
pub fn channel<'a>(ws: &'a Workspace, channel_id: &'a str) -> Vec<Entry<'a>> {
    let list = ws.messages(&Place::Channel(channel_id.to_string()));
    shown::visible(list, shown::every_step(ws), false, false)
        .into_iter()
        .map(|m| entry(ws, channel_id, m))
        .collect()
}

/// Home: the home channel's own feed as [`shown::visible`] keeps it, with every other channel's
/// asks, results and stops mixed in by time, oldest first, each entry with its channel. The same
/// channels and order as [`Workspace::home_feed`].
pub fn home(ws: &Workspace) -> Vec<Entry<'_>> {
    let Some(home) = ws.home() else {
        return Vec::new();
    };
    let list = ws.messages(&Place::Channel(home.id.clone()));
    let mut out: Vec<Entry<'_>> = shown::visible(list, shown::every_step(ws), false, false)
        .into_iter()
        .map(|m| entry(ws, &home.id, m))
        .collect();
    // Live channels only, the same as `Workspace::home_feed`: both apps show one Home.
    for c in ws.channels.iter().filter(|c| !c.home && ws.is_live(&c.id)) {
        out.extend(
            ws.messages(&Place::Channel(c.id.clone()))
                .iter()
                .filter(|m| m.item.is_some())
                .map(|m| entry(ws, &c.id, m)),
        );
    }
    // The same stable sort as `home_feed`, so both list the same messages in the same order.
    out.sort_by_key(|e| e.message.at);
    out
}

/// Needs you: every ask that still waits, from every channel, oldest first.
pub fn needs_you(ws: &Workspace) -> Vec<Entry<'_>> {
    // Live channels only, as the counts beside 🙋 Needs you (`Workspace::needs_you`) take them:
    // an archived channel's old ask must not show on one device and not be counted on another.
    let mut out: Vec<Entry<'_>> = ws
        .channels
        .iter()
        .filter(|c| ws.is_live(&c.id))
        .flat_map(|c| {
            ws.messages(&Place::Channel(c.id.clone()))
                .iter()
                .map(|m| entry(ws, &c.id, m))
        })
        .filter(|e| {
            e.item
                .as_ref()
                .is_some_and(|i| i.kind == ItemKind::Ask && i.live)
        })
        .collect();
    out.sort_by(|a, b| {
        a.message
            .at
            .cmp(&b.message.at)
            .then(a.message.id.cmp(&b.message.id))
    });
    out
}

/// Who an ask belongs to, so the answer goes to the right place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskOwner {
    Task(String),
    /// The channel agent's own question.
    Channel(String),
}

/// The ask that the keys 1, 2 and 3 answer: the open task's, else the oldest live ask in the
/// view's `entries`.
pub fn open_ask<'a>(
    ws: &'a Workspace,
    task: Option<&str>,
    entries: &[Entry<'a>],
) -> Option<(AskOwner, &'a Ask)> {
    if let Some(t) = task.and_then(|id| ws.task(id)) {
        return t.ask.as_ref().map(|a| (AskOwner::Task(t.id.clone()), a));
    }
    entries.iter().find_map(|e| {
        let ask = e.item.as_ref()?.ask?;
        let owner = match e.message.task_id.as_ref() {
            Some(t) => AskOwner::Task(t.clone()),
            None => AskOwner::Channel(e.channel.to_string()),
        };
        Some((owner, ask))
    })
}

/// The channel's live tasks, for the Active tray: working (or in line), waiting on you, stopped.
/// Newest first.
pub fn active<'a>(ws: &'a Workspace, channel_id: &'a str) -> Vec<&'a Task> {
    ws.tasks_in(channel_id)
        .filter(|t| t.state != TaskState::Done && !t.closed)
        .collect()
}

/// A checklist step's mark: hoocode's own glyphs, so the task reads the same as in its TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// ✓
    Done,
    /// ◉ the step the worker is on.
    Doing,
    /// ○
    ToDo,
    /// ⊗ the step the task stopped on.
    Stopped,
}

impl Mark {
    pub fn glyph(self) -> &'static str {
        match self {
            Mark::Done => "✓",
            Mark::Doing => "◉",
            Mark::ToDo => "○",
            Mark::Stopped => "⊗",
        }
    }
}

/// A task's steps with their marks. The first step not done is ◉ while the task works, ⊗ once it
/// stopped, and ○ while it waits on you or in line.
pub fn checklist(t: &Task) -> Vec<(Mark, &str)> {
    let current = t.steps.iter().position(|s| !s.done);
    t.steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mark = if s.done {
                Mark::Done
            } else if Some(i) == current {
                match t.state {
                    TaskState::Working if !t.queued => Mark::Doing,
                    TaskState::Stopped => Mark::Stopped,
                    _ => Mark::ToDo,
                }
            } else {
                Mark::ToDo
            };
            (mark, s.text.as_str())
        })
        .collect()
}

/// One block of a task's conversation.
#[derive(Debug, Clone, PartialEq)]
pub enum Block<'a> {
    Message(&'a Message),
    /// Tool activity in a row ("Ran npm test", "Edited plan.md"), folded under one line. `id` is
    /// the first message's id, so the app can remember which blocks are unfolded.
    Activity {
        id: &'a str,
        lines: Vec<&'a Message>,
    },
}

/// A task's conversation, with runs of activity lines folded into one block each (with every
/// step; with final answers only, the few activity lines left stand alone). With final
/// answers only (`every_step` false), the messages [`shown::visible`] keeps; `working` while the
/// task's worker is at work ([`shown::working`]).
pub fn thread(messages: &[Message], every_step: bool, working: bool) -> Vec<Block<'_>> {
    let mut out: Vec<Block<'_>> = Vec::new();
    for m in shown::visible(messages, every_step, true, working) {
        // With final answers only, the activity left is the person's own choices and plain
        // notices: each shows as its own line, not folded away.
        if m.author == Author::Activity && every_step {
            if let Some(Block::Activity { lines, .. }) = out.last_mut() {
                lines.push(m);
                continue;
            }
            out.push(Block::Activity {
                id: &m.id,
                lines: vec![m],
            });
        } else {
            out.push(Block::Message(m));
        }
    }
    out
}

/// "3 steps" or "1 step", the folded line of an activity block.
pub fn activity_summary(n: usize) -> String {
    if n == 1 {
        "1 step".to_string()
    } else {
        format!("{n} steps")
    }
}

/// "2 need you, 1 working, 0 stopped, 3 done.": the open tasks by state, for Home's morning
/// line. Closed tasks are left out; a task waiting in line counts as working.
pub fn counts_line(ws: &Workspace) -> String {
    let (mut needs, mut working, mut stopped, mut done) = (0, 0, 0, 0);
    for t in ws.tasks().iter().filter(|t| !t.closed) {
        match t.state {
            TaskState::NeedsYou => needs += 1,
            TaskState::Working => working += 1,
            TaskState::Stopped => stopped += 1,
            TaskState::Done => done += 1,
        }
    }
    format!("{needs} need you, {working} working, {stopped} stopped, {done} done.")
}

/// Home's first line in the morning: "Good morning. 2 need you, 1 working, …".
pub fn morning_line(ws: &Workspace) -> String {
    format!("Good morning. {}", counts_line(ws))
}

/// Whether the morning line shows at `hour` (0–23, local) for the chosen hour: from then until
/// noon. `None`: the person turned it off.
pub fn morning_line_shows(chosen: Option<u8>, hour: u8) -> bool {
    chosen.is_some_and(|from| hour >= from && hour < 12)
}

/// The lines at the top of the task view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskHead {
    /// "Needs you", "Queued", "Failed", "Closed"…, drawn in the state's colour.
    pub state: &'static str,
    /// The rest of the line: " · in 🪶 Inkuno · started by the agent · 6m".
    pub rest: String,
    /// "↩ Results and asks go back to 🪶 Inkuno. Use this view to look closer or take over."
    pub back: String,
}

/// The lines at the top of the task view. "started by" is left out for a task from a host that
/// did not say who started it.
pub fn task_head(ws: &Workspace, t: &Task, now_ms: i64) -> TaskHead {
    let place = ws
        .channel(&t.channel_id)
        .map(|c| format!("{} {}", Workspace::channel_emoji(c), c.name))
        .unwrap_or_default();
    let by = match t.started_by {
        Some(StartedBy::You) => " · started by you",
        Some(StartedBy::Agent) => " · started by the agent",
        None => "",
    };
    TaskHead {
        state: crate::sidebar::state_label(t),
        rest: format!(
            " · in {place}{by} · {}",
            crate::time::ago(t.created_at, now_ms)
        ),
        back: format!(
            "↩ Results and asks go back to {place}. Use this view to look closer or take over."
        ),
    }
}

/// The task's newest result in its channel's feed: its message, with the documents it made.
pub fn task_result<'a>(ws: &'a Workspace, t: &Task) -> Option<(&'a Message, &'a [Document])> {
    ws.messages(&Place::Channel(t.channel_id.clone()))
        .iter()
        .rev()
        .filter(|m| m.task_id.as_deref() == Some(t.id.as_str()))
        .find_map(|m| {
            m.item
                .as_ref()
                .filter(|i| i.kind == ItemKind::Result)
                .map(|i| (m, i.documents.as_slice()))
        })
}

/// The words of a done task's card, the same on both apps: its newest result as the person sees
/// it ([`shown::text`]), else its summary.
pub fn result_words(ws: &Workspace, t: &Task) -> String {
    task_result(ws, t)
        .map(|(m, _)| shown::text(ws, m).into_owned())
        .unwrap_or_else(|| t.summary.clone())
}

/// "Progress · 2 of 5", the label over a task's steps.
pub fn progress_label(t: &Task) -> String {
    let done = t.steps.iter().filter(|s| s.done).count();
    format!("Progress · {done} of {}", t.steps.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::{sample, task};
    use hoomate_protocol::{AskKind, AskOption, Change, FeedItem, OptionStyle, Step};

    fn ask(id: &str) -> Ask {
        Ask {
            id: id.into(),
            kind: AskKind::Approval,
            question: "Run npm test?".into(),
            detail: String::new(),
            options: vec![AskOption {
                id: "accept".into(),
                label: "Approve".into(),
                style: OptionStyle::Primary,
            }],
        }
    }

    fn msg(id: &str, at: i64, task: Option<&str>, item: Option<FeedItem>) -> Message {
        Message {
            id: id.into(),
            author: Author::Coordinator,
            text: id.into(),
            at,
            task_id: task.map(Into::into),
            item,
            attachments: Vec::new(),
            step: false,
            documents: Vec::new(),
        }
    }

    fn item(kind: ItemKind, ask_id: Option<&str>) -> Option<FeedItem> {
        Some(FeedItem {
            kind,
            ask_id: ask_id.map(Into::into),
            documents: vec![],
            settled: None,
        })
    }

    fn post(ws: &mut Workspace, ch: &str, m: Message) {
        ws.apply_unchecked(Change::Message {
            place: Place::Channel(ch.into()),
            message: m,
        });
    }

    #[test]
    fn the_morning_line_counts_open_tasks_by_state() {
        let ws = ws();
        let line = morning_line(&ws);
        assert!(line.starts_with("Good morning. "), "{line}");
        assert!(line.ends_with(" done."), "{line}");
        assert!(morning_line_shows(Some(8), 9));
        assert!(!morning_line_shows(Some(8), 7));
        assert!(!morning_line_shows(Some(8), 13));
        assert!(!morning_line_shows(None, 9));
    }

    /// garden: t2 waits on ask a2 (item i1); hoomate: t4 done (item i2); home: a plain line.
    fn ws() -> Workspace {
        let mut ws = sample();
        let mut t2 = ws.task("t2").unwrap().clone();
        t2.ask = Some(ask("a2"));
        ws.apply_unchecked(Change::Task { task: t2 });
        let mut t4 = task("t4", "hoomate", TaskState::Done, 30);
        t4.closed = false;
        ws.apply_unchecked(Change::Task { task: t4 });
        post(&mut ws, "garden", msg("g0", 1, None, None));
        post(
            &mut ws,
            "garden",
            msg("i1", 5, Some("t2"), item(ItemKind::Ask, Some("a2"))),
        );
        post(
            &mut ws,
            "hoomate",
            msg("i2", 3, Some("t4"), item(ItemKind::Result, None)),
        );
        post(&mut ws, "home", msg("h1", 4, None, None));
        ws
    }

    #[test]
    fn an_archived_group_leaves_every_list_on_both_apps() {
        let mut ws = ws();
        assert_eq!(needs_you(&ws).len(), ws.needs_you_in_group("personal"));
        assert!(home(&ws).iter().any(|e| e.message.id == "i2"));
        let mut code = ws.group("code").unwrap().clone();
        code.archived = true;
        ws.apply_unchecked(Change::Group { group: code });
        // The result of hoomate's task leaves Home, and no list names the archived group.
        assert!(home(&ws).iter().all(|e| e.message.id != "i2"));
        assert!(ws.live_groups().all(|g| g.id != "code"));
        assert_eq!(ws.shown_channels_in("code").count(), 0);
        let rows = crate::sidebar::rows(&ws, &crate::sidebar::SidebarState::default());
        assert!(
            rows.iter()
                .all(|r| r.label != "Code" && r.label != "hoomate")
        );
    }

    #[test]
    fn an_archived_channel_ask_is_neither_listed_nor_counted() {
        let mut ws = ws();
        assert_eq!(needs_you(&ws).len(), 1);
        let mut garden = ws.channel("garden").unwrap().clone();
        garden.archived = true;
        ws.apply_unchecked(Change::Channel { channel: garden });
        assert_eq!(needs_you(&ws).len(), 0);
        assert_eq!(ws.needs_you(), 0);
    }

    #[test]
    fn the_keys_answer_the_open_task_first_then_the_oldest_waiting_ask() {
        let mut ws = ws();
        let feed = needs_you(&ws);
        let (owner, a) = open_ask(&ws, None, &feed).unwrap();
        assert_eq!((owner, a.id.as_str()), (AskOwner::Task("t2".into()), "a2"));
        // An open task without an ask answers nothing, even with asks in the feed.
        assert!(open_ask(&ws, Some("t4"), &feed).is_none());
        // The channel agent's own question goes to the channel.
        let mut home = ws.channel("home").unwrap().clone();
        home.ask = Some(ask("c1"));
        ws.apply_unchecked(Change::Channel { channel: home });
        post(
            &mut ws,
            "home",
            msg("h2", 0, None, item(ItemKind::Ask, Some("c1"))),
        );
        let feed = needs_you(&ws);
        let (owner, a) = open_ask(&ws, None, &feed).unwrap();
        assert_eq!(
            (owner, a.id.as_str()),
            (AskOwner::Channel("home".into()), "c1")
        );
    }

    #[test]
    fn a_waiting_ask_is_live_with_its_buttons() {
        let ws = ws();
        let feed = channel(&ws, "garden");
        assert_eq!(feed.len(), 2);
        let it = feed[1].item.as_ref().unwrap();
        assert!(it.live);
        assert_eq!(it.ask.unwrap().id, "a2");
        assert_eq!(feed[1].task.unwrap().id, "t2");
        assert!(feed[0].item.is_none());
    }

    #[test]
    fn an_item_settles_from_the_host_or_when_its_ask_is_gone() {
        let mut ws = ws();
        let mut m = ws.messages(&Place::Channel("garden".into()))[1].clone();
        m.item.as_mut().unwrap().settled = Some("✓ You approved for this task".into());
        post(&mut ws, "garden", m);
        let feed = channel(&ws, "garden");
        let it = feed[1].item.as_ref().unwrap();
        assert!(!it.live && it.ask.is_none());
        assert_eq!(it.settled.as_deref(), Some("✓ You approved for this task"));
        // Needs you drops it; Home keeps it, settled.
        assert!(needs_you(&ws).is_empty());
        assert!(home(&ws).iter().any(|e| e.message.id == "i1"));

        // The task moved on with no line from the host: no dead buttons.
        let mut ws = self::ws();
        let mut t2 = ws.task("t2").unwrap().clone();
        t2.ask = None;
        t2.state = TaskState::Working;
        ws.apply_unchecked(Change::Task { task: t2 });
        let feed = channel(&ws, "garden");
        let it = feed[1].item.as_ref().unwrap();
        assert!(!it.live);
        assert_eq!(it.settled.as_deref(), Some("Answered"));
    }

    #[test]
    fn home_mixes_items_by_time_like_home_feed() {
        let ws = ws();
        let ids: Vec<_> = home(&ws).iter().map(|e| e.message.id.as_str()).collect();
        // g0 is a plain line in garden: only Home's own lines and items come.
        assert_eq!(ids, ["i2", "h1", "i1"]);
        assert_eq!(home(&ws)[0].channel, "hoomate");
        assert!(home(&ws)[0].item.as_ref().unwrap().live);
        let same: Vec<_> = ws.home_feed().iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, same);
    }

    #[test]
    fn needs_you_lists_live_asks_including_a_channel_agents() {
        let mut ws = ws();
        let mut c = ws.channel("paperwork").unwrap().clone();
        c.ask = Some(ask("c1"));
        ws.apply_unchecked(Change::Channel { channel: c });
        post(
            &mut ws,
            "paperwork",
            msg("i3", 9, None, item(ItemKind::Ask, Some("c1"))),
        );
        let ids: Vec<_> = needs_you(&ws)
            .iter()
            .map(|e| e.message.id.as_str())
            .collect();
        assert_eq!(ids, ["i1", "i3"]);
    }

    #[test]
    fn closing_ends_a_result_and_resuming_ends_a_stop() {
        let mut ws = ws();
        let mut t4 = ws.task("t4").unwrap().clone();
        t4.closed = true;
        ws.apply_unchecked(Change::Task { task: t4 });
        assert!(!channel(&ws, "hoomate")[0].item.as_ref().unwrap().live);

        let mut t1 = ws.task("t1").unwrap().clone();
        t1.state = TaskState::Stopped;
        ws.apply_unchecked(Change::Task { task: t1.clone() });
        post(
            &mut ws,
            "garden",
            msg("s1", 9, Some("t1"), item(ItemKind::Stop, None)),
        );
        assert!(channel(&ws, "garden")[2].item.as_ref().unwrap().live);
        t1.state = TaskState::Working;
        ws.apply_unchecked(Change::Task { task: t1 });
        assert!(!channel(&ws, "garden")[2].item.as_ref().unwrap().live);
    }

    #[test]
    fn active_tray_holds_live_tasks() {
        let ws = ws();
        let ids: Vec<_> = active(&ws, "garden")
            .iter()
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(ids, ["t2", "t1"]);
        assert!(active(&ws, "hoomate").is_empty());
    }

    #[test]
    fn checklist_marks() {
        let mut t = task("x", "c", TaskState::Working, 1);
        t.steps = ["Read", "Write", "Test"]
            .iter()
            .enumerate()
            .map(|(i, s)| Step {
                text: s.to_string(),
                done: i == 0,
            })
            .collect();
        let marks = |t: &Task| -> String { checklist(t).iter().map(|(m, _)| m.glyph()).collect() };
        assert_eq!(marks(&t), "✓◉○");
        t.state = TaskState::Stopped;
        assert_eq!(marks(&t), "✓⊗○");
        t.state = TaskState::NeedsYou;
        assert_eq!(marks(&t), "✓○○");
        t.state = TaskState::Working;
        t.queued = true;
        assert_eq!(marks(&t), "✓○○");
    }

    #[test]
    fn activity_runs_fold() {
        let m = |id: &str, author| Message {
            id: id.into(),
            author,
            text: id.into(),
            at: 1,
            task_id: None,
            item: None,
            attachments: Vec::new(),
            step: false,
            documents: Vec::new(),
        };
        let msgs = vec![
            m("a", Author::Worker),
            m("b", Author::Activity),
            m("c", Author::Activity),
            m("d", Author::Worker),
            m("e", Author::Activity),
        ];
        let blocks = thread(&msgs, true, false);
        assert_eq!(blocks.len(), 4);
        match &blocks[1] {
            Block::Activity { id, lines } => {
                assert_eq!(*id, "b");
                assert_eq!(lines.len(), 2);
            }
            b => panic!("{b:?}"),
        }
        assert_eq!(activity_summary(2), "2 steps");
        assert_eq!(activity_summary(1), "1 step");
        // With final answers only, the activity left (your choices) stands alone.
        let blocks = thread(&msgs, false, false);
        assert!(blocks.iter().all(|b| matches!(b, Block::Message(_))));
    }

    #[test]
    fn the_task_view_head_says_who_started_it() {
        let mut ws = sample();
        let mut t = ws.task("t2").unwrap().clone();
        let min = 60_000;
        let head = task_head(&ws, &t, 20 + 6 * min);
        assert_eq!(head.state, "Needs you");
        assert_eq!(head.rest, " · in 📁 garden · 6m");
        assert_eq!(
            head.back,
            "↩ Results and asks go back to 📁 garden. Use this view to look closer or take over."
        );
        t.started_by = Some(StartedBy::Agent);
        assert_eq!(
            task_head(&ws, &t, 20).rest,
            " · in 📁 garden · started by the agent · now"
        );
        t.started_by = Some(StartedBy::You);
        t.queued = true;
        t.state = TaskState::Working;
        ws.apply_unchecked(Change::Task { task: t.clone() });
        let head = task_head(&ws, &t, 20);
        assert_eq!(head.state, "Queued");
        assert_eq!(head.rest, " · in 📁 garden · started by you · now");
    }

    #[test]
    fn a_task_result_is_its_newest_one() {
        let mut ws = ws();
        let t4 = ws.task("t4").unwrap().clone();
        let doc = |p: &str| Document {
            path: p.into(),
            kind: "markdown".into(),
            title: String::new(),
        };
        let result = |docs| {
            Some(FeedItem {
                kind: ItemKind::Result,
                ask_id: None,
                documents: docs,
                settled: None,
            })
        };
        post(
            &mut ws,
            "hoomate",
            msg("r1", 40, Some("t4"), result(vec![doc("old.md")])),
        );
        post(
            &mut ws,
            "hoomate",
            msg("r2", 50, Some("t4"), result(vec![doc("new.md")])),
        );
        post(&mut ws, "hoomate", msg("x", 60, Some("t4"), None));
        let (m, docs) = task_result(&ws, &t4).unwrap();
        assert_eq!(m.id, "r2");
        assert_eq!(docs[0].path, "new.md");
        let t1 = ws.task("t1").unwrap().clone();
        assert!(task_result(&ws, &t1).is_none());
    }

    #[test]
    fn progress_counts_done_steps() {
        let mut t = task("t", "garden", TaskState::Working, 0);
        assert_eq!(progress_label(&t), "Progress · 0 of 0");
        t.steps = vec![
            Step {
                text: "a".into(),
                done: true,
            },
            Step {
                text: "b".into(),
                done: false,
            },
        ];
        assert_eq!(progress_label(&t), "Progress · 1 of 2");
    }
}

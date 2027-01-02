//! What Home, Now and Scheduled show, worked out once for both apps: what waits on the person,
//! which results are new, what the agents do, what runs next, and what was decided.

use hoomate_protocol::{
    Ask, AskKind, Author, ItemKind, Message, Millis, OptionStyle, Place, Pulse, Rule, Schedule,
    Task, TaskState,
};

use crate::artefacts::{self, ArtefactRow, ago};
use crate::live::{self, Alive, Live};
use crate::when::{self, Zone};
use crate::words::{channel_name, count_of};
use crate::{Workspace, feed, waits};

/// How a task's state is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateMark {
    /// A ring with how far it is.
    Working,
    /// The host finds nothing it does: the person looks.
    Stuck,
    /// A clock: it waits for a free place.
    InLine,
    NeedsYou,
    Stopped,
    /// Done, not seen yet.
    New,
    Finished,
}

pub fn mark(t: &Task) -> StateMark {
    if t.is_finished() {
        return StateMark::Finished;
    }
    match t.state {
        TaskState::Working if t.queued => StateMark::InLine,
        TaskState::Working if t.work.as_ref().is_some_and(|w| w.pulse == Pulse::Stuck) => {
            StateMark::Stuck
        }
        TaskState::Working => StateMark::Working,
        TaskState::NeedsYou => StateMark::NeedsYou,
        TaskState::Stopped => StateMark::Stopped,
        TaskState::Done => StateMark::New,
    }
}

/// The emoji of a mark, with Appearance › Use emoji for states on.
pub fn mark_emoji(m: StateMark) -> &'static str {
    match m {
        StateMark::Working | StateMark::InLine => "🔄",
        StateMark::Stuck => "⚠️",
        StateMark::NeedsYou => "🙋",
        StateMark::Stopped => "⏸️",
        StateMark::New | StateMark::Finished => "✅",
    }
}

/// An answer button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    /// What it means, under the label; may be empty.
    pub detail: String,
    pub suggested: bool,
    pub danger: bool,
}

/// One thing that waits on the person: a decision, or a stopped task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    /// `task:<id>` or `channel:<id>` (the channel agent's own question).
    pub key: String,
    pub channel_id: String,
    pub channel_emoji: String,
    pub task_id: Option<String>,
    /// The task's title, or the channel's name.
    pub title: String,
    /// The question, or why it stopped.
    pub question: String,
    /// The command or the files, behind Show details. Empty: none.
    pub detail: String,
    pub ask_id: Option<String>,
    pub choices: Vec<Choice>,
    /// Approve, Approve for this task, Decline; otherwise the choices are answers to a question.
    pub approval: bool,
    /// It stopped: Resume, Start again, Drop it.
    pub stopped: bool,
    /// "5m".
    pub age: String,
}

pub fn choices(ws: &Workspace, a: &Ask) -> Vec<Choice> {
    if let Some(place) = a.needs_place() {
        return crate::needs::folder_choices(ws, place);
    }
    a.options
        .iter()
        .map(|o| Choice {
            id: o.id.clone(),
            label: o.label.clone(),
            detail: meaning(a, &o.label).unwrap_or_default(),
            suggested: a.kind != AskKind::Approval && o.style == OptionStyle::Primary,
            danger: o.style == OptionStyle::Danger,
        })
        .collect()
}

/// What an answer to a question means: the line "Garamond: easy to read" of the ask's detail.
fn meaning(a: &Ask, label: &str) -> Option<String> {
    if a.kind == AskKind::Approval {
        return None;
    }
    a.detail
        .lines()
        .find_map(|l| l.strip_prefix(label)?.strip_prefix(": "))
        .map(str::to_string)
}

/// Why a stopped task stopped.
pub fn stop_reason(t: &Task) -> String {
    match &t.failure {
        Some(f) => {
            let mut s = crate::shown::reason(f).to_string();
            if s.is_empty() {
                s = "It failed".into();
            }
            // "you declined the change" begins a line here. The names stay as they are.
            if !["hoomate", "hoocode"].iter().any(|n| s.starts_with(n))
                && let Some(c) = s.chars().next()
            {
                s.replace_range(..c.len_utf8(), &c.to_uppercase().to_string());
            }
            format!("{s}.")
        }
        None => "You stopped it.".into(),
    }
}

/// The one line on where a task stands: its question, why it stopped, its result, or its step.
pub fn line(ws: &Workspace, t: &Task) -> String {
    match t.state {
        TaskState::NeedsYou => t
            .ask
            .as_ref()
            .map(|a| a.question.clone())
            .unwrap_or_else(|| "Waits for you".into()),
        TaskState::Stopped => stop_reason(t),
        TaskState::Done => result(ws, t),
        TaskState::Working if t.queued => match waits_for(ws, t) {
            Some(d) if d.state == TaskState::Stopped => {
                format!("Waits for “{}”, which stopped", d.title)
            }
            Some(d) => format!("Waits for “{}”", d.title),
            None => "Waits for a free place".into(),
        },
        TaskState::Working if t.steps.is_empty() && t.session.is_some() => did_last(ws, t)
            .map(|(words, _)| words)
            .unwrap_or_else(|| current_step(t)),
        TaskState::Working => current_step(t),
    }
}

/// [`line`] in a list, where it is all there is: an agent that says nothing says so here.
pub fn line_now(ws: &Workspace, t: &Task, now: Millis) -> String {
    match live::live(ws, t, now) {
        Some(l) if l.alive != Alive::Working => format!("{}. {}", l.word, l.words),
        // No plan, so the step it does is all there is to say.
        Some(l) if t.steps.is_empty() && t.session.is_some() => l.words,
        _ => line(ws, t),
    }
}

/// What a task's agent did last in its running turn, and when.
pub fn did_last(ws: &Workspace, t: &Task) -> Option<(String, Millis)> {
    let list = ws.messages(&Place::Task(t.id.clone()));
    let since = list
        .iter()
        .rposition(|m| matches!(m.author, Author::You | Author::Coordinator))
        .map_or(0, |i| i + 1);
    crate::shown::activity(crate::shown::steps(&list[since..]), 1).pop()
}

/// The task that `t` has to wait for: the first one it comes after that is not done. One that
/// is gone holds nobody.
pub fn waits_for<'a>(ws: &'a Workspace, t: &Task) -> Option<&'a Task> {
    t.after
        .iter()
        .filter_map(|id| ws.task(id))
        .find(|d| d.state != TaskState::Done)
}

/// A done task's result in one line.
pub fn result(ws: &Workspace, t: &Task) -> String {
    let words = feed::result_words(ws, t);
    match words.trim() {
        "" => "Done".into(),
        w => w.to_string(),
    }
}

/// The step a working task is on.
pub fn current_step(t: &Task) -> String {
    match t.steps.iter().find(|s| !s.done) {
        Some(s) => s.text.clone(),
        None if !t.steps.is_empty() => "Wrapping up".into(),
        None if t.session.is_none() => "Starting".into(),
        None => "Working on it".into(),
    }
}

/// How far a task is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
}

impl Progress {
    pub fn of(t: &Task) -> Progress {
        Progress {
            done: t.steps.iter().filter(|s| s.done).count() as u32,
            total: t.steps.len() as u32,
        }
    }

    /// 0 to 1.
    pub fn part(self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            self.done as f32 / self.total as f32
        }
    }

    /// "2/5", or empty without a plan.
    pub fn short(self) -> String {
        if self.total == 0 {
            String::new()
        } else {
            format!("{}/{}", self.done, self.total)
        }
    }
}

fn emoji_of(ws: &Workspace, channel_id: &str) -> String {
    ws.channel(channel_id)
        .map(|c| Workspace::channel_emoji(c).to_string())
        .unwrap_or_default()
}

/// A task as something that waits on the person; `None` when it does not.
pub fn turn(ws: &Workspace, t: &Task, now: Millis) -> Option<Turn> {
    if !waits(t) {
        return None;
    }
    let ask = t.ask.as_ref();
    Some(Turn {
        key: format!("task:{}", t.id),
        channel_id: t.channel_id.clone(),
        channel_emoji: emoji_of(ws, &t.channel_id),
        task_id: Some(t.id.clone()),
        title: t.title.clone(),
        question: match ask {
            Some(a) => question(a),
            None => line(ws, t),
        },
        detail: ask.map(detail).unwrap_or_default(),
        ask_id: ask.map(|a| a.id.clone()),
        choices: ask.map(|a| choices(ws, a)).unwrap_or_default(),
        approval: ask.is_some_and(|a| a.kind == AskKind::Approval),
        stopped: t.state == TaskState::Stopped,
        age: crate::time::ago(t.updated_at, now),
    })
}

/// Work that waits for a folder says at once what to do: a phone has no button for it.
fn question(a: &Ask) -> String {
    match a.needs_place() {
        Some(_) => format!("{}. {}", a.question.trim_end_matches('.'), a.detail),
        None => a.question.clone(),
    }
}

/// What Show details opens: the command or the files, or what a question says beside its answers,
/// which have their own lines under them.
fn detail(a: &Ask) -> String {
    match a.needs_place() {
        Some(_) => String::new(),
        None if a.kind == AskKind::Approval => a.detail.clone(),
        None => {
            let of_an_answer = |l: &str| {
                a.options.iter().any(|o| {
                    l.strip_prefix(&o.label)
                        .is_some_and(|r| r.starts_with(": "))
                })
            };
            a.detail
                .lines()
                .filter(|l| !of_an_answer(l))
                .collect::<Vec<_>>()
                .join("\n")
        }
    }
}

/// The channel agent's own question.
pub fn channel_turn(ws: &Workspace, channel_id: &str, now: Millis) -> Option<Turn> {
    let c = ws.channel(channel_id)?;
    let ask = c.ask.as_ref()?;
    let at = ws
        .messages(&Place::Channel(c.id.clone()))
        .iter()
        .rev()
        .find(|m| {
            m.item
                .as_ref()
                .is_some_and(|i| i.ask_id.as_ref() == Some(&ask.id))
        })
        .map(|m| m.at)
        .unwrap_or(now);
    Some(Turn {
        key: format!("channel:{}", c.id),
        channel_id: c.id.clone(),
        channel_emoji: emoji_of(ws, &c.id),
        task_id: None,
        title: c.name.clone(),
        question: question(ask),
        detail: detail(ask),
        ask_id: Some(ask.id.clone()),
        choices: choices(ws, ask),
        approval: ask.kind == AskKind::Approval,
        stopped: false,
        age: crate::time::ago(at, now),
    })
}

/// Your turn: every open decision, the oldest first, then the stopped tasks.
pub fn turns(ws: &Workspace, now: Millis) -> Vec<Turn> {
    let mut out: Vec<(bool, Millis, Turn)> = ws
        .tasks()
        .iter()
        .filter(|t| ws.is_live(&t.channel_id))
        .filter_map(|t| {
            Some((
                t.state == TaskState::Stopped,
                t.updated_at,
                turn(ws, t, now)?,
            ))
        })
        .collect();
    out.extend(
        ws.channels
            .iter()
            .filter(|c| c.ask.is_some() && ws.is_live(&c.id))
            .filter_map(|c| Some((false, c.used_at, channel_turn(ws, &c.id, now)?))),
    );
    out.sort_by(|a, b| (a.0, a.1, &a.2.key).cmp(&(b.0, b.1, &b.2.key)));
    out.into_iter().map(|(_, _, t)| t).collect()
}

/// A result the person has not seen: its artefact, or its words when it made none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fresh {
    pub task_id: String,
    pub artefact: Option<ArtefactRow>,
    /// The result's words.
    pub text: String,
    /// "🌱 Garden, 2h ago", or "🌱 Garden, and 2 more".
    pub detail: String,
}

/// New for you, newest first.
pub fn fresh(ws: &Workspace, now: Millis) -> Vec<Fresh> {
    fresh_tasks(ws)
        .map(|t| {
            let made = artefacts::of_task(ws, &t.id);
            let place = ws
                .channel(&t.channel_id)
                .map(channel_name)
                .unwrap_or_default();
            let detail = match made.len() {
                0 | 1 => format!("{place}, {}", ago(t.updated_at, now)),
                n => format!("{place}, and {} more", n - 1),
            };
            Fresh {
                task_id: t.id.clone(),
                artefact: made.first().map(|a| ArtefactRow {
                    detail: detail.clone(),
                    ..artefacts::row(ws, a, now, true)
                }),
                text: result(ws, t),
                detail,
            }
        })
        .collect()
}

/// The done tasks whose result nobody has seen.
pub fn fresh_tasks(ws: &Workspace) -> impl Iterator<Item = &Task> {
    ws.tasks()
        .iter()
        .filter(|t| mark(t) == StateMark::New && ws.is_live(&t.channel_id))
}

/// The new results that show on an open page: a channel's, a task's own, or the one an artefact
/// belongs to. The app marks them as seen once the person moves on.
pub fn fresh_on(ws: &Workspace, page: &crate::ask::Opened) -> Vec<String> {
    use crate::ask::Opened;
    fresh_tasks(ws)
        .filter(|t| match page {
            Opened::Channel(c) => t.channel_id == *c,
            Opened::Task(id) => t.id == *id,
            Opened::Artefact(a) => {
                ws.artefact(a).and_then(|a| a.task_id.as_deref()) == Some(t.id.as_str())
            }
        })
        .map(|t| t.id.clone())
        .collect()
}

/// Whether the Artefacts place has something new.
pub fn has_fresh_artefacts(ws: &Workspace) -> bool {
    artefacts::list(ws, None)
        .iter()
        .any(|a| artefacts::is_fresh(ws, a) && ws.is_live(&a.channel_id))
}

/// One line on a task at work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkRow {
    pub task_id: String,
    pub title: String,
    pub step: String,
    pub progress: Progress,
    pub in_line: bool,
    pub channel_emoji: String,
    /// How its agent is; `None` in line.
    pub live: Option<Live>,
}

/// The tasks at work, in one channel or in all: the running ones first, then those in line.
pub fn working(ws: &Workspace, channel_id: Option<&str>, now: Millis) -> Vec<WorkRow> {
    let mut list = working_tasks(ws, channel_id);
    list.sort_by(|a, b| (a.queued, a.created_at, &a.id).cmp(&(b.queued, b.created_at, &b.id)));
    list.into_iter()
        .map(|t| WorkRow {
            task_id: t.id.clone(),
            title: t.title.clone(),
            step: line_now(ws, t, now),
            progress: Progress::of(t),
            in_line: t.queued,
            channel_emoji: emoji_of(ws, &t.channel_id),
            live: live::live(ws, t, now),
        })
        .collect()
}

fn working_tasks<'a>(ws: &'a Workspace, channel_id: Option<&str>) -> Vec<&'a Task> {
    ws.tasks()
        .iter()
        .filter(|t| {
            t.state == TaskState::Working
                && !t.closed
                && channel_id.is_none_or(|c| c == t.channel_id)
                && ws.is_live(&t.channel_id)
        })
        .collect()
}

/// How far the running agents are together, for the ring on the Now button.
pub fn overall(ws: &Workspace) -> Progress {
    working_tasks(ws, None)
        .into_iter()
        .filter(|t| !t.queued)
        .map(Progress::of)
        .fold(Progress::default(), |a, b| Progress {
            done: a.done + b.done,
            total: a.total + b.total,
        })
}

/// How many agents run now.
pub fn running(ws: &Workspace) -> usize {
    working_tasks(ws, None).iter().filter(|t| !t.queued).count()
}

/// How many tasks wait for a free place.
pub fn in_line(ws: &Workspace) -> usize {
    working_tasks(ws, None).iter().filter(|t| t.queued).count()
}

/// Whether any agent does something right now: then, and only then, the ring turns.
pub fn is_moving(ws: &Workspace, now: Millis) -> bool {
    working_tasks(ws, None)
        .iter()
        .filter_map(|t| live::live(ws, t, now))
        .any(|l| l.alive == Alive::Working)
}

/// "2 agents are working, 1 in line." What waits has its own row under it: with only that, empty.
pub fn now_line(ws: &Workspace) -> String {
    if ws.away.is_some() {
        return "Your laptop can't be reached, so this is how it was.".into();
    }
    let all = working_tasks(ws, None).len();
    let run = running(ws);
    let mut parts = Vec::new();
    match run {
        0 => {}
        1 => parts.push("1 agent is working".to_string()),
        n => parts.push(format!("{n} agents are working")),
    }
    if all > run {
        parts.push(format!("{} in line", all - run));
    }
    match parts.as_slice() {
        [] if ws.needs_you() > 0 => String::new(),
        [] => "No agent is working.".into(),
        parts => format!("{}.", parts.join(", ")),
    }
}

/// What the Now button says aloud: a screen reader has no row under it, so what waits is in the line.
pub fn now_spoken(ws: &Workspace) -> String {
    let line = now_line(ws);
    let waits = match ws.needs_you() {
        0 => return line,
        1 => "1 waits for you.".to_string(),
        n => format!("{n} wait for you."),
    };
    if running(ws) == 0 && ws.away.is_none() {
        waits
    } else {
        format!("{line} {waits}")
    }
}

/// The two lines beside the Now button: "2 agents working", "Next: tomorrow, 7:00 AM". The second
/// is empty when nothing is scheduled.
pub fn now_button(ws: &Workspace, now: Millis, zone: &Zone) -> (String, String) {
    let stuck = ws
        .tasks()
        .iter()
        .filter(|t| !t.closed && t.work.as_ref().is_some_and(|w| w.pulse == Pulse::Stuck))
        .count();
    let first = match running(ws) {
        _ if ws.away.is_some() => "Not connected".to_string(),
        _ if stuck > 0 => format!("{} may be stuck", count_of(stuck, "agent", "agents")),
        0 if ws.needs_you() > 0 => "Waiting for you".to_string(),
        0 => "All quiet".to_string(),
        n => format!("{} working", count_of(n, "agent", "agents")),
    };
    let second = match next_schedule(ws) {
        Some(s) => format!("Next: {}", when::moment_in_words(s.next, now, zone)),
        None => String::new(),
    };
    (first, second)
}

/// Whether the Now button has anything to tell: what works, what may be stuck, or what comes next.
/// With nothing of that the desktop leaves it out.
pub fn now_says_something(ws: &Workspace) -> bool {
    !working_tasks(ws, None).is_empty() || next_schedule(ws).is_some()
}

/// The line under Home's greeting, when its lists below don't say it: that nothing waits, or how to
/// begin. Else empty, as when the laptop is away, which the line over the page says.
pub fn home_line(ws: &Workspace) -> String {
    if ws.away.is_some() {
        return String::new();
    }
    if ws.tasks().is_empty() && ws.chats().is_empty() {
        return "Ask for something below to begin.".into();
    }
    if ws.needs_you() == 0 && fresh_tasks(ws).next().is_none() {
        return "Nothing needs you.".into();
    }
    String::new()
}

pub fn greeting(hour: u8) -> &'static str {
    match hour {
        0..5 => "Good night",
        5..12 => "Good morning",
        12..17 => "Good afternoon",
        _ => "Good evening",
    }
}

/// Home's morning line, from the chosen hour until noon: "Since last night, 3 tasks finished."
/// `None` when it is off, the hour is wrong, or nothing finished.
pub fn morning_line(ws: &Workspace, from: Option<u8>, now: Millis, zone: &Zone) -> Option<String> {
    let hour = zone.hour(now);
    if !from.is_some_and(|f| hour >= f && hour < 12) {
        return None;
    }
    let since = zone.midnight(now) - 6 * 60 * 60_000;
    let n = ws
        .tasks()
        .iter()
        .filter(|t| t.state == TaskState::Done && t.updated_at > since && ws.is_live(&t.channel_id))
        .count();
    (n > 0).then(|| {
        format!(
            "Since last night, {} finished.",
            count_of(n, "task", "tasks")
        )
    })
}

/// Something the person decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub task_id: Option<String>,
    pub task_title: String,
    pub channel_id: String,
    pub channel_emoji: String,
    /// "Approved", "Chose Red".
    pub answer: String,
    pub question: String,
    pub at: Millis,
    /// "5m".
    pub age: String,
}

/// What was decided, newest first: everywhere, or in one task.
pub fn decided(ws: &Workspace, task_id: Option<&str>, now: Millis) -> Vec<Decision> {
    let mut out: Vec<Decision> = ws
        .channels
        .iter()
        .filter(|c| ws.is_live(&c.id) || task_id.is_some())
        .flat_map(|c| {
            ws.messages(&Place::Channel(c.id.clone()))
                .iter()
                .filter(|m| task_id.is_none_or(|t| m.task_id.as_deref() == Some(t)))
                .filter_map(|m| {
                    let task = m.task_id.as_deref().and_then(|t| ws.task(t));
                    Some(Decision {
                        answer: answer_words(m)?,
                        task_id: m.task_id.clone(),
                        task_title: task
                            .map(|t| t.title.clone())
                            .unwrap_or_else(|| c.name.clone()),
                        channel_id: c.id.clone(),
                        channel_emoji: emoji_of(ws, &c.id),
                        question: question_words(&m.text).trim_end_matches('?').to_string(),
                        at: m.at,
                        age: crate::time::ago(m.at, now),
                    })
                })
        })
        .collect();
    out.sort_by_key(|d| std::cmp::Reverse(d.at));
    out
}

/// A question as the feed keeps it ("Plan needs you: Which one?") without its lead.
pub fn question_words(text: &str) -> &str {
    text.split_once(" needs you: ").map_or(text, |(_, q)| q)
}

/// What the person answered, when `m` is a decision they made: "You approved." is "Approved".
fn answer_words(m: &Message) -> Option<String> {
    let item = m.item.as_ref().filter(|i| i.kind == ItemKind::Ask)?;
    let rest = item.settled.as_deref()?.strip_prefix("You ")?;
    let rest = rest.trim_end_matches('.');
    let mut c = rest.chars();
    let first = c.next()?;
    Some(first.to_uppercase().chain(c).collect())
}

/// One schedule in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleRow {
    pub id: String,
    pub title: String,
    pub on: bool,
    /// "7:00 AM", or "Off".
    pub time: String,
    /// "Weekdays, in 🌱 Garden".
    pub detail: String,
    /// "Tomorrow, 7:00 AM".
    pub next: String,
    pub channel_id: String,
    pub channel_emoji: String,
    /// What the last run made.
    pub last_artefact: Option<ArtefactRow>,
    /// The last run, while it still works.
    pub running_task: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleGroup {
    /// "Today", "Tomorrow", "Friday", "Dec 30" or "Off".
    pub title: String,
    pub rows: Vec<ScheduleRow>,
}

/// The schedules of one channel or of all, the next to run first, those that are off last. A
/// one-time schedule that ran is left out.
pub fn schedules<'a>(ws: &'a Workspace, channel_id: Option<&str>) -> Vec<&'a Schedule> {
    let mut out: Vec<&Schedule> = ws
        .schedules
        .iter()
        .filter(|s| {
            !s.ran && channel_id.is_none_or(|c| c == s.channel_id) && ws.is_live(&s.channel_id)
        })
        .collect();
    out.sort_by(|a, b| (!a.on, a.next, &a.id).cmp(&(!b.on, b.next, &b.id)));
    out
}

pub fn next_schedule(ws: &Workspace) -> Option<&Schedule> {
    schedules(ws, None).into_iter().find(|s| s.on)
}

pub fn schedule_row(ws: &Workspace, s: &Schedule, now: Millis, zone: &Zone) -> ScheduleRow {
    let last = s.last.as_ref().and_then(|(t, _)| ws.task(t));
    let place = ws
        .channel(&s.channel_id)
        .map(channel_name)
        .unwrap_or_default();
    ScheduleRow {
        id: s.id.clone(),
        title: s.title.clone(),
        on: s.on,
        time: if s.on {
            when::time_label(s.next, zone)
        } else {
            "Off".into()
        },
        detail: format!("{}, in {place}", when::rule_days(s.rule)),
        next: when::moment_label(s.next, now, zone),
        channel_id: s.channel_id.clone(),
        channel_emoji: emoji_of(ws, &s.channel_id),
        last_artefact: last
            .and_then(|t| artefacts::of_task(ws, &t.id).into_iter().next())
            .map(|a| artefacts::row(ws, a, now, false)),
        running_task: last
            .filter(|t| t.state == TaskState::Working)
            .map(|t| t.id.clone()),
    }
}

/// The Scheduled place: rows by the day they run.
pub fn schedule_groups(ws: &Workspace, now: Millis, zone: &Zone) -> Vec<ScheduleGroup> {
    let mut out: Vec<ScheduleGroup> = Vec::new();
    for s in schedules(ws, None) {
        let title = if s.on {
            when::day_label(s.next, now, zone)
        } else {
            "Off".into()
        };
        let row = schedule_row(ws, s, now, zone);
        match out.iter_mut().find(|g| g.title == title) {
            Some(g) => g.rows.push(row),
            None => out.push(ScheduleGroup {
                title,
                rows: vec![row],
            }),
        }
    }
    out
}

/// The one line on a schedule's card in a feed: when it runs, or when it ran.
pub fn schedule_line(s: &Schedule, now: Millis, zone: &Zone) -> String {
    match &s.last {
        Some((_, at)) if s.ran => format!("Ran {}", ago(*at, now)),
        _ if s.on => when::rule_label(s.rule, now, zone),
        _ => "Off".into(),
    }
}

pub const NO_SCHEDULES: &str = "Nothing yet. Try “every weekday at 7, make a tech digest”.";

/// The fields of the schedule form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleForm {
    pub schedule_id: Option<String>,
    pub text: String,
    /// 0 Once, 1 Every day, 2 Weekdays, 3 Weekly.
    pub how: u32,
    /// "2026-12-24", for Once.
    pub date: String,
    /// 0 is Sunday, for Weekly.
    pub day: u32,
    /// Minutes after midnight.
    pub minute: u32,
    pub channel_id: String,
}

/// What How often offers, in order.
pub const HOW_OFTEN: [&str; 4] = ["Once", "Every day", "Weekdays", "Weekly"];

impl ScheduleForm {
    /// A new one, for `text` in `channel_id`, at `rule` or on weekdays at nine.
    pub fn new(
        text: &str,
        channel_id: &str,
        rule: Option<Rule>,
        now: Millis,
        zone: &Zone,
    ) -> ScheduleForm {
        let rule = rule.unwrap_or(Rule::Weekdays { minute: 9 * 60 });
        let next = when::next_run(rule, now, zone);
        ScheduleForm {
            schedule_id: None,
            text: text.into(),
            how: match rule {
                Rule::Once { .. } => 0,
                Rule::Day { .. } => 1,
                Rule::Weekdays { .. } => 2,
                Rule::Week { .. } => 3,
            },
            date: zone.date(next),
            day: match rule {
                Rule::Week { day, .. } => day.into(),
                _ => zone.weekday(next).into(),
            },
            minute: zone.minute(next).into(),
            channel_id: channel_id.into(),
        }
    }

    pub fn edit(s: &Schedule, now: Millis, zone: &Zone) -> ScheduleForm {
        ScheduleForm {
            schedule_id: Some(s.id.clone()),
            ..ScheduleForm::new(&s.text, &s.channel_id, Some(s.rule), now, zone)
        }
    }

    /// The rule it says, or what is missing in plain words.
    pub fn rule(&self, now: Millis, zone: &Zone) -> Result<Rule, String> {
        if self.text.trim().is_empty() {
            return Err("Say what should run first.".into());
        }
        let minute = self.minute.min(24 * 60 - 1) as u16;
        Ok(match self.how {
            0 => {
                let at = zone
                    .moment(&self.date, minute)
                    .ok_or("Pick a day like 2026-12-24.")?;
                if at <= now {
                    return Err("That time has passed. Pick a later one.".into());
                }
                Rule::Once { at }
            }
            1 => Rule::Day { minute },
            2 => Rule::Weekdays { minute },
            _ => Rule::Week {
                day: (self.day % 7) as u8,
                minute,
            },
        })
    }
}

/// The times the clock button offers.
pub fn quick_times(now: Millis, zone: &Zone) -> Vec<(String, Rule)> {
    let today = zone.date(now);
    let tomorrow = zone.date(zone.midnight(now) + 30 * 60 * 60_000);
    let mut out = Vec::new();
    if zone.hour(now) < 18
        && let Some(at) = zone.moment(&today, 18 * 60)
    {
        out.push(("This evening, 6:00 PM".to_string(), Rule::Once { at }));
    }
    if let Some(at) = zone.moment(&tomorrow, 9 * 60) {
        out.push(("Tomorrow, 9:00 AM".into(), Rule::Once { at }));
    }
    out.push((
        "Weekdays, 9:00 AM".into(),
        Rule::Weekdays { minute: 9 * 60 },
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artefacts::tests::artefact;
    use crate::workspace::tests::{sample, task};
    use hoomate_protocol::{AskOption, Author, Change, FeedItem, Step};

    fn put(ws: &mut Workspace, t: Task) {
        ws.apply_unchecked(Change::Task { task: t });
    }

    fn done(id: &str, at: i64) -> Task {
        let mut t = task(id, "garden", TaskState::Done, at);
        t.closed = false;
        t.summary = "The plan is ready.".into();
        t
    }

    #[test]
    fn your_turn_has_decisions_first_then_stops() {
        let mut ws = sample();
        put(&mut ws, task("s", "garden", TaskState::Stopped, 1));
        let mut t = task("t4", "hoomate", TaskState::NeedsYou, 30);
        t.ask = Some(Ask {
            id: "a".into(),
            kind: AskKind::Input,
            question: "Which font?".into(),
            detail: String::new(),
            options: vec![AskOption {
                id: "o0".into(),
                label: "Inter".into(),
                style: OptionStyle::Primary,
            }],
        });
        put(&mut ws, t);
        let turns = turns(&ws, 90_000);
        let keys: Vec<&str> = turns.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["task:t2", "task:t4", "task:s"]);
        assert!(turns[1].choices[0].suggested && !turns[1].approval);
        assert_eq!(turns[1].question, "Which font?");
        assert_eq!(turns[2].question, "You stopped it.");
        assert_eq!(ws.needs_you(), 3, "the amber number counts the same things");
    }

    #[test]
    fn a_channel_agents_question_waits_too() {
        let mut ws = sample();
        let mut c = ws.channel("garden").unwrap().clone();
        c.ask = Some(Ask {
            id: "a".into(),
            kind: AskKind::Input,
            question: "Start a task?".into(),
            detail: String::new(),
            options: vec![],
        });
        ws.apply_unchecked(Change::Channel { channel: c });
        assert!(
            turns(&ws, 0)
                .iter()
                .any(|t| t.key == "channel:garden" && t.task_id.is_none())
        );
        // So does a chat's approval, and words typed meanwhile stay in the box.
        assert_eq!(ws.cant_write("garden", None, "Hi"), None);
        let mut chat = ws.channel("garden").unwrap().clone();
        (chat.id, chat.chat) = ("q1".into(), true);
        chat.ask.as_mut().unwrap().kind = AskKind::Approval;
        let before = ws.needs_you();
        ws.apply_unchecked(Change::Channel { channel: chat });
        assert_eq!(ws.needs_you(), before + 1);
        assert!(turns(&ws, 0).iter().any(|t| t.key == "channel:q1"));
        let why = ws.cant_write("q1", None, "Hi").unwrap();
        assert!(why.starts_with("This chat is waiting for your approval."));
        assert_eq!(ws.cant_write("q1", None, "/new"), None);
    }

    #[test]
    fn results_are_new_until_seen_and_show_their_artefact() {
        let mut ws = sample();
        put(&mut ws, done("d", 60_000));
        put(&mut ws, done("e", 50_000));
        for (id, at) in [("a1", 5), ("a2", 6)] {
            let mut a = artefact(id, "garden", &format!("{id}.md"), at);
            a.task_id = Some("d".into());
            ws.apply_unchecked(Change::Artefact { artefact: a });
        }
        let f = fresh(&ws, 120_000);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].artefact.as_ref().unwrap().name, "a2.md");
        assert_eq!(f[0].detail, "📁 garden, and 1 more");
        assert_eq!(f[1].artefact, None);
        assert_eq!(f[1].text, "The plan is ready.");
        assert!(has_fresh_artefacts(&ws));
        // Leaving a page marks what showed on it.
        use crate::ask::Opened;
        assert_eq!(fresh_on(&ws, &Opened::Channel("garden".into())).len(), 2);
        assert_eq!(fresh_on(&ws, &Opened::Task("e".into())), ["e"]);
        assert_eq!(fresh_on(&ws, &Opened::Artefact("a1".into())), ["d"]);
        assert!(fresh_on(&ws, &Opened::Channel("hoomate".into())).is_empty());
        let mut t = done("d", 60_000);
        t.seen = true;
        put(&mut ws, t);
        assert_eq!(fresh(&ws, 0).len(), 1);
        assert!(!has_fresh_artefacts(&ws));
    }

    #[test]
    fn a_task_in_line_says_what_it_waits_for() {
        let mut ws = sample();
        put(&mut ws, task("a", "garden", TaskState::Working, 1));
        let mut b = task("b", "garden", TaskState::Working, 2);
        b.queued = true;
        put(&mut ws, b.clone());
        assert_eq!(line(&ws, &b), "Waits for a free place");
        b.after = vec!["gone".into(), "a".into()];
        assert_eq!(line(&ws, &b), "Waits for “Task a”");
        put(&mut ws, task("a", "garden", TaskState::Stopped, 1));
        assert_eq!(line(&ws, &b), "Waits for “Task a”, which stopped");
        put(&mut ws, task("a", "garden", TaskState::Done, 1));
        assert_eq!(waits_for(&ws, &b), None);
    }

    #[test]
    fn work_reads_briefly() {
        let mut ws = sample();
        let mut t = task("t1", "garden", TaskState::Working, 10);
        t.steps = [("Read", true), ("Write", false)]
            .map(|(text, done)| Step {
                text: text.into(),
                done,
            })
            .to_vec();
        put(&mut ws, t);
        let mut q = task("q", "hoomate", TaskState::Working, 1);
        q.queued = true;
        put(&mut ws, q);
        let w = working(&ws, None, 0);
        assert_eq!(
            (w[0].step.as_str(), w[0].progress.short()),
            ("Write", "1/2".into())
        );
        assert_eq!((w[1].task_id.as_str(), w[1].in_line), ("q", true));
        assert_eq!(now_line(&ws), "1 agent is working, 1 in line.");
        assert_eq!(overall(&ws).part(), 0.5);
        // Home's lists say what waits and what works: the line above them doesn't repeat it.
        assert_eq!(home_line(&ws), "");
        let empty = Workspace::default();
        assert_eq!(now_line(&empty), "No agent is working.");
        assert_eq!(now_spoken(&empty), "No agent is working.");
        assert_eq!(home_line(&empty), "Ask for something below to begin.");
    }

    #[test]
    fn the_now_button_never_says_quiet_while_something_waits() {
        let mut ws = Workspace::default();
        assert!(!now_says_something(&ws));
        let garden = sample().channel("garden").cloned().unwrap();
        ws.apply_unchecked(Change::Channel { channel: garden });
        put(&mut ws, task("d", "garden", TaskState::Done, 1));
        assert!(!now_says_something(&ws));
        put(&mut ws, task("n", "garden", TaskState::NeedsYou, 1));
        assert_eq!(
            now_button(&ws, 0, &Zone::utc()),
            ("Waiting for you".into(), String::new())
        );
        assert_eq!(now_line(&ws), "");
        // A screen reader still hears what waits.
        assert_eq!(now_spoken(&ws), "1 waits for you.");
        put(&mut ws, task("w", "garden", TaskState::Working, 1));
        assert_eq!(now_spoken(&ws), "1 agent is working. 1 waits for you.");
        assert!(now_says_something(&ws));
    }

    #[test]
    fn an_answer_says_what_it_means_beside_it() {
        let ws = Workspace::default();
        let option = |id: &str, label: &str| AskOption {
            id: id.into(),
            label: label.into(),
            style: OptionStyle::Default,
        };
        let mut a = Ask {
            id: "a".into(),
            kind: AskKind::Input,
            question: "Which font?".into(),
            detail: "For the print.\nGaramond: easy to read\nFutura: bold".into(),
            options: vec![option("1", "Garamond"), option("2", "Futura")],
        };
        let means: Vec<String> = choices(&ws, &a).into_iter().map(|c| c.detail).collect();
        assert_eq!(means, ["easy to read", "bold"]);
        assert_eq!(detail(&a), "For the print.");
        // An approval's detail is its command, whatever it looks like.
        a.kind = AskKind::Approval;
        assert!(choices(&ws, &a).iter().all(|c| c.detail.is_empty()));
    }

    #[test]
    fn a_stops_reason_begins_with_a_capital() {
        let mut t = task("t", "garden", TaskState::Stopped, 1);
        for (why, said) in [
            ("you declined the change", "You declined the change."),
            ("hoomate restarted", "hoomate restarted."),
        ] {
            t.failure = Some(why.into());
            assert_eq!(stop_reason(&t), said);
        }
    }

    #[test]
    fn decisions_come_from_the_asks_the_person_settled() {
        let mut ws = sample();
        let m = |id: &str, at: i64, settled: &str| Message {
            id: id.into(),
            author: Author::Coordinator,
            text: "Task t2 needs you: Run the tests?".into(),
            at,
            task_id: Some("t2".into()),
            item: Some(FeedItem {
                kind: ItemKind::Ask,
                ask_id: None,
                documents: vec![],
                settled: Some(settled.into()),
            }),
            ..Default::default()
        };
        for m in [
            m("1", 1, "You approved for this task."),
            m("2", 2, "Moved on."),
            m("3", 3, "You chose Red."),
        ] {
            ws.apply_unchecked(Change::Message {
                place: Place::Channel("garden".into()),
                message: m,
            });
        }
        let d = decided(&ws, None, 10);
        let words: Vec<(&str, &str)> = d
            .iter()
            .map(|d| (d.answer.as_str(), d.question.as_str()))
            .collect();
        assert_eq!(
            words,
            [
                ("Chose Red", "Run the tests"),
                ("Approved for this task", "Run the tests")
            ]
        );
        assert_eq!(decided(&ws, Some("t2"), 10).len(), 2);
        assert!(decided(&ws, Some("t1"), 10).is_empty());
    }

    fn schedule(id: &str, rule: Rule, next: i64, on: bool) -> Schedule {
        Schedule {
            id: id.into(),
            channel_id: "garden".into(),
            title: id.into(),
            text: id.into(),
            rule,
            on,
            next,
            last: None,
            ran: false,
        }
    }

    #[test]
    fn schedules_list_by_the_day_they_run() {
        let zone = Zone::utc();
        let now = zone.moment("2026-12-23", 600).unwrap();
        let mut ws = sample();
        let rule = Rule::Weekdays { minute: 420 };
        let next = when::next_run(rule, now, &zone);
        for s in [
            schedule("off", rule, 0, false),
            schedule("digest", rule, next, true),
            schedule("soon", Rule::Once { at: now + 60_000 }, now + 60_000, true),
        ] {
            ws.apply_unchecked(Change::Schedule { schedule: s });
        }
        let g = schedule_groups(&ws, now, &zone);
        let titles: Vec<&str> = g.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(titles, ["Today", "Tomorrow", "Off"]);
        assert_eq!(g[1].rows[0].detail, "Weekdays, in 📁 garden");
        assert_eq!(g[1].rows[0].time, "7:00 AM");
        assert_eq!(
            now_button(&ws, now, &zone),
            (
                "1 agent working".to_string(),
                "Next: today, 10:01 AM".to_string()
            )
        );
        let mut ran = schedule("soon", Rule::Once { at: now }, now, false);
        ran.ran = true;
        ran.last = Some(("t1".into(), now));
        assert_eq!(schedule_line(&ran, now + 120_000, &zone), "Ran 2m ago");
        ws.apply_unchecked(Change::Schedule { schedule: ran });
        assert_eq!(schedules(&ws, None).len(), 2);
    }

    #[test]
    fn the_form_reads_back_the_rule() {
        let zone = Zone::utc();
        let now = zone.moment("2026-12-23", 600).unwrap();
        let rule = Rule::Week {
            day: 5,
            minute: 1020,
        };
        let mut f = ScheduleForm::new("Plan the week", "garden", Some(rule), now, &zone);
        assert_eq!((f.how, f.day, f.minute), (3, 5, 1020));
        assert_eq!(f.rule(now, &zone), Ok(rule));
        f.how = 0;
        f.date = "2026-12-22".into();
        assert!(f.rule(now, &zone).unwrap_err().contains("passed"));
        f.text = " ".into();
        assert!(f.rule(now, &zone).unwrap_err().contains("what should run"));
    }

    #[test]
    fn the_morning_line_counts_the_night() {
        let zone = Zone::utc();
        let now = zone.moment("2026-12-23", 8 * 60).unwrap();
        let mut ws = sample();
        put(&mut ws, done("d", now - 60 * 60_000));
        let say = |h| morning_line(&ws, h, now, &zone);
        assert_eq!(
            say(Some(7)).as_deref(),
            Some("Since last night, 1 task finished.")
        );
        assert_eq!(say(Some(9)), None);
        assert_eq!(say(None), None);
        assert_eq!(greeting(8), "Good morning");
        assert_eq!(greeting(23), "Good evening");
    }

    #[test]
    fn quick_times_skip_an_evening_that_passed() {
        let zone = Zone::utc();
        let morning = zone.moment("2026-12-23", 600).unwrap();
        assert_eq!(quick_times(morning, &zone).len(), 3);
        let late = zone.moment("2026-12-23", 1140).unwrap();
        assert_eq!(quick_times(late, &zone)[0].0, "Tomorrow, 9:00 AM");
    }
}

//! What a channel, a chat and a task show, worked out once for both apps.
//!
//! - [`lines`]: a channel's or chat's feed. A task has one card, where it was last spoken of, and
//!   the card changes in place: at work, a question, stopped, or its result with its artefacts.
//! - [`task_page`]: a task on its own: where it stands, what matters now, its artefacts, steps,
//!   decisions and messages.
//! - [`checklist`]: a task's steps with hoocode's glyphs (✓ ◉ ○ ⊗).

use std::collections::{HashMap, HashSet};

use hoomate_protocol::{
    Author, ContextKind, Document, ItemKind, Message, Millis, Note, Place, Pulse, Step, Task,
    TaskState,
};

use crate::artefacts::{self, ArtefactRow};
use crate::board::{self, Decision, Progress, StateMark, Turn};
use crate::document::file_name;
use crate::live::{self, Live};
use crate::when::{self, Zone};
use crate::words::count_of;
use crate::{Workspace, shown};

/// A time stands between two lines further apart than this.
const APART: Millis = 30 * 60_000;
/// How long the apps say that an answer is on its way.
const THINKING: Millis = 20 * 60_000;

/// A file the person sent with their words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentFile {
    pub path: String,
    pub name: String,
    pub picture: bool,
}

/// A task's card in a feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCard {
    pub task_id: String,
    /// Empty when the line above the card is the person's own words for the same task.
    pub title: String,
    pub mark: StateMark,
    /// The step it is on, or its result.
    pub line: String,
    pub progress: Progress,
    /// How its agent is, while it runs.
    pub live: Option<Live>,
    /// The question with its answers, or the stop with its actions.
    pub turn: Option<Turn>,
    pub artefacts: Vec<ArtefactRow>,
    pub pinned: bool,
}

/// One line of a feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineKind {
    /// "Today, 9:41 AM".
    Time {
        text: String,
    },
    You {
        text: String,
        /// "To: Pick a font", for words to a task or about an artefact.
        to: String,
        files: Vec<SentFile>,
    },
    Say {
        text: String,
        /// The person's message it answers: what the pin keeps. Empty: nothing to pin.
        question_id: String,
        pinned: bool,
        artefacts: Vec<ArtefactRow>,
        /// The channel agent's own question.
        turn: Option<Turn>,
    },
    /// The answer is on its way. `moving`: its agent does something right now, so the dots may
    /// move. `words`: what else there is to say, such as why nothing comes.
    Thinking {
        moving: bool,
        words: String,
    },
    Task {
        card: TaskCard,
    },
    Schedule {
        /// Empty once the schedule is gone.
        schedule_id: String,
        title: String,
        detail: String,
    },
    /// A chat can't do this; a channel can.
    Offer {
        text: String,
        /// The channel on the first button; empty once it was taken.
        channel_id: String,
        channel_name: String,
        settled: String,
    },
    /// The agent's memory changed here.
    Fresh {
        text: String,
        /// Where Go back returns to; empty when that is gone.
        checkpoint_id: String,
        /// It carries on from another chat: See opens the context.
        see: bool,
    },
    /// One quiet line. It opens its task when it has one.
    Quiet {
        text: String,
        task_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Stays the same while the line changes.
    pub id: String,
    pub kind: LineKind,
}

/// The words the host posts with a task's card. The card says it already.
fn only_card(text: &str) -> bool {
    text.is_empty()
        || text == "On it. Running this as a task."
        || text.starts_with("I passed that to the task: ")
}

/// The channel agent's words that only say that it starts a task ([`only_starts`]), in an answer that
/// did start one: the card under them says it.
fn announced(ws: &Workspace, list: &[&Message]) -> HashSet<String> {
    let mut out = HashSet::new();
    for turn in list.split(|m| m.author == Author::You) {
        let started = turn.iter().any(|m| {
            m.item.is_none() && m.task_id.as_deref().is_some_and(|t| ws.task(t).is_some())
        });
        if started {
            let said = turn.iter().filter(|m| {
                m.author == Author::Coordinator
                    && m.task_id.is_none()
                    && m.item.is_none()
                    && m.note.is_none()
                    && m.documents.is_empty()
                    && only_starts(&m.text)
            });
            out.extend(said.map(|m| m.id.clone()));
        }
    }
    out
}

/// "I've started a task to write the list. Its result will show here.", "Making your list now.", and
/// nothing else: every sentence says that work begins. Anything more is for the person to read.
fn only_starts(text: &str) -> bool {
    const MORE: [&str; 8] = [
        "n't", " not ", "fail", "because", " but ", "already", "however", " need",
    ];
    const BEGINS: [&str; 6] = [
        "start",
        "set up",
        "kicked off",
        "created",
        "opened",
        "handed",
    ];
    const MADE: [&str; 6] = [
        "being prepared",
        "being made",
        "being written",
        "being built",
        "being drawn",
        "being created",
    ];
    const DOING: [&str; 22] = [
        "making",
        "creating",
        "building",
        "writing",
        "drafting",
        "preparing",
        "putting",
        "comparing",
        "looking",
        "finding",
        "searching",
        "working",
        "starting",
        "setting",
        "drawing",
        "generating",
        "planning",
        "researching",
        "checking",
        "gathering",
        "collecting",
        "painting",
    ];
    const YES: [&str; 6] = ["on it", "sure", "ok", "okay", "got it", "will do"];
    let text = text.trim().to_lowercase().replace('*', "");
    // A figure is something to read.
    let figure = text.contains(|c: char| c.is_ascii_digit());
    if figure || text.contains(['?', '\n']) || text.chars().count() > 260 {
        return false;
    }
    let has = |s: &str, words: &[&str]| words.iter().any(|w| s.contains(w));
    // A dot inside a name ("packing.md") ends no sentence.
    for s in text.split(". ").flat_map(|s| s.split("! ")) {
        let s = s.trim().trim_end_matches(['.', '!']);
        if has(s, &MORE) {
            return false;
        }
        // "Planning a trip is cheaper in May" tells something: it has a verb of its own.
        let doing = DOING.contains(&s.split(' ').next().unwrap_or(""))
            && !has(
                s,
                &[" is ", " are ", " was ", " were ", " costs ", " takes "],
            );
        let coming = s.ends_with("coming up") || s.contains("your ") && s.contains("on its way");
        if doing || coming || has(s, &MADE) || s.contains("task") && has(s, &BEGINS) {
            continue;
        }
        if !(YES.contains(&s) || s.contains("result") && has(s, &["will", "when"])) {
            return false;
        }
    }
    !text.is_empty()
}

/// A channel's or chat's feed, oldest first.
pub fn lines(ws: &Workspace, channel_id: &str, now: Millis, zone: &Zone) -> Vec<Line> {
    let place = Place::Channel(channel_id.into());
    let all = ws.messages(&place);
    let chat = ws.is_chat(channel_id);
    let every = shown::every_step(ws);
    let mut list = shown::visible(all, every, false, false);
    if !every && !chat {
        let said = announced(ws, &list);
        list.retain(|m| !said.contains(&m.id));
    }
    // The last mention of each task carries its card.
    let mut last: HashMap<&str, &str> = HashMap::new();
    for m in list.iter().filter(|m| !m.step) {
        if let Some(t) = m.task_id.as_deref().filter(|t| ws.task(t).is_some()) {
            last.insert(t, &m.id);
        }
    }
    let mut out: Vec<Line> = Vec::new();
    let mut before = 0;
    let mut own_words = "";
    let mut question: Option<&Message> = None;
    for m in list {
        let start = out.len();
        let mut push = |tail: &str, kind: LineKind| {
            out.push(Line {
                id: format!("{}{tail}", m.id),
                kind,
            });
        };
        match (&m.note, m.author) {
            (Some(note), _) if !matches!(note, Note::About { .. }) => {
                if matches!(note, Note::Fresh { .. }) {
                    question = None;
                }
                push("", noted(ws, channel_id, m, note, now, zone));
            }
            (note, Author::You) => {
                let to = match note {
                    Some(Note::About { artefact_id }) => {
                        ws.artefact(artefact_id).map(|a| file_name(&a.path))
                    }
                    _ => m
                        .task_id
                        .as_deref()
                        .and_then(|t| ws.task(t))
                        .map(|t| t.title.clone()),
                };
                if m.task_id.is_none() {
                    question = Some(m);
                }
                push(
                    "",
                    LineKind::You {
                        text: m.text.clone(),
                        to: to.unwrap_or_default(),
                        files: sent(&m.attachments),
                    },
                );
            }
            (_, Author::Activity) => push(
                "",
                LineKind::Quiet {
                    text: shown::text(ws, m).into_owned(),
                    task_id: m.task_id.clone().unwrap_or_default(),
                },
            ),
            // A task's event: its card says it, wherever the card is.
            (_, _)
                if m.task_id.is_some()
                    && (m.item.is_some()
                        || only_card(&m.text)
                        || !every && only_starts(&m.text)) => {}
            (_, _) => {
                let turn = m
                    .item
                    .as_ref()
                    .filter(|i| i.settled.is_none())
                    .and_then(|i| i.ask_id.as_ref())
                    .and_then(|ask| {
                        board::channel_turn(ws, channel_id, now)
                            .filter(|t| t.ask_id.as_ref() == Some(ask))
                    });
                let text = match &m.item {
                    // Its card asks the same, with the buttons.
                    Some(_) if turn.is_some() => String::new(),
                    Some(_) => board::question_words(&m.text).to_string(),
                    // Code in a chat is part of the answer.
                    None if chat => m.text.clone(),
                    None => shown::text(ws, m).into_owned(),
                };
                let q = question.filter(|_| m.item.is_none());
                push(
                    "",
                    LineKind::Say {
                        text,
                        question_id: q.map(|q| q.id.clone()).unwrap_or_default(),
                        pinned: q.is_some_and(|q| pinned(ws, channel_id, &q.id)),
                        artefacts: rows_of(ws, channel_id, &m.documents, now),
                        turn,
                    },
                );
                if let Some(how) = m.item.as_ref().and_then(|i| i.settled.clone()) {
                    push(
                        ":settled",
                        LineKind::Quiet {
                            text: how,
                            task_id: String::new(),
                        },
                    );
                }
            }
        }
        if let Some(t) = m.task_id.as_deref()
            && last.get(t) == Some(&m.id.as_str())
            && let Some(t) = ws.task(t)
        {
            let own = own_words == first_words(ws, t) || (m.author == Author::You);
            let mut card = card_line(ws, t, now, own);
            card.id = format!("task:{}", t.id);
            out.push(card);
        }
        own_words = if m.author == Author::You { &m.text } else { "" };
        if out.len() > start && m.at > 0 {
            if before == 0 || m.at - before > APART {
                out.insert(
                    start,
                    Line {
                        id: format!("{}:time", m.id),
                        kind: LineKind::Time {
                            text: when::moment_label(m.at, now, zone),
                        },
                    },
                );
            }
            before = m.at;
        }
    }
    let waiting = all
        .last()
        .is_some_and(|m| m.author == Author::You && m.task_id.is_none() && now - m.at < THINKING);
    if waiting {
        out.push(Line {
            id: "thinking".into(),
            kind: thinking(ws, channel_id, now),
        });
    }
    out
}

/// The dots under a question that waits for its answer.
fn thinking(ws: &Workspace, channel_id: &str, now: Millis) -> LineKind {
    let work = ws.channel(channel_id).and_then(|c| c.work.as_ref());
    let words = match work {
        _ if ws.away.is_some() => "Your laptop can't be reached right now.".to_string(),
        Some(w) if w.pulse == Pulse::Quiet => {
            format!("Nothing new for {}", live::span(now - w.heard))
        }
        Some(w) if w.pulse == Pulse::Stuck => w.why.clone(),
        _ => String::new(),
    };
    LineKind::Thinking {
        moving: words.is_empty(),
        words,
    }
}

fn noted(
    ws: &Workspace,
    channel_id: &str,
    m: &Message,
    note: &Note,
    now: Millis,
    zone: &Zone,
) -> LineKind {
    let c = ws.channel(channel_id);
    match note {
        Note::Fresh {
            checkpoint_id,
            back,
            kept,
        } => {
            let kept = *kept as usize;
            LineKind::Fresh {
                text: match (back, kept) {
                    (Some(name), n) => format!(
                        "Back at “{name}”. {} remembered from above.",
                        if n == 1 {
                            "1 thing is".to_string()
                        } else {
                            format!("{n} things are")
                        }
                    ),
                    (None, 0) => "Started fresh. Nothing above is remembered.".into(),
                    (None, n) => format!(
                        "Started fresh. {} stayed.",
                        count_of(n, "pinned thing", "pinned things")
                    ),
                },
                checkpoint_id: checkpoint_id
                    .clone()
                    .filter(|id| {
                        c.is_some_and(|c| c.context.checkpoints.iter().any(|p| p.id == *id))
                    })
                    .unwrap_or_default(),
                see: false,
            }
        }
        Note::Carry { from, name, count } => LineKind::Fresh {
            text: format!(
                "Carries on from {}, at “{name}”. {} came along.",
                ws.channel(from)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "another chat".into()),
                count_of(*count as usize, "thing", "things")
            ),
            checkpoint_id: String::new(),
            see: true,
        },
        Note::Schedule { schedule_id } => match ws.schedule(schedule_id) {
            Some(s) => LineKind::Schedule {
                schedule_id: s.id.clone(),
                title: s.title.clone(),
                detail: board::schedule_line(s, now, zone),
            },
            None => LineKind::Quiet {
                text: "Schedule removed".into(),
                task_id: String::new(),
            },
        },
        Note::Offer {
            channel_id,
            settled,
            ..
        } => {
            let to = ws.channel(channel_id).filter(|_| settled.is_none());
            LineKind::Offer {
                text: m.text.clone(),
                channel_id: to.map(|c| c.id.clone()).unwrap_or_default(),
                channel_name: to.map(|c| c.name.clone()).unwrap_or_default(),
                settled: settled.clone().unwrap_or_default(),
            }
        }
        Note::About { .. } => LineKind::Quiet {
            text: m.text.clone(),
            task_id: String::new(),
        },
    }
}

fn pinned(ws: &Workspace, channel_id: &str, id: &str) -> bool {
    ws.channel(channel_id)
        .and_then(|c| c.context.find(id))
        .is_some_and(|i| i.pinned)
}

/// The words that started a task.
fn first_words<'a>(ws: &'a Workspace, t: &Task) -> &'a str {
    ws.messages(&Place::Task(t.id.clone()))
        .iter()
        .find(|m| m.author != Author::Activity)
        .map(|m| m.text.as_str())
        .filter(|t| !t.is_empty())
        .unwrap_or("\0")
}

fn sent(paths: &[String]) -> Vec<SentFile> {
    paths
        .iter()
        .map(|p| SentFile {
            path: p.clone(),
            name: crate::attach::shown_name(p).to_string(),
            picture: artefacts::FileKind::of(p) == artefacts::FileKind::Picture,
        })
        .collect()
}

fn rows_of(ws: &Workspace, channel_id: &str, docs: &[Document], now: Millis) -> Vec<ArtefactRow> {
    docs.iter()
        .filter_map(|d| artefacts::of_document(ws, channel_id, d))
        .filter(|a| a.removed_at.is_none())
        .map(|a| artefacts::row(ws, a, now, false))
        .collect()
}

/// A task's card on its own. `own`: the line above says what the task is.
pub fn card(ws: &Workspace, t: &Task, now: Millis, own: bool) -> TaskCard {
    TaskCard {
        task_id: t.id.clone(),
        title: if own { String::new() } else { t.title.clone() },
        mark: board::mark(t),
        line: board::line_now(ws, t, now),
        progress: Progress::of(t),
        live: live::live(ws, t, now),
        turn: board::turn(ws, t, now),
        artefacts: artefacts::of_task(ws, &t.id)
            .into_iter()
            .map(|a| artefacts::row(ws, a, now, false))
            .collect(),
        pinned: pinned(ws, &t.channel_id, &t.id),
    }
}

fn card_line(ws: &Workspace, t: &Task, now: Millis, own: bool) -> Line {
    let id = String::new();
    if t.closed && t.state == TaskState::Stopped {
        return Line {
            id,
            kind: LineKind::Quiet {
                text: format!("Dropped: {}", t.title),
                task_id: t.id.clone(),
            },
        };
    }
    Line {
        id,
        kind: LineKind::Task {
            card: card(ws, t, now, own),
        },
    }
}

/// What an empty feed says.
pub fn empty(chat: bool) -> &'static str {
    if chat {
        "Ask anything."
    } else {
        "Ask something, or give it some work."
    }
}

// ---- a task on its own --------------------------------------------------------------------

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepRow {
    pub mark: Mark,
    pub text: String,
}

/// A task's steps with their marks. The first step not done is ◉ while the task works, ⊗ once it
/// stopped, and ○ while it waits on you or in line.
pub fn checklist(t: &Task) -> Vec<StepRow> {
    let current = t.steps.iter().position(|s| !s.done);
    t.steps
        .iter()
        .enumerate()
        .map(|(i, s)| StepRow {
            mark: match t.state {
                _ if s.done => Mark::Done,
                TaskState::Working if Some(i) == current && !t.queued => Mark::Doing,
                TaskState::Stopped if Some(i) == current => Mark::Stopped,
                _ => Mark::ToDo,
            },
            text: s.text.clone(),
        })
        .collect()
}

fn plain(steps: &[Step]) -> Vec<StepRow> {
    steps
        .iter()
        .map(|s| StepRow {
            mark: if s.done { Mark::Done } else { Mark::ToDo },
            text: s.text.clone(),
        })
        .collect()
}

/// The most lines behind Show activity.
const ACTIVITY: usize = 12;

/// A task as its page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskPage {
    pub task_id: String,
    pub channel_id: String,
    pub title: String,
    /// "🌱 Garden".
    pub channel: String,
    pub mark: StateMark,
    /// "Working", "Done 5m ago", "Dropped".
    pub word: String,
    /// Its schedule, when one started it: the id and "weekdays, 7:00 AM".
    pub schedule_id: String,
    pub schedule: String,
    /// The question or the stop, while it waits.
    pub turn: Option<Turn>,
    /// It was put away while stopped: Pick it up again.
    pub dropped: bool,
    /// The step it is on, or its whole result.
    pub line: String,
    pub progress: Progress,
    /// How its agent is, while it runs. Its words are empty when `line` says them.
    pub live: Option<Live>,
    pub artefacts: Vec<ArtefactRow>,
    /// What the worker did last since the person spoke ("Ran the tests"), oldest first. Empty when
    /// there is nothing to tell: then no Show activity either.
    pub activity: Vec<String>,
    pub steps: Vec<StepRow>,
    /// Plans of the turns before, oldest first.
    pub earlier: Vec<Vec<StepRow>>,
    pub decisions: Vec<Decision>,
    pub messages: Vec<Line>,
    pub pinned: bool,
    /// The line that opens its session in hoocode; empty until it has one.
    pub session: String,
    /// What the box says.
    pub hint: String,
}

pub fn task_page(ws: &Workspace, task_id: &str, now: Millis, zone: &Zone) -> Option<TaskPage> {
    let t = ws.task(task_id)?;
    let mut live = live::live(ws, t, now);
    let mut line = match last_words(ws, t) {
        Some(m) => shown::text(ws, m).into_owned(),
        None => board::line(ws, t),
    };
    if t.steps.is_empty()
        && let Some(l) = live.as_mut().filter(|l| l.alive == live::Alive::Working)
    {
        // Without a plan the step it does is all there is to say, and it is said once.
        line = std::mem::take(&mut l.words);
    }
    let schedule = t.schedule_id.as_deref().and_then(|s| ws.schedule(s));
    let place = Place::Task(t.id.clone());
    let list = ws.messages(&place);
    let since = list
        .iter()
        .rposition(|m| matches!(m.author, Author::You | Author::Coordinator))
        .map_or(0, |i| i + 1);
    let artefacts: Vec<ArtefactRow> = artefacts::of_task(ws, &t.id)
        .into_iter()
        .map(|a| artefacts::row(ws, a, now, false))
        .collect();
    Some(TaskPage {
        task_id: t.id.clone(),
        channel_id: t.channel_id.clone(),
        title: t.title.clone(),
        channel: ws
            .channel(&t.channel_id)
            .map(crate::words::channel_name)
            .unwrap_or_default(),
        mark: board::mark(t),
        word: match t.state {
            TaskState::Stopped if t.closed => "Dropped".into(),
            TaskState::Working if t.queued => "In line".into(),
            TaskState::Working if let Some(l) = &live => l.word.clone(),
            TaskState::Done => format!("Done {}", artefacts::ago(t.updated_at, now)),
            s => s.label().into(),
        },
        schedule_id: schedule.map(|s| s.id.clone()).unwrap_or_default(),
        schedule: schedule
            .map(|s| when::rule_label(s.rule, now, zone))
            .unwrap_or_default(),
        turn: board::turn(ws, t, now),
        dropped: t.closed && t.state == TaskState::Stopped,
        line,
        progress: Progress::of(t),
        live,
        artefacts,
        activity: shown::activity(shown::steps(&list[since..]), ACTIVITY)
            .into_iter()
            .map(|(words, _)| words)
            .collect(),
        steps: checklist(t),
        earlier: t.past_plans.iter().map(|p| plain(p)).collect(),
        decisions: board::decided(ws, Some(&t.id), now),
        messages: talk(ws, t, now, zone),
        pinned: pinned(ws, &t.channel_id, &t.id),
        session: t
            .session
            .as_ref()
            .map(|s| s.open_command())
            .unwrap_or_default(),
        hint: match (&t.ask, t.state) {
            (Some(a), _) if a.kind == hoomate_protocol::AskKind::Input => {
                "Answer in your own words"
            }
            (_, TaskState::Done) => "Ask about it, or for a change",
            _ => "Message this task",
        }
        .into(),
    })
}

/// A done task's last words: what came out, whole. The channel's card has only their start.
fn last_words<'a>(ws: &'a Workspace, t: &Task) -> Option<&'a Message> {
    if t.state != TaskState::Done {
        return None;
    }
    let list = ws.messages(&Place::Task(t.id.clone()));
    shown::visible(list, shown::every_step(ws), true, false)
        .into_iter()
        .rev()
        .find(|m| m.author != Author::Activity)
        .filter(|m| m.author == Author::Worker)
}

/// The line of an approval or a question that was answered.
fn is_an_answer(text: &str) -> bool {
    ["You approved", "You declined", "You chose", "You answered"]
        .iter()
        .any(|a| text.starts_with(a))
}

/// A task's messages. Its newest result shows above them, so it is not said twice.
fn talk(ws: &Workspace, t: &Task, now: Millis, zone: &Zone) -> Vec<Line> {
    let place = Place::Task(t.id.clone());
    let every = shown::every_step(ws);
    let all = ws.messages(&place);
    let mut list = shown::visible(all, every, true, shown::working(ws, &place));
    if !every {
        // What the channel's agent told the worker at the start: the title says it to the person.
        // And the answers they gave, which stand under Decisions.
        let brief = all
            .iter()
            .find(|m| m.author != Author::Activity)
            .filter(|m| m.author == Author::Coordinator)
            .map(|m| m.id.as_str());
        list.retain(|m| {
            Some(m.id.as_str()) != brief && !(m.author == Author::Activity && is_an_answer(&m.text))
        });
    }
    let result = last_words(ws, t).map(|m| m.id.clone());
    let mut out = Vec::new();
    let mut before = 0;
    for m in list {
        if result.as_ref() == Some(&m.id) {
            continue;
        }
        if before == 0 || m.at - before > APART {
            out.push(Line {
                id: format!("{}:time", m.id),
                kind: LineKind::Time {
                    text: when::moment_label(m.at, now, zone),
                },
            });
        }
        before = m.at;
        out.push(Line {
            id: m.id.clone(),
            kind: match m.author {
                Author::You => LineKind::You {
                    text: m.text.clone(),
                    to: String::new(),
                    files: sent(&m.attachments),
                },
                Author::Activity => LineKind::Quiet {
                    text: shown::text(ws, m).into_owned(),
                    task_id: String::new(),
                },
                Author::Coordinator | Author::Worker => LineKind::Say {
                    text: shown::text(ws, m).into_owned(),
                    question_id: String::new(),
                    pinned: false,
                    artefacts: Vec::new(),
                    turn: None,
                },
            },
        });
    }
    out
}

/// The words said about an artefact under it: from the newest time the person asked, at most
/// four lines. Empty when nobody asked.
pub fn artefact_talk(ws: &Workspace, artefact_id: &str) -> Vec<Line> {
    let Some(a) = ws.artefact(artefact_id) else {
        return Vec::new();
    };
    let places = a
        .task_id
        .iter()
        .map(|t| Place::Task(t.clone()))
        .chain([Place::Channel(a.channel_id.clone())]);
    let about =
        |m: &Message| matches!(&m.note, Some(Note::About { artefact_id: x }) if x == artefact_id);
    for place in places {
        let list = ws.messages(&place);
        let Some(at) = list.iter().rposition(about) else {
            continue;
        };
        let in_task = matches!(place, Place::Task(_));
        let working = shown::working(ws, &place);
        let end = list[at + 1..]
            .iter()
            .position(|m| m.author == Author::You)
            .map_or(list.len(), |i| at + 1 + i);
        let mut out: Vec<Line> = shown::visible(&list[at..end], false, in_task, working)
            .into_iter()
            .filter(|m| m.author != Author::Activity && !m.text.is_empty() && m.item.is_none())
            .map(|m| Line {
                id: m.id.clone(),
                kind: if m.author == Author::You {
                    LineKind::You {
                        text: m.text.clone(),
                        to: String::new(),
                        files: Vec::new(),
                    }
                } else {
                    LineKind::Say {
                        text: shown::text(ws, m).into_owned(),
                        question_id: String::new(),
                        pinned: false,
                        artefacts: Vec::new(),
                        turn: None,
                    }
                },
            })
            .collect();
        if out.len() == 1 && end == list.len() {
            out.push(Line {
                id: "thinking".into(),
                kind: LineKind::Thinking {
                    moving: ws.away.is_none(),
                    words: String::new(),
                },
            });
        }
        let over = out.len().saturating_sub(4);
        out.drain(..over);
        return out;
    }
    Vec::new()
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

/// A done task's words: its newest result as the person sees it ([`shown::text`]), else its
/// summary.
pub fn result_words(ws: &Workspace, t: &Task) -> String {
    task_result(ws, t)
        .map(|(m, _)| shown::text(ws, m).into_owned())
        .unwrap_or_else(|| t.summary.clone())
}

/// What a pin on a line keeps: the kind and the id in the context.
pub fn pin_target(line: &Line) -> Option<(ContextKind, String)> {
    match &line.kind {
        LineKind::Say { question_id, .. } if !question_id.is_empty() => {
            Some((ContextKind::Talk, question_id.clone()))
        }
        LineKind::Task { card } => Some((ContextKind::Task, card.task_id.clone())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::{sample, task};
    use hoomate_protocol::{Change, FeedItem};

    const MIN: Millis = 60_000;

    fn say(ws: &mut Workspace, m: Message) {
        ws.apply_unchecked(Change::Message {
            place: Place::Channel("garden".into()),
            message: m,
        });
    }

    fn msg(id: &str, author: Author, text: &str, task: Option<&str>, at: Millis) -> Message {
        Message {
            id: id.into(),
            author,
            text: text.into(),
            task_id: task.map(Into::into),
            at,
            ..Default::default()
        }
    }

    fn event(id: &str, kind: ItemKind, text: &str, task: &str, at: Millis) -> Message {
        Message {
            item: Some(FeedItem {
                kind,
                ask_id: None,
                documents: vec![],
                settled: None,
            }),
            ..msg(id, Author::Coordinator, text, Some(task), at)
        }
    }

    fn draw(ws: &Workspace, now: Millis) -> Vec<String> {
        lines(ws, "garden", now, &Zone::utc())
            .into_iter()
            .map(|l| match l.kind {
                LineKind::Time { text } => format!("-- {text}"),
                LineKind::You { text, to, .. } if to.is_empty() => format!("you: {text}"),
                LineKind::You { text, to, .. } => format!("you to {to}: {text}"),
                LineKind::Say { text, .. } => format!("agent: {text}"),
                LineKind::Thinking { words, .. } => format!("…{words}"),
                LineKind::Task { card } => {
                    format!("[{:?}] {} | {}", card.mark, card.title, card.line)
                }
                LineKind::Schedule { title, detail, .. } => format!("schedule {title}: {detail}"),
                LineKind::Offer { text, .. } => format!("offer: {text}"),
                LineKind::Fresh { text, .. } => format!("== {text}"),
                LineKind::Quiet { text, .. } => format!("· {text}"),
            })
            .collect()
    }

    #[test]
    fn a_task_has_one_card_where_it_was_last_spoken_of() {
        let mut ws = sample();
        let t0 = 1_000 * MIN;
        ws.apply_unchecked(Change::Task {
            task: task("n", "garden", TaskState::Working, t0),
        });
        ws.apply_unchecked(Change::Message {
            place: Place::Task("n".into()),
            message: msg("w", Author::You, "Plan the beds", None, t0),
        });
        say(&mut ws, msg("a", Author::You, "Plan the beds", None, t0));
        say(
            &mut ws,
            msg(
                "b",
                Author::Coordinator,
                "On it. Running this as a task.",
                Some("n"),
                t0,
            ),
        );
        let feed = draw(&ws, t0);
        assert_eq!(feed[1], "you: Plan the beds");
        assert_eq!(feed[2], "[Working]  | Starting", "the words above name it");
        // Other talk, then its result an hour later: the card moves there and is named.
        say(
            &mut ws,
            msg("c", Author::You, "Is it cold?", None, t0 + MIN),
        );
        say(
            &mut ws,
            msg("d", Author::Coordinator, "Not today.", None, t0 + MIN),
        );
        say(
            &mut ws,
            event("e", ItemKind::Result, "Six beds.", "n", t0 + 61 * MIN),
        );
        ws.apply_unchecked(Change::Task {
            task: Task {
                closed: false,
                ..task("n", "garden", TaskState::Done, t0 + 61 * MIN)
            },
        });
        let feed = draw(&ws, t0 + 62 * MIN);
        assert_eq!(feed.len(), 6, "{feed:?}");
        assert_eq!(feed[2], "you: Is it cold?");
        assert_eq!(feed[3], "agent: Not today.");
        assert!(feed[4].starts_with("-- "));
        assert_eq!(feed[5], "[New] Task n | Six beds.");
    }

    #[test]
    fn an_answer_pins_its_question_and_waits_show() {
        let mut ws = sample();
        let t0 = 1_000 * MIN;
        say(&mut ws, msg("q", Author::You, "How deep?", None, t0));
        assert_eq!(draw(&ws, t0).last().unwrap(), "…");
        assert_ne!(
            draw(&ws, t0 + 60 * MIN).last().unwrap(),
            "…",
            "not for ever"
        );
        say(&mut ws, msg("r", Author::Coordinator, "Ten cm.", None, t0));
        let feed = lines(&ws, "garden", t0, &Zone::utc());
        let last = feed.last().unwrap();
        assert_eq!(pin_target(last), Some((ContextKind::Talk, "q".into())));
        // Nothing above a fresh start can be the question of what comes after.
        say(
            &mut ws,
            Message {
                note: Some(Note::Fresh {
                    checkpoint_id: Some("gone".into()),
                    back: None,
                    kept: 1,
                }),
                ..msg("f", Author::Activity, "Started fresh.", None, t0)
            },
        );
        say(&mut ws, msg("h", Author::Coordinator, "Hello.", None, t0));
        let feed = lines(&ws, "garden", t0, &Zone::utc());
        let n = feed.len();
        assert_eq!(
            feed[n - 2].kind,
            LineKind::Fresh {
                text: "Started fresh. 1 pinned thing stayed.".into(),
                checkpoint_id: String::new(),
                see: false
            }
        );
        assert_eq!(pin_target(&feed[n - 1]), None);
    }

    #[test]
    fn a_reply_names_its_task_and_carries_the_card() {
        let mut ws = sample();
        say(
            &mut ws,
            msg("a", Author::You, "Make it red", Some("t1"), 5 * MIN),
        );
        let feed = draw(&ws, 5 * MIN);
        let at = feed
            .iter()
            .position(|l| l == "you to Task t1: Make it red")
            .unwrap();
        assert!(feed[at + 1].starts_with("[Working]"), "{feed:?}");
    }

    #[test]
    fn the_steps_are_marked_by_where_the_task_stands() {
        let step = |text: &str, done| Step {
            text: text.into(),
            done,
        };
        let mut t = task("x", "garden", TaskState::Working, 1);
        t.steps = vec![step("a", true), step("b", false), step("c", false)];
        let marks = |t: &Task| -> String { checklist(t).iter().map(|s| s.mark.glyph()).collect() };
        assert_eq!(marks(&t), "✓◉○");
        t.queued = true;
        assert_eq!(marks(&t), "✓○○");
        t.queued = false;
        t.state = TaskState::Stopped;
        assert_eq!(marks(&t), "✓⊗○");
    }

    #[test]
    fn a_done_task_says_its_result_once() {
        let mut ws = sample();
        ws.apply_unchecked(Change::Task {
            task: task("n", "garden", TaskState::Done, MIN),
        });
        for m in [
            msg("1", Author::You, "Plan it", None, MIN),
            msg(
                "2",
                Author::Worker,
                "Six beds.\n\nThe first is for herbs.",
                None,
                MIN,
            ),
        ] {
            ws.apply_unchecked(Change::Message {
                place: Place::Task("n".into()),
                message: m,
            });
        }
        say(
            &mut ws,
            event("e", ItemKind::Result, "Six beds. …", "n", MIN),
        );
        // The card has the start of the answer, and the task's page all of it.
        let p = task_page(&ws, "n", 6 * MIN, &Zone::utc()).unwrap();
        assert_eq!(
            (p.word.as_str(), p.line.as_str()),
            ("Done 5m ago", "Six beds.\n\nThe first is for herbs.")
        );
        assert_eq!(p.hint, "Ask about it, or for a change");
        let said: Vec<&str> = p.messages.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(said, ["1:time", "1"]);
    }

    #[test]
    fn the_card_says_that_a_task_started() {
        for said in [
            "I've started a task to write packing.md. Its result will show here.",
            "On it. I've started a task for that.",
            "On it.",
            // Muse Ember's own, from a live run.
            "Making your one-page hills packing list as a document.",
            "Done — your list is being prepared as a document.",
            "**Comparing your three bikes** — city, gravel, and e-bike side by side in one table.",
            "A small owl on a branch at night, coming up.",
            "Your owl picture is on its way — a little owl on a branch under a night sky.",
        ] {
            assert!(only_starts(said), "{said}");
        }
        for said in [
            "You have three tasks running.\nThe oldest is the font one.",
            "I've started a task. Do you want it in French?",
            "The font task is still running.",
            "I couldn't start the task.",
            "I've started a task. The result of the last one was 42.",
            "I've started a task for the list. Rain is likely, so pack a coat.",
            "It rains on Monday.",
            "Nothing is planned for Monday.",
            "Spring planting starts in March.",
            "A storm is on its way.",
            "Your bus is being replaced by a train.",
            "Planning a trip is cheaper in May.",
            "Comparing them, the blue one costs $40.",
            "Making it now. It rains on Monday, so pack a coat.",
            "Starting on it, but the folder is empty.",
        ] {
            assert!(!only_starts(said), "{said}");
        }
        let mut ws = sample();
        ws.apply_unchecked(Change::Task {
            task: task("t", "garden", TaskState::Working, MIN),
        });
        let c = Author::Coordinator;
        say(&mut ws, msg("1", Author::You, "Write a list", None, MIN));
        say(
            &mut ws,
            msg("2", c, "I've started a task for that.", None, MIN),
        );
        // Nothing started in this answer: the words stay, or the person would see none.
        assert_eq!(draw(&ws, MIN).len(), 3);
        say(
            &mut ws,
            msg(
                "3",
                c,
                "I've started a task. Its result will show here.",
                Some("t"),
                MIN,
            ),
        );
        let drawn = draw(&ws, MIN).join("\n");
        assert!(!drawn.contains("started a task"), "{drawn}");
    }

    #[test]
    fn a_task_page_leaves_out_its_brief_and_the_answers_given() {
        let mut ws = sample();
        ws.apply_unchecked(Change::Task {
            task: task("t", "garden", TaskState::Working, MIN),
        });
        let c = Author::Coordinator;
        for m in [
            msg("1", c, "Write packing.md with ten items.", None, MIN),
            msg("2", Author::Activity, "You approved this.", None, MIN),
            msg("3", Author::You, "Add socks", None, MIN),
        ] {
            ws.apply_unchecked(Change::Message {
                place: Place::Task("t".into()),
                message: m,
            });
        }
        let p = task_page(&ws, "t", 2 * MIN, &Zone::utc()).unwrap();
        let said: Vec<&str> = p.messages.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(said, ["3:time", "3"]);
    }

    #[test]
    fn a_question_of_the_channels_agent_is_asked_once() {
        let mut ws = sample();
        let mut c = ws.channel("garden").cloned().unwrap();
        c.ask = Some(hoomate_protocol::Ask {
            id: "a".into(),
            kind: hoomate_protocol::AskKind::Input,
            question: "Which bed?".into(),
            detail: String::new(),
            options: vec![],
        });
        ws.apply_unchecked(Change::Channel { channel: c });
        let mut m = msg("1", Author::Coordinator, "Which bed?", None, MIN);
        m.item = Some(FeedItem {
            kind: ItemKind::Ask,
            ask_id: Some("a".into()),
            documents: vec![],
            settled: None,
        });
        say(&mut ws, m);
        let all = lines(&ws, "garden", MIN, &Zone::utc());
        let LineKind::Say { text, turn, .. } = &all[1].kind else {
            panic!("{all:?}");
        };
        // The card under the line has the words.
        assert_eq!(text, "");
        assert_eq!(turn.as_ref().unwrap().question, "Which bed?");
    }
}

//! How a running task's agent is, in words and times. The host decides (`Task::work`); this only
//! says it, the same on both apps, and adds the one thing an app knows better: that it can't
//! reach the laptop, so it can't know.

use hoomate_protocol::{Millis, Pulse, Task, TaskState, Work};

use crate::Workspace;
use crate::board::{self, Progress};

/// What an app draws for a running task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alive {
    /// It does something: the only one that moves on the screen.
    Working,
    /// It runs and says nothing.
    Quiet,
    /// It may be stuck.
    Stuck,
    /// The laptop can't be reached, so nobody knows.
    Away,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Live {
    pub alive: Alive,
    /// "Working", "Quiet", "May be stuck", "Not connected".
    pub word: String,
    /// What it does, or why it says nothing: one sentence, no full stop when it is a step.
    pub words: String,
    /// "8 min so far, usually about 12 min". Empty when that is not known, or it just started.
    pub time: String,
    /// Check and Retry help here.
    pub ask: bool,
}

/// A step shorter than this needs no time beside it.
const SHORT: Millis = 60_000;

/// `None` for a task whose agent doesn't run now.
pub fn live(ws: &Workspace, t: &Task, now: Millis) -> Option<Live> {
    if t.state != TaskState::Working || t.queued {
        return None;
    }
    let none = Work::default();
    let w = t.work.as_ref().unwrap_or(&none);
    // Two clocks: a phone's may be behind the laptop's.
    let doing = match w.doing.as_str() {
        "" if t.session.is_none() => "Starting",
        "" => "Thinking",
        d => d,
    };
    if let Some(seen) = ws.away {
        return Some(Live {
            alive: Alive::Away,
            word: "Not connected".into(),
            words: match crate::time::ago(seen, now).as_str() {
                "now" => format!("Just now: {}", lower(doing)),
                ago => format!("{ago} ago: {}", lower(doing)),
            },
            time: String::new(),
            ask: false,
        });
    }
    let on_it = now - w.since;
    let silent = now - w.heard;
    // A step that took nearly all of the time so far: the time beside it says it.
    let all_of_it = w.began > 0 && w.since - w.began < 2 * SHORT;
    let step = if w.since > 0 && on_it >= SHORT && !all_of_it {
        format!("{doing} for {}", span(on_it))
    } else {
        doing.to_string()
    };
    let (alive, word, words) = match w.pulse {
        Pulse::Working => (Alive::Working, "Working", step),
        Pulse::Quiet => (
            Alive::Quiet,
            "Quiet",
            format!(
                "{step}. Nothing new for {}{}",
                span(silent),
                // hoocode was asked since the last news.
                if w.checked > w.heard {
                    ", but it still runs"
                } else {
                    ""
                }
            ),
        ),
        Pulse::Stuck => (Alive::Stuck, "May be stuck", w.why.clone()),
    };
    Some(Live {
        alive,
        word: word.into(),
        words,
        time: time(ws, t, w, now),
        ask: alive != Alive::Working,
    })
}

/// How long it runs, and about how long it takes.
fn time(ws: &Workspace, t: &Task, w: &Work, now: Millis) -> String {
    if w.began == 0 {
        return String::new();
    }
    let so_far = now - w.began;
    if so_far < SHORT {
        return String::new();
    }
    let mut words = format!("{} so far", span(so_far));
    if let Some(usual) = usual(ws, t) {
        words.push_str(&format!(", usually about {}", span(usual)));
    } else if w.pulse == Pulse::Working
        && let Some(left) = left(Progress::of(t), so_far)
    {
        words.push_str(&format!(", about {} to go", span(left)));
    }
    words
}

/// How long the earlier runs of its schedule took: the middle one of the last five.
fn usual(ws: &Workspace, t: &Task) -> Option<Millis> {
    let id = t.schedule_id.as_deref()?;
    let mut runs: Vec<(Millis, Millis)> = ws
        .tasks()
        .iter()
        .filter(|o| o.id != t.id && o.schedule_id.as_deref() == Some(id))
        .filter_map(|o| Some((o.created_at, o.took?)))
        .collect();
    runs.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let mut took: Vec<Millis> = runs.into_iter().take(5).map(|(_, took)| took).collect();
    took.sort_unstable();
    (took.len() >= 2).then(|| took[took.len() / 2])
}

/// The rest at the pace of the steps so far. Two steps are too few to go by.
fn left(p: Progress, so_far: Millis) -> Option<Millis> {
    let to_do = i64::from(p.total) - i64::from(p.done);
    if p.done < 2 || to_do <= 0 || so_far < SHORT {
        return None;
    }
    let left = so_far / i64::from(p.done) * to_do;
    // An estimate: nobody wants "23 min".
    let round = if left > 10 * 60_000 { 5 } else { 1 } * 60_000;
    Some(((left + round / 2) / round * round).max(60_000))
}

/// "a minute", "12 min", "1 h 20 min".
pub fn span(ms: Millis) -> String {
    match ms.max(0) / 60_000 {
        0 | 1 => "a minute".into(),
        m @ 2..60 => format!("{m} min"),
        m if m % 60 == 0 => format!("{} h", m / 60),
        m => format!("{} h {} min", m / 60, m % 60),
    }
}

fn lower(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_lowercase().chain(c).collect())
        .unwrap_or_default()
}

/// The line on what the agents of the laptop do: "2 working, 1 quiet, 1 may be stuck".
pub fn agents(ws: &Workspace, now: Millis) -> String {
    let all: Vec<Alive> = ws
        .tasks()
        .iter()
        .filter(|t| !t.closed)
        .filter_map(|t| live(ws, t, now))
        .map(|l| l.alive)
        .collect();
    let count = |a: Alive| all.iter().filter(|x| **x == a).count();
    if ws.away.is_some() {
        return "Not known while the laptop is away".into();
    }
    let parts: Vec<String> = [
        (Alive::Working, "working"),
        (Alive::Quiet, "quiet"),
        (Alive::Stuck, "may be stuck"),
    ]
    .into_iter()
    .filter(|(a, _)| count(*a) > 0)
    .map(|(a, word)| format!("{} {word}", count(a)))
    .collect();
    if parts.is_empty() {
        return match board::in_line(ws) {
            0 => "None working".into(),
            n => format!("{n} in line"),
        };
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoomate_protocol::{Change, Step};

    const MIN: Millis = 60_000;
    const NOW: Millis = 1_000 * MIN;

    fn task(work: Work) -> Task {
        Task {
            id: "t".into(),
            state: TaskState::Working,
            work: Some(work),
            session: Some(hoomate_protocol::SessionRef {
                id: "s".into(),
                cwd: "/w".into(),
                thread: "s".into(),
            }),
            ..Default::default()
        }
    }

    fn work(pulse: Pulse) -> Work {
        Work {
            pulse,
            doing: "Running the tests".into(),
            since: NOW - 12 * MIN,
            heard: NOW - 4 * MIN,
            began: NOW - 20 * MIN,
            ..Default::default()
        }
    }

    #[test]
    fn each_state_says_what_is_known() {
        let mut ws = Workspace::default();
        let l = live(&ws, &task(work(Pulse::Working)), NOW).unwrap();
        assert_eq!((l.alive, l.ask), (Alive::Working, false));
        assert_eq!(l.words, "Running the tests for 12 min");
        assert_eq!(l.time, "20 min so far");
        let l = live(&ws, &task(work(Pulse::Quiet)), NOW).unwrap();
        assert_eq!(
            l.words,
            "Running the tests for 12 min. Nothing new for 4 min"
        );
        let mut stuck = work(Pulse::Stuck);
        stuck.why = "Its agent doesn't answer.".into();
        let l = live(&ws, &task(stuck), NOW).unwrap();
        assert_eq!((l.word.as_str(), l.ask), ("May be stuck", true));
        assert_eq!(l.words, "Its agent doesn't answer.");
        // An app that can't reach the laptop claims nothing.
        ws.away = Some(NOW - 5 * MIN);
        let l = live(&ws, &task(work(Pulse::Working)), NOW).unwrap();
        assert_eq!((l.alive, l.ask), (Alive::Away, false));
        assert_eq!(l.words, "5m ago: running the tests");
    }

    #[test]
    fn nothing_runs_for_a_task_that_waits_or_is_done() {
        let ws = Workspace::default();
        let mut t = task(Work::default());
        t.queued = true;
        assert!(live(&ws, &t, NOW).is_none());
        t.queued = false;
        t.state = TaskState::NeedsYou;
        assert!(live(&ws, &t, NOW).is_none());
        // A host that says nothing about it.
        t.state = TaskState::Working;
        t.work = None;
        let l = live(&ws, &t, NOW).unwrap();
        assert_eq!((l.words.as_str(), l.time.as_str()), ("Thinking", ""));
    }

    #[test]
    fn the_time_to_go_comes_from_earlier_runs_or_from_the_plan() {
        let mut ws = Workspace::default();
        for (i, took) in [10, 40, 12].into_iter().enumerate() {
            ws.apply_unchecked(Change::Task {
                task: Task {
                    id: format!("old{i}"),
                    state: TaskState::Done,
                    schedule_id: Some("s".into()),
                    created_at: i as i64,
                    took: Some(took * MIN),
                    ..Default::default()
                },
            });
        }
        let mut t = task(work(Pulse::Working));
        t.schedule_id = Some("s".into());
        assert_eq!(
            live(&ws, &t, NOW).unwrap().time,
            "20 min so far, usually about 12 min"
        );
        t.schedule_id = None;
        let step = |done| Step {
            text: "x".into(),
            done,
        };
        t.steps = vec![step(true), step(false), step(false)];
        assert_eq!(live(&ws, &t, NOW).unwrap().time, "20 min so far");
        t.steps.push(step(true));
        assert_eq!(
            live(&ws, &t, NOW).unwrap().time,
            "20 min so far, about 20 min to go"
        );
    }

    #[test]
    fn spans_read_like_a_person_says_them() {
        assert_eq!(span(5_000), "a minute");
        assert_eq!(span(59 * MIN), "59 min");
        assert_eq!(span(60 * MIN), "1 h");
        assert_eq!(span(80 * MIN), "1 h 20 min");
    }
}

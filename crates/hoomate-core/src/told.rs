//! What a channel's agent hears about its tasks: a line for each with every message, and more on
//! one when it asks (its `task_look` tool). Without it the agent only knows that it started them.

use hoomate_protocol::{Author, Millis, Place, Task, TaskState};

use crate::board::{self, Progress};
use crate::{Workspace, artefacts, shown};

/// The most tasks that are named; the newest ones.
const TASKS: usize = 15;
/// How much of an agent's words goes on a line, and in a look.
const WORDS: usize = 240;
const MORE_WORDS: usize = 1200;

/// The channel's open tasks, the last changed first, one line each.
pub fn tasks(ws: &Workspace, channel_id: &str, now: Millis) -> Vec<String> {
    let mut open: Vec<&Task> = ws
        .tasks()
        .iter()
        .filter(|t| t.channel_id == channel_id && t.is_open())
        .collect();
    open.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
    open.into_iter()
        .take(TASKS)
        .map(|t| line(ws, t, now))
        .collect()
}

/// "- [t4] Fix the login (Working, step 2 of 5): Write the tests. Did last: Ran the tests, 2m
/// ago."
fn line(ws: &Workspace, t: &Task, now: Millis) -> String {
    let mut state = if t.queued { "In line" } else { t.state.label() }.to_string();
    let p = Progress::of(t);
    if t.state == TaskState::Working && !t.queued && p.total > 0 {
        state.push_str(&format!(
            ", step {} of {}",
            (p.done + 1).min(p.total),
            p.total
        ));
    }
    let stands = match t.state {
        TaskState::Stopped if t.failure.is_some() => format!("Failed: {}", board::stop_reason(t)),
        _ => board::line(ws, t),
    };
    let did = (t.state == TaskState::Working && !t.queued)
        .then(|| board::did_last(ws, t))
        .flatten()
        .map(|(did, at)| (did, artefacts::ago(at, now)));
    let mut out = format!(
        "- [{}] {} ({state}): {}",
        t.id,
        t.title,
        cut(&stands, WORDS)
    );
    // Without a plan, where it stands is what it did last.
    let same = did.as_ref().is_some_and(|(did, _)| *did == stands);
    if let Some((_, ago)) = did.as_ref().filter(|_| same) {
        out.push_str(&format!(", {ago}"));
    }
    if !out.ends_with(['.', '!', '?', '…']) {
        out.push('.');
    }
    if let Some((did, ago)) = did.filter(|_| !same) {
        out.push_str(&format!(" Did last: {did}, {ago}."));
    }
    if t.state != TaskState::Done
        && let Some(said) = said_last(ws, t)
    {
        out.push_str(&format!(" Said last: {}", cut(&said, WORDS)));
    }
    out.push_str(&files(ws, t));
    out
}

/// " Files: plan.md, chart.png.", or nothing.
pub fn files(ws: &Workspace, t: &Task) -> String {
    let made: Vec<&str> = artefacts::of_task(ws, &t.id)
        .into_iter()
        .map(|a| a.path.as_str())
        .collect();
    if made.is_empty() {
        String::new()
    } else {
        format!(" Files: {}.", made.join(", "))
    }
}

/// One task as it stands now, for `task_look`.
pub fn look(ws: &Workspace, t: &Task, now: Millis) -> String {
    let mut out = line(ws, t, now);
    if let Some(a) = &t.ask {
        let options: Vec<&str> = a.options.iter().map(|o| o.label.as_str()).collect();
        if !options.is_empty() {
            out.push_str(&format!("\nThe person can answer: {}.", options.join(", ")));
        }
    }
    if !t.steps.is_empty() {
        out.push_str("\nPlan:");
        for s in &t.steps {
            out.push_str(&format!(
                "\n- [{}] {}",
                if s.done { "x" } else { " " },
                s.text
            ));
        }
    }
    let list = ws.messages(&Place::Task(t.id.clone()));
    let did = shown::activity(list, 12);
    if !did.is_empty() {
        out.push_str("\nWhat happened, oldest first:");
        for (words, at) in did {
            out.push_str(&format!("\n- {words}, {}", artefacts::ago(at, now)));
        }
    }
    if let Some(said) = said_last(ws, t) {
        out.push_str(&format!("\nIts last words:\n{}", cut(&said, MORE_WORDS)));
    }
    out
}

/// The worker's last words since the person last spoke, without code.
fn said_last(ws: &Workspace, t: &Task) -> Option<String> {
    ws.messages(&Place::Task(t.id.clone()))
        .iter()
        .rev()
        .find(|m| m.author != Author::Activity)
        .filter(|m| m.author == Author::Worker)
        .map(|m| shown::prose(&m.text).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn cut(s: &str, most: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= most {
        return one;
    }
    let head: String = one.chars().take(most).collect();
    format!("{}…", head.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::{sample, task};
    use hoomate_protocol::{Change, Message, Step};

    const MIN: Millis = 60_000;

    fn said(ws: &mut Workspace, id: &str, author: Author, text: &str, at: Millis) {
        ws.apply_unchecked(Change::Message {
            place: Place::Task("t".into()),
            message: Message {
                id: id.into(),
                author,
                text: text.into(),
                at,
                step: author == Author::Activity,
                ..Default::default()
            },
        });
    }

    #[test]
    fn a_working_task_says_what_it_does() {
        let mut ws = Workspace::default();
        let mut t = task("t", "c", TaskState::Working, 0);
        t.steps = [("Read the code", true), ("Write the tests", false)]
            .map(|(text, done)| Step {
                text: text.into(),
                done,
            })
            .to_vec();
        ws.apply_unchecked(Change::Task { task: t.clone() });
        said(&mut ws, "1", Author::Coordinator, "Fix the login", 0);
        said(&mut ws, "2", Author::Worker, "The bug is in the form.", MIN);
        said(
            &mut ws,
            "3",
            Author::Activity,
            "Ran cd app && cargo test",
            2 * MIN,
        );
        assert_eq!(
            tasks(&ws, "c", 5 * MIN),
            [
                "- [t] Task t (Working, step 2 of 2): Write the tests. Did last: Ran the tests, 3m \
                 ago. Said last: The bug is in the form."
            ]
        );
        let look = look(&ws, &t, 5 * MIN);
        assert!(
            look.contains("- [x] Read the code\n- [ ] Write the tests"),
            "{look}"
        );
        assert!(look.contains("- Ran the tests, 3m ago"), "{look}");
        assert!(!look.contains("cargo"), "{look}");
    }

    #[test]
    fn other_channels_and_closed_tasks_stay_out() {
        let mut ws = sample();
        ws.apply_unchecked(Change::Task {
            task: task("x", "garden", TaskState::Done, 0),
        });
        let mut t = task("t", "hoomate", TaskState::Stopped, 1);
        t.failure = Some("no such file".into());
        ws.apply_unchecked(Change::Task { task: t });
        assert!(!tasks(&ws, "garden", 0).iter().any(|l| l.contains("[x]")));
        assert!(
            tasks(&ws, "hoomate", 0)
                .contains(&"- [t] Task t (Stopped): Failed: no such file.".to_string())
        );
    }
}

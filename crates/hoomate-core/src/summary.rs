//! The short lines under the iPhone workspace rows: a channel's open tasks by state, and Home's
//! line for every channel. The same words the prototype shows, worked out once.

use hoomate_protocol::{TaskState, Workstation};

use crate::{Workspace, files};

/// The line under the workstation's name: "host 0.2.4 · hoocode 1.0.14", either part left out
/// when the host has not said it, and "This laptop" when it said neither.
pub fn workstation_detail(w: &Workstation) -> String {
    let parts: Vec<String> = [("host", &w.host_version), ("hoocode", &w.hoocode_version)]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(name, v)| format!("{name} {v}"))
        .collect();
    if parts.is_empty() {
        "This laptop".into()
    } else {
        parts.join(" · ")
    }
}

/// Open (not closed) tasks by state. `needs_you` also counts the channel agent's own question.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub needs_you: usize,
    pub working: usize,
    pub stopped: usize,
    pub done: usize,
}

/// The counts for one channel, or for every channel with `None`.
pub fn counts(ws: &Workspace, channel_id: Option<&str>) -> Counts {
    let mut c = Counts::default();
    for t in ws.tasks().iter().filter(|t| !t.closed) {
        if channel_id.is_some_and(|id| id != t.channel_id) {
            continue;
        }
        match t.state {
            TaskState::NeedsYou => c.needs_you += 1,
            TaskState::Working => c.working += 1,
            TaskState::Stopped => c.stopped += 1,
            TaskState::Done => c.done += 1,
        }
    }
    let agent_asks = ws
        .channels
        .iter()
        .filter(|ch| channel_id.is_none_or(|id| id == ch.id) && ch.ask.is_some())
        .count();
    c.needs_you += agent_asks;
    c
}

/// The line under a channel row: "🙋 1 need you · 🔄 2 working", or the channel's description
/// when nothing is open. `emoji` is the person's "Use emoji for states" setting.
pub fn channel_line(ws: &Workspace, channel_id: &str, emoji: bool) -> String {
    let c = counts(ws, Some(channel_id));
    let part = |n: usize, e: &str, words: &str| {
        (n > 0).then(|| {
            if emoji {
                format!("{e} {n} {words}")
            } else {
                format!("{n} {words}")
            }
        })
    };
    let parts: Vec<String> = [
        part(c.needs_you, "🙋", "need you"),
        part(c.working, "🔄", "working"),
        part(c.stopped, "⏸️", "stopped"),
        part(c.done, "✅", "to review"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        ws.channel(channel_id)
            .map(|ch| ch.description.clone())
            .unwrap_or_default()
    } else {
        parts.join(" · ")
    }
}

/// The 📎 Files row's line: "4 files · what you sent and what the agents made".
pub fn files_line(ws: &Workspace) -> String {
    let count = files::count(ws);
    format!(
        "{count} {} · what you sent and what the agents made",
        if count == 1 { "file" } else { "files" }
    )
}

/// Home's line, for every channel: "1 need you, 2 working, 0 stopped, 1 ready to review."
pub fn home_line(ws: &Workspace) -> String {
    let c = counts(ws, None);
    format!(
        "{} need you, {} working, {} stopped, {} ready to review.",
        c.needs_you, c.working, c.stopped, c.done
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::{sample, task};
    use hoomate_protocol::Change;

    #[test]
    fn the_workstation_line_names_what_the_host_said() {
        let mut w = Workstation {
            id: "w".into(),
            name: "MacBook Air".into(),
            host_version: String::new(),
            hoocode_version: String::new(),
        };
        assert_eq!(workstation_detail(&w), "This laptop");
        w.host_version = "0.2.4".into();
        assert_eq!(workstation_detail(&w), "host 0.2.4");
        w.hoocode_version = "1.0.14".into();
        assert_eq!(workstation_detail(&w), "host 0.2.4 · hoocode 1.0.14");
    }

    /// The sample, with its Done task still open (not yet closed).
    fn open_sample() -> Workspace {
        let mut ws = sample();
        ws.apply_unchecked(Change::Task {
            task: task("t3", "garden", TaskState::Done, 5),
        });
        let mut t3 = ws.task("t3").unwrap().clone();
        t3.closed = false;
        ws.apply_unchecked(Change::Task { task: t3 });
        ws
    }

    #[test]
    fn a_channel_line_counts_open_tasks_and_leaves_closed_ones_out() {
        let mut ws = open_sample();
        assert_eq!(
            channel_line(&ws, "garden", true),
            "🙋 1 need you · 🔄 1 working · ✅ 1 to review"
        );
        let mut t3 = task("t3", "garden", TaskState::Done, 50);
        t3.closed = true;
        ws.apply_unchecked(Change::Task { task: t3 });
        assert_eq!(channel_line(&ws, "garden", false), "1 need you · 1 working");
    }

    #[test]
    fn an_empty_channel_shows_its_description() {
        let mut ws = sample();
        let mut c = ws.channel("paperwork").unwrap().clone();
        c.description = "Bills and forms".into();
        ws.apply_unchecked(Change::Channel { channel: c });
        assert_eq!(channel_line(&ws, "paperwork", true), "Bills and forms");
    }

    #[test]
    fn the_files_line_counts_the_files() {
        let mut ws = sample();
        assert_eq!(
            files_line(&ws),
            "0 files · what you sent and what the agents made"
        );
        let c = ws.channels.iter().find(|c| !c.archived).unwrap().id.clone();
        let mut sent = hoomate_protocol::Message {
            id: "m1".into(),
            author: hoomate_protocol::Author::You,
            text: "here".into(),
            at: 10,
            task_id: None,
            item: None,
            attachments: vec!["photo.jpg".into()],
            step: false,
            documents: Vec::new(),
        };
        ws.apply_unchecked(Change::Message {
            place: hoomate_protocol::Place::Channel(c.clone()),
            message: sent.clone(),
        });
        assert_eq!(
            files_line(&ws),
            "1 file · what you sent and what the agents made"
        );
        sent.id = "m2".into();
        sent.attachments = vec!["notes.md".into()];
        ws.apply_unchecked(Change::Message {
            place: hoomate_protocol::Place::Channel(c),
            message: sent,
        });
        assert!(files_line(&ws).starts_with("2 files · "));
    }

    #[test]
    fn home_counts_every_channel() {
        let ws = open_sample();
        assert_eq!(
            home_line(&ws),
            "2 need you, 1 working, 0 stopped, 1 ready to review."
        );
    }
}

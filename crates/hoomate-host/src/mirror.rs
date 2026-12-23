//! A readable copy of each task as Markdown, in `~/.hoomate/tasks/<id>.md`. Written after every
//! change to the task, never read back: state.json is the source of truth.

use std::fmt::Write;
use std::path::Path;

use hoomate_protocol::{Author, Message, Task};

pub fn render(task: &Task, channel: &str, thread: &[Message]) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# {}\n", task.title);
    let _ = writeln!(s, "- Channel: {channel}");
    let _ = writeln!(s, "- State: {}", task.state.label());
    if let Some(sess) = &task.session {
        let _ = writeln!(s, "- Session: `{}`", sess.open_command());
    }
    if !task.summary.is_empty() {
        let _ = writeln!(s, "\n{}", task.summary);
    }
    if let Some(ask) = &task.ask {
        let _ = writeln!(s, "\n## Waiting on you\n\n{}", ask.question);
        if !ask.detail.is_empty() {
            let _ = writeln!(s, "\n```\n{}\n```", ask.detail);
        }
    }
    if !thread.is_empty() {
        let _ = writeln!(s, "\n## Thread\n");
        for m in thread {
            let who = match m.author {
                Author::Activity => "·",
                Author::You => "You",
                Author::Worker => "Worker",
                Author::Coordinator => "Channel agent",
            };
            let _ = writeln!(s, "- **{who}**: {}", m.text.replace('\n', "\n  "));
        }
    }
    s
}

pub fn write(dir: &Path, task: &Task, channel: &str, thread: &[Message]) {
    if std::fs::create_dir_all(dir).is_ok() {
        let _ = crate::config::write_atomic(
            &dir.join(format!("{}.md", task.id)),
            render(task, channel, thread).as_bytes(),
        );
    }
}

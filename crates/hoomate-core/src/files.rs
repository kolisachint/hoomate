//! Every file in the conversations: what the person sent (input) and what the agents made
//! (output), each with the channel and task it came from. The Files list in both apps draws
//! [`list`]; a row opens in the viewer (Inkuno's reader for Markdown and HTML, its picture
//! viewer for pictures).

use std::collections::{HashMap, HashSet};

use hoomate_protocol::{Author, Millis, Place};

use crate::Workspace;
use crate::attach;
use crate::document::{file_name, is_html, is_markdown};

/// Which way a file went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Way {
    /// The person sent it.
    Input,
    /// An agent made it.
    Output,
}

impl Way {
    pub fn label(self) -> &'static str {
        match self {
            Way::Input => "Input",
            Way::Output => "Output",
        }
    }
}

/// What a file is, for its icon and its viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Markdown,
    Html,
    Other,
}

impl Kind {
    pub fn of(path: &str) -> Kind {
        let name = file_name(path).to_ascii_lowercase();
        if attach::is_picture(&name) {
            Kind::Picture
        } else if is_markdown(&name) {
            Kind::Markdown
        } else if is_html(path) {
            Kind::Html
        } else {
            Kind::Other
        }
    }

    /// The icon on the row's left.
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Picture => "🖼️",
            Kind::Markdown => "📝",
            Kind::Html => "🌐",
            Kind::Other => "📄",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Picture => "Picture",
            Kind::Markdown => "Markdown",
            Kind::Html => "HTML",
            Kind::Other => "File",
        }
    }
}

/// One file in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    /// Relative to the channel folder: what the viewer opens.
    pub path: String,
    pub name: String,
    pub kind: Kind,
    pub way: Way,
    pub channel_id: String,
    pub task_id: Option<String>,
    /// "🌱 Garden plan › Seed kits": where it came from.
    pub origin: String,
    /// When it was last sent or made.
    pub at: Millis,
}

/// One file a message sent or made, where it is.
struct Entry<'a> {
    channel_id: &'a str,
    task_id: Option<&'a str>,
    path: &'a str,
    way: Way,
    at: Millis,
}

/// Every file in the feeds and threads, in the channels that are not archived: one entry per
/// file a message sent or made.
fn entries(ws: &Workspace) -> Vec<Entry<'_>> {
    let mut out = Vec::new();
    for (place, messages) in ws.all_messages() {
        let (channel_id, thread_task): (&str, Option<&str>) = match place {
            Place::Channel(id) => (id.as_str(), None),
            Place::Task(id) => match ws.task(id) {
                Some(t) => (t.channel_id.as_str(), Some(id.as_str())),
                None => continue,
            },
        };
        if !ws.channel(channel_id).is_some_and(|c| !c.archived) {
            continue;
        }
        for m in messages {
            let task_id = thread_task.or(m.task_id.as_deref());
            let sent = m
                .attachments
                .iter()
                .filter(|_| m.author == Author::You)
                .map(|p| (p, Way::Input));
            let made = m
                .documents
                .iter()
                .chain(m.item.iter().flat_map(|i| i.documents.iter()))
                .map(|d| (&d.path, Way::Output));
            for (path, way) in sent.chain(made) {
                out.push(Entry {
                    channel_id,
                    task_id,
                    path,
                    way,
                    at: m.at,
                });
            }
        }
    }
    out
}

/// Every file in the feeds and threads the client holds, newest first. A file sent or made more
/// than once in a channel is one row, at its newest time. Archived channels are left out.
pub fn list(ws: &Workspace) -> Vec<FileRow> {
    let mut rows: HashMap<(String, String), FileRow> = HashMap::new();
    for e in entries(ws) {
        let key = (e.channel_id.to_string(), e.path.to_string());
        if rows.get(&key).is_some_and(|r| r.at > e.at) {
            continue;
        }
        rows.insert(
            key,
            FileRow {
                path: e.path.to_string(),
                name: file_name(e.path),
                kind: Kind::of(e.path),
                way: e.way,
                channel_id: e.channel_id.to_string(),
                task_id: e.task_id.map(str::to_string),
                origin: origin(ws, e.channel_id, e.task_id),
                at: e.at,
            },
        );
    }
    let mut out: Vec<FileRow> = rows.into_values().collect();
    out.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.name.cmp(&b.name)));
    out
}

/// How many rows [`list`] has (a file in one channel counts once), without building them.
pub fn count(ws: &Workspace) -> usize {
    entries(ws)
        .iter()
        .map(|e| (e.channel_id, e.path))
        .collect::<HashSet<_>>()
        .len()
}

/// "🌱 Garden plan › Seed kits", or the channel alone.
pub fn origin(ws: &Workspace, channel_id: &str, task_id: Option<&str>) -> String {
    let channel = ws
        .channel(channel_id)
        .map(|c| format!("{} {}", Workspace::channel_emoji(c), c.name))
        .unwrap_or_default();
    match task_id.and_then(|id| ws.task(id)) {
        Some(t) => format!("{channel} › {}", t.title),
        None => channel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::{sample, task};
    use hoomate_protocol::{Change, Document, FeedItem, ItemKind, Message, TaskState};

    fn msg(id: &str, author: Author, at: i64) -> Message {
        Message {
            id: id.into(),
            author,
            text: String::new(),
            at,
            task_id: None,
            item: None,
            attachments: Vec::new(),
            step: false,
            documents: Vec::new(),
        }
    }

    fn doc(path: &str) -> Document {
        Document {
            path: path.into(),
            kind: "file".into(),
            title: path.into(),
        }
    }

    #[test]
    fn kinds_follow_the_name() {
        assert_eq!(Kind::of("a/b.PNG"), Kind::Picture);
        assert_eq!(Kind::of("notes.md"), Kind::Markdown);
        assert_eq!(Kind::of("site/index.html"), Kind::Html);
        assert_eq!(Kind::of("data.csv"), Kind::Other);
    }

    #[test]
    fn inputs_and_outputs_with_where_they_came_from() {
        let mut ws = sample();
        let c = ws.channels.iter().find(|c| !c.archived).unwrap().id.clone();
        let t = task("tf", &c, TaskState::Working, 1);
        ws.apply_unchecked(Change::Task { task: t.clone() });
        let mut sent = msg("m1", Author::You, 10);
        sent.attachments = vec!["attachments/photo.jpg".into()];
        let mut said = msg("m2", Author::Worker, 20);
        said.documents = vec![doc("plan.md")];
        let mut result = msg("m3", Author::Coordinator, 30);
        result.task_id = Some(t.id.clone());
        result.item = Some(FeedItem {
            kind: ItemKind::Result,
            ask_id: None,
            documents: vec![doc("plan.md"), doc("site/index.html")],
            settled: None,
        });
        // An agent's words never make an input, even with attachments set.
        let mut odd = msg("m4", Author::Worker, 5);
        odd.attachments = vec!["x.txt".into()];
        for (place, m) in [
            (Place::Channel(c.clone()), sent),
            (Place::Task(t.id.clone()), said),
            (Place::Channel(c.clone()), result),
            (Place::Task(t.id.clone()), odd),
        ] {
            ws.apply_unchecked(Change::Message { place, message: m });
        }
        let rows = list(&ws);
        let names: Vec<(&str, Way, i64)> = rows
            .iter()
            .map(|r| (r.name.as_str(), r.way, r.at))
            .collect();
        assert_eq!(
            names,
            vec![
                ("index.html", Way::Output, 30),
                ("plan.md", Way::Output, 30),
                ("photo.jpg", Way::Input, 10),
            ]
        );
        assert_eq!(rows[1].task_id.as_deref(), Some("tf"));
        assert!(rows[1].origin.ends_with("› Task tf"));
        assert_eq!(rows[2].task_id, None);
        assert_eq!(rows[2].kind, Kind::Picture);
        // The count is the rows' count: plan.md is one file, however many times it came.
        assert_eq!(count(&ws), rows.len());
        assert_eq!(count(&ws), 3);
        assert_eq!(count(&Workspace::default()), 0);
    }
}

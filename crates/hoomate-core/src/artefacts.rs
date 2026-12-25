//! Artefacts: every file the agents made and the person added, as rows. The same rows show in
//! the Artefacts place, in a channel, in a task and on Home. No row needs the file itself.

use hoomate_protocol::{Artefact, Document, Millis, TaskState};

use crate::document::{file_name, is_html, is_markdown};
use crate::when::{Zone, day_label};
use crate::{Workspace, attach};

/// What an artefact is, for its tag, its filter and its viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    /// HTML, shown as it is.
    Page,
    /// Markdown or plain text, rendered.
    Document,
    /// Comma or tab separated values.
    Table,
    Picture,
    Video,
    Other,
}

impl FileKind {
    pub fn of(path: &str) -> FileKind {
        let name = file_name(path).to_ascii_lowercase();
        let ends = |list: &[&str]| list.iter().any(|e| name.ends_with(e));
        if attach::is_picture(&name) || ends(&[".svg"]) {
            FileKind::Picture
        } else if is_markdown(&name) || ends(&[".txt"]) {
            FileKind::Document
        } else if is_html(&name) {
            FileKind::Page
        } else if ends(&[".csv", ".tsv"]) {
            FileKind::Table
        } else if ends(&[".mp4", ".mov", ".m4v", ".webm"]) {
            FileKind::Video
        } else {
            FileKind::Other
        }
    }

    /// What the filter over the list says.
    pub fn plural(self) -> &'static str {
        match self {
            FileKind::Page => "Pages",
            FileKind::Document => "Documents",
            FileKind::Table => "Tables",
            FileKind::Picture => "Pictures",
            FileKind::Video => "Videos",
            FileKind::Other => "Other",
        }
    }

    /// The word for one, under the open artefact's name.
    pub fn label(self) -> &'static str {
        match self {
            FileKind::Page => "Page",
            FileKind::Document => "Document",
            FileKind::Table => "Table",
            FileKind::Picture => "Picture",
            FileKind::Video => "Video",
            FileKind::Other => "File",
        }
    }
}

/// The filters in the order they show.
pub const KINDS: [FileKind; 6] = [
    FileKind::Page,
    FileKind::Document,
    FileKind::Table,
    FileKind::Picture,
    FileKind::Video,
    FileKind::Other,
];

/// The small tag on a row: HTML, MD, CSV, IMG, VID, or the ending.
pub fn tag(path: &str) -> String {
    match FileKind::of(path) {
        FileKind::Page => "HTML".into(),
        FileKind::Document if is_markdown(path) => "MD".into(),
        FileKind::Table => "CSV".into(),
        FileKind::Picture => "IMG".into(),
        FileKind::Video => "VID".into(),
        _ => {
            let name = file_name(path);
            match name.rsplit_once('.') {
                Some((stem, end)) if !stem.is_empty() && !end.is_empty() => {
                    end.chars().take(4).collect::<String>().to_uppercase()
                }
                _ => "FILE".into(),
            }
        }
    }
}

/// Whether a file can be a result at all: not the channel's instructions, and no hidden file.
pub fn worth_naming(path: &str) -> bool {
    let name = file_name(path);
    !name.eq_ignore_ascii_case("agents.md") && !name.starts_with('.')
}

/// Whether a file an agent wrote on its way is worth keeping as an artefact: something to read or
/// look at, not source code.
pub fn worth_keeping(path: &str) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    let other = [".pdf", ".docx", ".xlsx", ".pptx", ".ics", ".zip"];
    worth_naming(path)
        && (FileKind::of(&name) != FileKind::Other || other.iter().any(|e| name.ends_with(e)))
}

/// One row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtefactRow {
    pub id: String,
    pub name: String,
    pub tag: String,
    pub kind: FileKind,
    /// "🌱 Garden, 4h ago, version 2".
    pub detail: String,
    /// A result not seen yet (the indigo dot).
    pub fresh: bool,
}

/// Rows under one heading: a day, or a channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtefactGroup {
    pub title: String,
    /// The channel to open from the heading, when the rows are grouped by channel.
    pub channel_id: Option<String>,
    pub rows: Vec<ArtefactRow>,
}

/// "just now", "5m ago".
pub fn ago(then: Millis, now: Millis) -> String {
    match crate::time::ago(then, now).as_str() {
        "now" => "just now".into(),
        t => format!("{t} ago"),
    }
}

pub fn row(ws: &Workspace, a: &Artefact, now: Millis, with_channel: bool) -> ArtefactRow {
    let mut parts = Vec::new();
    if with_channel {
        parts.push(home_of(ws, a));
    }
    parts.push(ago(a.at, now));
    if a.version > 1 {
        parts.push(format!("version {}", a.version));
    }
    ArtefactRow {
        id: a.id.clone(),
        name: file_name(&a.path),
        tag: tag(&a.path),
        kind: FileKind::of(&a.path),
        detail: parts.join(", "),
        fresh: is_fresh(ws, a),
    }
}

/// Where it lives: "🌱 Garden", a chat's name, or "No channel" once that is deleted.
pub fn home_of(ws: &Workspace, a: &Artefact) -> String {
    match ws.channel(&a.channel_id).filter(|c| c.deleted_at.is_none()) {
        Some(c) => crate::words::channel_name(c),
        None => "No channel".into(),
    }
}

/// Whether it is a result the person has not seen.
pub fn is_fresh(ws: &Workspace, a: &Artefact) -> bool {
    a.task_id
        .as_deref()
        .and_then(|t| ws.task(t))
        .is_some_and(|t| t.state == TaskState::Done && !t.is_finished())
}

/// The artefacts of one channel, or all of them, newest first. Removed ones are left out.
pub fn list<'a>(ws: &'a Workspace, channel_id: Option<&str>) -> Vec<&'a Artefact> {
    let mut out: Vec<&Artefact> = ws
        .artefacts
        .iter()
        .filter(|a| a.removed_at.is_none() && channel_id.is_none_or(|c| c == a.channel_id))
        .collect();
    out.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.path.cmp(&b.path)));
    out
}

/// The removed ones, the last removed first.
pub fn removed<'a>(ws: &'a Workspace, channel_id: Option<&str>) -> Vec<&'a Artefact> {
    let mut out: Vec<&Artefact> = ws
        .artefacts
        .iter()
        .filter(|a| a.removed_at.is_some() && channel_id.is_none_or(|c| c == a.channel_id))
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.removed_at));
    out
}

/// The kinds that are there, in the order of the filters. One kind needs no filter.
pub fn kinds(ws: &Workspace, channel_id: Option<&str>) -> Vec<FileKind> {
    let list = list(ws, channel_id);
    KINDS
        .into_iter()
        .filter(|k| list.iter().any(|a| FileKind::of(&a.path) == *k))
        .collect()
}

/// The rows of the list: by day (Today, Yesterday, Earlier), or by channel.
pub fn groups(
    ws: &Workspace,
    channel_id: Option<&str>,
    kind: Option<FileKind>,
    by_channel: bool,
    now: Millis,
    zone: &Zone,
) -> Vec<ArtefactGroup> {
    let mut out: Vec<ArtefactGroup> = Vec::new();
    for a in list(ws, channel_id)
        .into_iter()
        .filter(|a| kind.is_none_or(|k| FileKind::of(&a.path) == k))
    {
        let title = if by_channel {
            home_of(ws, a)
        } else {
            match day_label(a.at, now, zone).as_str() {
                d @ ("Today" | "Yesterday") => d.to_string(),
                _ => "Earlier".into(),
            }
        };
        let row = row(ws, a, now, channel_id.is_none() && !by_channel);
        match out.iter_mut().find(|g| g.title == title) {
            Some(g) => g.rows.push(row),
            None => out.push(ArtefactGroup {
                title,
                channel_id: (by_channel && ws.is_live(&a.channel_id)).then(|| a.channel_id.clone()),
                rows: vec![row],
            }),
        }
    }
    if by_channel {
        // The channels' own order, then the chats, then what has no channel left.
        let order: Vec<String> = ws
            .work_channels()
            .into_iter()
            .chain(ws.chats())
            .map(|c| c.id.clone())
            .collect();
        out.sort_by_key(|g| {
            g.channel_id
                .as_ref()
                .and_then(|c| order.iter().position(|o| o == c))
                .unwrap_or(order.len())
        });
    }
    out
}

/// The artefacts a task last wrote, newest first.
pub fn of_task<'a>(ws: &'a Workspace, task_id: &str) -> Vec<&'a Artefact> {
    list(ws, None)
        .into_iter()
        .filter(|a| a.task_id.as_deref() == Some(task_id))
        .collect()
}

/// The artefact a message's file is, when it is still there.
pub fn of_document<'a>(ws: &'a Workspace, channel_id: &str, d: &Document) -> Option<&'a Artefact> {
    by_path(ws, channel_id, &d.path)
}

/// The artefact at `path` of a channel. A full path finds it wherever it is kept.
pub fn by_path<'a>(ws: &'a Workspace, channel_id: &str, path: &str) -> Option<&'a Artefact> {
    let there = |a: &&Artefact| a.removed_at.is_none();
    ws.artefacts
        .iter()
        .filter(there)
        .find(|a| a.channel_id == channel_id && a.folder.is_empty() && a.path == path)
        .or_else(|| {
            path.starts_with('/')
                .then(|| {
                    ws.artefacts
                        .iter()
                        .filter(there)
                        .find(|a| full_path(ws, a) == path)
                })
                .flatten()
        })
}

/// The path to open it by, with its `channel_id`: from its channel's folder, or in full when it is
/// kept elsewhere (its channel is gone, or has another folder now), so that no two are the same.
pub fn open_path(a: &Artefact) -> String {
    if a.folder.is_empty() || a.path.starts_with('/') {
        a.path.clone()
    } else {
        format!("{}/{}", a.folder.trim_end_matches('/'), a.path)
    }
}

/// Where the file is on the workstation.
pub fn full_path(ws: &Workspace, a: &Artefact) -> String {
    let folder = folder_of(ws, a);
    if a.path.starts_with('/') || folder.is_empty() {
        a.path.clone()
    } else {
        format!("{}/{}", folder.trim_end_matches('/'), a.path)
    }
}

/// The folder its path starts from.
pub fn folder_of(ws: &Workspace, a: &Artefact) -> String {
    if a.folder.is_empty() {
        ws.channel(&a.channel_id)
            .map(|c| c.folder.clone())
            .unwrap_or_default()
    } else {
        a.folder.clone()
    }
}

/// The one before or after `id` in the list the person came from (`channel_id`, or all).
pub fn neighbour(ws: &Workspace, channel_id: Option<&str>, id: &str, next: bool) -> Option<String> {
    let list = list(ws, channel_id);
    let i = list.iter().position(|a| a.id == id)?;
    let j = if next { i + 1 } else { i.checked_sub(1)? };
    list.get(j).map(|a| a.id.clone())
}

/// A new name as it is kept: the person's words made safe, with the old ending. `None` when
/// nothing is left.
pub fn renamed(old: &str, new: &str) -> Option<String> {
    let old = file_name(old);
    let end = old
        .rsplit_once('.')
        .filter(|(stem, end)| !stem.is_empty() && !end.is_empty())
        .map(|(_, end)| format!(".{end}"))
        .unwrap_or_default();
    let new = new.trim();
    let stem = match new.len().checked_sub(end.len()) {
        Some(cut)
            if !end.is_empty()
                && new.is_char_boundary(cut)
                && new[cut..].eq_ignore_ascii_case(&end) =>
        {
            &new[..cut]
        }
        _ => new,
    };
    if stem.trim_matches(['.', ' ', '/', '\\']).is_empty() {
        return None;
    }
    Some(attach::safe_name(&format!("{}{end}", stem.trim())))
}

/// `text` with its links to `from` going to `to`, and the words of a link too when they were the
/// old name. `None` when nothing in it links there.
pub fn follow_links(text: &str, html: bool, from: &str, to: &str) -> Option<String> {
    let same = |target: &str| {
        let t = target.strip_prefix("./").unwrap_or(target);
        t == from || percent_decoded(t) == from
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut changed = false;
    let opens: &[&str] = if html {
        &["href=\"", "src=\"", "href='", "src='"]
    } else {
        &["]("]
    };
    while let Some((i, open)) = opens
        .iter()
        .filter_map(|o| rest.find(o).map(|i| (i, *o)))
        .min_by_key(|(i, _)| *i)
    {
        let start = i + open.len();
        let close = match open.chars().last() {
            Some('(') => ')',
            Some(q) => q,
            None => break,
        };
        let Some(len) = rest[start..].find(close) else {
            break;
        };
        let target = &rest[start..start + len];
        if same(target) {
            changed = true;
            if html {
                out.push_str(&rest[..i]);
            } else {
                push_words(&mut out, &rest[..i], from, to);
            }
            out.push_str(open);
            out.push_str(&encoded(to));
        } else {
            out.push_str(&rest[..start + len]);
        }
        rest = &rest[start + len..];
    }
    out.push_str(rest);
    changed.then_some(out)
}

/// Copies `head`, which ends in a link's words, with those words renamed when they were the old
/// file name.
fn push_words(out: &mut String, head: &str, from: &str, to: &str) {
    let stem = |s: &str| {
        let n = file_name(s);
        match n.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() => stem.to_string(),
            _ => n,
        }
    };
    if let Some(i) = head.rfind('[') {
        let words = &head[i + 1..];
        let new = if words == from || words == file_name(from) {
            Some(file_name(to))
        } else if words == stem(from) {
            Some(stem(to))
        } else {
            None
        };
        if let Some(new) = new {
            out.push_str(&head[..i + 1]);
            out.push_str(&new);
            return;
        }
    }
    out.push_str(head);
}

fn encoded(path: &str) -> String {
    path.replace(' ', "%20")
}

fn percent_decoded(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(n) = u8::from_str_radix(hex, 16)
        {
            out.push(n);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// A table's cells: comma or tab separated values with quotes, as spreadsheets write them. At
/// most `max` rows.
pub fn table(path: &str, text: &str, max: usize) -> Vec<Vec<String>> {
    let sep = if path.to_ascii_lowercase().ends_with(".tsv") {
        '\t'
    } else {
        ','
    };
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell).trim().to_string());
                if row.iter().any(|c| !c.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                }
                row.clear();
                if rows.len() >= max {
                    return rows;
                }
            }
            c if c == sep && !quoted => row.push(std::mem::take(&mut cell).trim().to_string()),
            c => cell.push(c),
        }
    }
    row.push(cell.trim().to_string());
    if row.iter().any(|c| !c.is_empty()) && rows.len() < max {
        rows.push(row);
    }
    rows
}

/// A table as Markdown, for the reader both apps draw documents with.
pub fn table_as_markdown(path: &str, text: &str, max: usize) -> String {
    rows_as_markdown(&table(path, text, max))
}

/// Rows as a Markdown table, the first one as its head; a column of numbers goes to the right.
pub(crate) fn rows_as_markdown(rows: &[Vec<String>]) -> String {
    let Some(width) = rows.iter().map(Vec::len).max() else {
        return String::new();
    };
    let number = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_digit() || " .,%-+₹$€£".contains(c))
    };
    let line = |r: &[String]| {
        let cells: Vec<String> = (0..width)
            .map(|i| {
                r.get(i)
                    .map(|c| c.replace('|', "\\|").replace('\n', " "))
                    .unwrap_or_default()
            })
            .collect();
        format!("| {} |\n", cells.join(" | "))
    };
    let mut out = line(&rows[0]);
    let marks: Vec<&str> = (0..width)
        .map(|i| {
            let filled: Vec<&String> = rows[1..].iter().filter_map(|r| r.get(i)).collect();
            if !filled.is_empty() && filled.iter().all(|c| number(c)) {
                "---:"
            } else {
                "---"
            }
        })
        .collect();
    out.push_str(&format!("| {} |\n", marks.join(" | ")));
    for r in &rows[1..] {
        out.push_str(&line(r));
    }
    out
}

/// The words over an empty list.
pub fn empty(in_channel: bool) -> &'static str {
    if in_channel {
        "Nothing here yet. What the agent makes in this channel shows here."
    } else {
        "Nothing here yet. Ask for something and it shows here."
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::workspace::tests::{sample, task};
    use hoomate_protocol::Change;

    const DAY: i64 = 24 * 60 * 60_000;

    pub fn artefact(id: &str, channel: &str, path: &str, at: i64) -> Artefact {
        Artefact {
            id: id.into(),
            channel_id: channel.into(),
            path: path.into(),
            version: 1,
            at,
            ..Default::default()
        }
    }

    fn ws() -> Workspace {
        let mut ws = sample();
        for a in [
            artefact("a1", "garden", "plan.md", 10 * DAY),
            artefact("a2", "garden", "out/beds.csv", 9 * DAY),
            artefact("a3", "hoomate", "index.html", 10 * DAY + 5),
        ] {
            ws.apply_unchecked(Change::Artefact { artefact: a });
        }
        ws
    }

    #[test]
    fn kinds_and_tags_by_ending() {
        for (path, kind, t) in [
            ("a/plan.md", FileKind::Document, "MD"),
            ("notes.txt", FileKind::Document, "TXT"),
            ("Index.HTML", FileKind::Page, "HTML"),
            ("beds.csv", FileKind::Table, "CSV"),
            ("p.jpeg", FileKind::Picture, "IMG"),
            ("vid-1.MP4", FileKind::Video, "VID"),
            ("deck.pptx", FileKind::Other, "PPTX"),
            ("Makefile", FileKind::Other, "FILE"),
        ] {
            assert_eq!(
                (FileKind::of(path), tag(path).as_str()),
                (kind, t),
                "{path}"
            );
        }
        assert!(worth_keeping("out/report.pdf"));
        assert!(!worth_keeping("src/main.rs"));
        assert!(!worth_keeping("AGENTS.md"));
    }

    #[test]
    fn lists_newest_first_by_day_or_by_channel() {
        let ws = ws();
        let now = 10 * DAY + 60_000;
        let by_day = groups(&ws, None, None, false, now, &Zone::utc());
        let shape: Vec<(&str, Vec<&str>)> = by_day
            .iter()
            .map(|g| {
                (
                    g.title.as_str(),
                    g.rows.iter().map(|r| r.name.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                ("Today", vec!["index.html", "plan.md"]),
                ("Yesterday", vec!["beds.csv"])
            ]
        );
        assert_eq!(by_day[0].rows[1].detail, "📁 garden, 1m ago");
        let by_channel = groups(&ws, None, None, true, now, &Zone::utc());
        assert_eq!(by_channel[0].channel_id.as_deref(), Some("garden"));
        assert_eq!(by_channel[0].rows[0].detail, "1m ago");
        let tables = groups(&ws, None, Some(FileKind::Table), false, now, &Zone::utc());
        assert_eq!(tables[0].rows.len(), 1);
        assert_eq!(
            kinds(&ws, Some("garden")),
            [FileKind::Document, FileKind::Table]
        );
        assert_eq!(neighbour(&ws, None, "a3", true).as_deref(), Some("a1"));
        assert_eq!(neighbour(&ws, None, "a3", false), None);
    }

    #[test]
    fn a_result_is_new_until_seen() {
        let mut ws = ws();
        let mut t = task("t9", "garden", TaskState::Done, 5);
        t.closed = false;
        ws.apply_unchecked(Change::Task { task: t.clone() });
        let mut a = artefact("a1", "garden", "plan.md", 1);
        a.task_id = Some("t9".into());
        assert!(is_fresh(&ws, &a));
        t.seen = true;
        ws.apply_unchecked(Change::Task { task: t });
        assert!(!is_fresh(&ws, &a));
    }

    #[test]
    fn removed_ones_leave_the_list_and_wait_apart() {
        let mut ws = ws();
        let mut a = ws.artefact("a1").unwrap().clone();
        a.removed_at = Some(1);
        ws.apply_unchecked(Change::Artefact { artefact: a });
        assert_eq!(list(&ws, Some("garden")).len(), 1);
        assert_eq!(removed(&ws, None)[0].id, "a1");
        assert_eq!(by_path(&ws, "garden", "plan.md"), None);
    }

    #[test]
    fn a_new_name_keeps_the_ending() {
        assert_eq!(renamed("a/plan.md", "Beds").as_deref(), Some("Beds.md"));
        assert_eq!(renamed("plan.md", "beds.MD").as_deref(), Some("beds.md"));
        assert_eq!(
            renamed("plan.md", "beds.txt").as_deref(),
            Some("beds.txt.md")
        );
        assert_eq!(renamed("plan.md", " .md "), None);
        assert_eq!(renamed("Makefile", "Build").as_deref(), Some("Build"));
    }

    #[test]
    fn links_follow_a_rename() {
        let md = "See [plan.md](plan.md), [plan](./plan.md) and [the plan](plan.md). [x](other.md)";
        assert_eq!(
            follow_links(md, false, "plan.md", "beds 2.md").as_deref(),
            Some(
                "See [beds 2.md](beds%202.md), [beds 2](beds%202.md) and \
                 [the plan](beds%202.md). [x](other.md)"
            )
        );
        assert_eq!(follow_links("no link", false, "plan.md", "b.md"), None);
        assert_eq!(
            follow_links("<a href=\"my%20plan.md\">x</a>", true, "my plan.md", "b.md").as_deref(),
            Some("<a href=\"b.md\">x</a>")
        );
    }

    #[test]
    fn tables_read_as_spreadsheets_write_them() {
        let text = "Item,Cost\n\"Seeds, mixed\",\"1,200\"\n\nPots,\"3 \"\"big\"\"\"\n";
        assert_eq!(
            table("a.csv", text, 10),
            [
                vec!["Item", "Cost"],
                vec!["Seeds, mixed", "1,200"],
                vec!["Pots", "3 \"big\""]
            ]
        );
        assert_eq!(table("a.tsv", "a\tb\nc\td", 1), [vec!["a", "b"]]);
        assert_eq!(
            table_as_markdown("a.csv", "Item,Cost\nPots|x,3\nBeds,12", 10),
            "| Item | Cost |\n| --- | ---: |\n| Pots\\|x | 3 |\n| Beds | 12 |\n"
        );
        assert_eq!(table_as_markdown("a.csv", "", 10), "");
    }
}

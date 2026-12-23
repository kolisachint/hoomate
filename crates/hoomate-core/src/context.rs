//! What a chat's or a channel's agent remembers: the list both apps show, and the rules the host
//! changes it by. The messages are apart from this: they always stay to read.

use hoomate_protocol::{
    Author, Checkpoint, Context, ContextItem, ContextKind, Message, Millis, Place,
};

use crate::board::{self, StateMark};
use crate::when::{Zone, moment_label};
use crate::words::count_of;
use crate::{Workspace, artefacts};

/// The most things an agent is handed; older ones that are not pinned go first.
pub const KEEP_ITEMS: usize = 200;
/// The most checkpoints kept by themselves. Those the person saved stay.
pub const KEEP_AUTO: usize = 20;

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextRow {
    pub id: String,
    pub kind: ContextKind,
    pub title: String,
    pub detail: String,
    pub pinned: bool,
    /// The task's state, for a task.
    pub mark: Option<StateMark>,
    /// The artefact's tag, for an artefact.
    pub tag: String,
    /// Whether there is a task or an artefact to open.
    pub opens: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointRow {
    pub id: String,
    pub name: String,
    /// "Today, 12:15 PM, 2 things".
    pub detail: String,
}

/// The whole list, for one chat or channel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContextPage {
    pub pinned: Vec<ContextRow>,
    /// Newest first.
    pub talk: Vec<ContextRow>,
    pub checkpoints: Vec<CheckpointRow>,
    /// The line over the buttons.
    pub about: String,
    /// What the empty Pinned part says.
    pub pin_hint: String,
}

pub fn page(ws: &Workspace, channel_id: &str, now: Millis, zone: &Zone) -> ContextPage {
    let Some(c) = ws.channel(channel_id) else {
        return ContextPage::default();
    };
    let (pinned, mut talk): (Vec<_>, Vec<_>) = c
        .context
        .items
        .iter()
        .map(|i| row(ws, i))
        .partition(|r| r.pinned);
    talk.reverse();
    ContextPage {
        about: if talk.is_empty() {
            "This is a clean slate. Pinned things and instructions are all the agent has."
        } else {
            "Start fresh clears “This conversation”. Pinned things and your messages stay."
        }
        .into(),
        pin_hint: format!(
            "Pin {} and it stays when you start fresh.",
            if c.chat {
                "an answer or an artefact"
            } else {
                "an answer, a task or an artefact"
            }
        ),
        pinned,
        talk,
        checkpoints: c
            .context
            .checkpoints
            .iter()
            .map(|p| CheckpointRow {
                id: p.id.clone(),
                name: p.name.clone(),
                detail: format!(
                    "{}, {}",
                    moment_label(p.at, now, zone),
                    count_of(p.items.len(), "thing", "things")
                ),
            })
            .collect(),
    }
}

fn row(ws: &Workspace, i: &ContextItem) -> ContextRow {
    let mut r = ContextRow {
        id: i.id.clone(),
        kind: i.kind,
        title: i.title.clone(),
        detail: i.note.clone(),
        pinned: i.pinned,
        mark: None,
        tag: String::new(),
        opens: false,
    };
    match i.kind {
        ContextKind::Talk => {
            if r.detail.is_empty() {
                r.detail = "No answer yet".into();
            }
        }
        ContextKind::Task => {
            if let Some(t) = ws.task(&i.id) {
                r.title = t.title.clone();
                r.detail = board::line(ws, t);
                r.mark = Some(board::mark(t));
                r.opens = true;
            }
        }
        ContextKind::Artefact => {
            r.detail = "Artefact".into();
            if let Some(a) = ws.artefact(&i.id) {
                r.title = crate::document::file_name(&a.path);
                r.tag = artefacts::tag(&a.path);
                r.opens = a.removed_at.is_none();
            }
        }
    }
    r
}

/// "Remembers 3 things, 1 pinned", or "Clean slate".
pub fn line(c: &Context) -> String {
    match (c.items.len(), c.pinned()) {
        (0, _) => "Clean slate".into(),
        (n, 0) => format!("Remembers {}", count_of(n, "thing", "things")),
        (n, p) => format!("Remembers {}, {p} pinned", count_of(n, "thing", "things")),
    }
}

/// The message of the person that `answer` answers: the last thing they said before it.
pub fn question_of<'a>(list: &'a [Message], answer: &str) -> Option<&'a Message> {
    let i = list.iter().position(|m| m.id == answer)?;
    list[..i]
        .iter()
        .rev()
        .take_while(|m| !matches!(m.note, Some(hoomate_protocol::Note::Fresh { .. })))
        .find(|m| m.author == Author::You)
}

/// Whether `text` is one of the ways to say "start fresh" in the box.
pub fn asks_fresh(text: &str) -> bool {
    let t = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    matches!(
        t.as_str(),
        "/new" | "/fresh" | "start fresh" | "clean slate" | "clear context" | "clear the context"
    )
}

/// `/checkpoint` with its name, which may be empty.
pub fn asks_checkpoint(text: &str) -> Option<&str> {
    let rest = text.trim().strip_prefix("/checkpoint")?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

// ---- how it changes (the host) ----------------------------------------------------------

/// Adds something, or brings it up to date where it is; keeps at most [`KEEP_ITEMS`].
pub fn add(c: &mut Context, item: ContextItem) {
    match c.items.iter_mut().find(|i| i.id == item.id) {
        Some(i) => {
            i.title = item.title;
            if !item.note.is_empty() {
                i.note = item.note;
            }
        }
        None => c.items.push(item),
    }
    while c.items.len() > KEEP_ITEMS {
        match c.items.iter().position(|i| !i.pinned) {
            Some(i) => c.items.remove(i),
            None => break,
        };
    }
}

/// A thing the person can put in the context by hand, read from the workspace.
pub fn item_for(
    ws: &Workspace,
    channel_id: &str,
    kind: ContextKind,
    id: &str,
) -> Option<ContextItem> {
    let (title, note, at) = match kind {
        ContextKind::Talk => {
            let list = ws.messages(&Place::Channel(channel_id.into()));
            let i = list.iter().position(|m| m.id == id)?;
            let answer = list[i + 1..]
                .iter()
                .take_while(|m| m.author != Author::You)
                .find(|m| m.author == Author::Coordinator);
            (
                short(&list[i].text, 90),
                answer.map(|a| short(&a.text, 160)).unwrap_or_default(),
                list[i].at,
            )
        }
        ContextKind::Task => {
            let t = ws.task(id)?;
            (t.title.clone(), String::new(), t.created_at)
        }
        ContextKind::Artefact => {
            let a = ws.artefact(id)?;
            (crate::document::file_name(&a.path), String::new(), a.at)
        }
    };
    Some(ContextItem {
        id: id.into(),
        kind,
        title,
        note,
        at,
        pinned: false,
    })
}

/// A checkpoint of what is there now, newest first. Without a name it takes the last thing's.
pub fn checkpoint(c: &mut Context, id: String, name: &str, auto: bool, at: Millis) -> Checkpoint {
    let name = name.trim();
    let name = if name.is_empty() {
        c.items
            .iter()
            .rev()
            .find(|i| !i.pinned)
            .or(c.items.last())
            .map(|i| short(&i.title, 38))
            .unwrap_or_else(|| "Empty".into())
    } else {
        short(name, 60)
    };
    let p = Checkpoint {
        id,
        name,
        at,
        auto,
        items: c.items.clone(),
    };
    c.checkpoints.insert(0, p.clone());
    let mut autos = 0;
    c.checkpoints.retain(|p| {
        autos += usize::from(p.auto);
        !p.auto || autos <= KEEP_AUTO
    });
    p
}

/// `text` on one line, cut at a word near `max` characters.
pub fn short(text: &str, max: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        return one;
    }
    let head: String = one.chars().take(max.saturating_sub(1)).collect();
    let at = head
        .rfind(' ')
        .filter(|i| *i > head.len() / 2)
        .unwrap_or(head.len());
    format!(
        "{}…",
        head[..at].trim_end_matches([',', '.', ';', ':', ' '])
    )
}

/// What a new session is told of the things it is to remember, oldest first: the words said, the
/// tasks and how they ended, the artefacts and where they are. Empty when there is nothing.
pub fn hand_over(ws: &Workspace, items: &[ContextItem]) -> String {
    let mut out = String::new();
    for i in items {
        match i.kind {
            ContextKind::Talk => {
                // A chat that carries on from another one has its words there.
                let found = ws.all_messages().find_map(|(place, list)| {
                    let at = list.iter().position(|m| m.id == i.id)?;
                    matches!(place, Place::Channel(_)).then_some(&list[at..])
                });
                let Some(said) = found else {
                    out.push_str(&format!("The person: {}\nYou: {}\n\n", i.title, i.note));
                    continue;
                };
                out.push_str(&format!("The person: {}\n", part(&said[0].text)));
                for m in said[1..]
                    .iter()
                    .take_while(|m| m.author != Author::You)
                    .filter(|m| m.author == Author::Coordinator && m.item.is_none())
                {
                    out.push_str(&format!("You: {}\n", part(&m.text)));
                    for d in &m.documents {
                        out.push_str(&format!("(You wrote {})\n", d.path));
                    }
                }
                out.push('\n');
            }
            ContextKind::Task => {
                if let Some(t) = ws.task(&i.id) {
                    out.push_str(&format!(
                        "Task [{}] {} ({}): {}\n\n",
                        t.id,
                        t.title,
                        t.state.label(),
                        part(&board::line(ws, t))
                    ));
                }
            }
            ContextKind::Artefact => {
                if let Some(a) = ws.artefact(&i.id).filter(|a| a.removed_at.is_none()) {
                    out.push_str(&format!(
                        "The file {}. Read it when you need it.\n\n",
                        artefacts::full_path(ws, a)
                    ));
                }
            }
        }
    }
    if out.is_empty() {
        return out;
    }
    format!(
        "This is what you remember from before in this conversation. The person can see and \
         change this list. Do not answer it; it is here so you know it.\n\n{}",
        out.trim_end()
    )
}

/// The most of one message a new session is told.
fn part(text: &str) -> String {
    const MAX: usize = 4000;
    if text.chars().count() <= MAX {
        return text.trim().to_string();
    }
    let head: String = text.chars().take(MAX).collect();
    format!("{}…", head.trim_end())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::artefacts::tests::artefact;
    use crate::workspace::tests::sample;
    use hoomate_protocol::{Change, Note};

    pub(crate) fn said(ws: &mut Workspace, id: &str, author: Author, text: &str) {
        ws.apply_unchecked(Change::Message {
            place: Place::Channel("garden".into()),
            message: Message {
                id: id.into(),
                author,
                text: text.into(),
                at: 1,
                ..Default::default()
            },
        });
    }

    fn talk(id: &str, pinned: bool) -> ContextItem {
        ContextItem {
            id: id.into(),
            kind: ContextKind::Talk,
            title: format!("About {id}"),
            note: String::new(),
            at: 0,
            pinned,
        }
    }

    #[test]
    fn the_page_splits_pinned_from_the_conversation() {
        let mut ws = sample();
        ws.apply_unchecked(Change::Artefact {
            artefact: artefact("a1", "garden", "plan.md", 1),
        });
        let mut c = ws.channel("garden").unwrap().clone();
        add(&mut c.context, talk("m1", true));
        add(&mut c.context, talk("m2", false));
        for (id, kind) in [("t1", ContextKind::Task), ("a1", ContextKind::Artefact)] {
            let item = item_for(&ws, "garden", kind, id).unwrap();
            add(&mut c.context, item);
        }
        checkpoint(&mut c.context, "k1".into(), "", true, 0);
        assert_eq!(line(&c.context), "Remembers 4 things, 1 pinned");
        ws.apply_unchecked(Change::Channel { channel: c });
        let p = page(&ws, "garden", 0, &Zone::utc());
        assert_eq!(p.pinned.len(), 1);
        let ids: Vec<&str> = p.talk.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["a1", "t1", "m2"], "newest first");
        assert_eq!(p.talk[0].tag, "MD");
        assert_eq!(p.talk[1].mark, Some(StateMark::Working));
        assert_eq!(p.checkpoints[0].name, "plan.md");
        assert_eq!(p.checkpoints[0].detail, "Today, 12:00 AM, 4 things");
        assert_eq!(line(&Context::default()), "Clean slate");
    }

    #[test]
    fn a_line_can_be_read_back_from_the_messages() {
        let mut ws = sample();
        said(&mut ws, "m1", Author::You, "What does the stay cost?");
        said(&mut ws, "m2", Author::Coordinator, "9600 for two nights.");
        said(&mut ws, "m3", Author::You, "Thanks");
        let i = item_for(&ws, "garden", ContextKind::Talk, "m1").unwrap();
        assert_eq!(
            (i.title.as_str(), i.note.as_str()),
            ("What does the stay cost?", "9600 for two nights.")
        );
        let list = ws.messages(&Place::Channel("garden".into()));
        assert_eq!(question_of(list, "m2").unwrap().id, "m1");
        assert_eq!(item_for(&ws, "garden", ContextKind::Talk, "gone"), None);
        let told = hand_over(&ws, &[i]);
        assert!(told.contains("The person: What does the stay cost?\nYou: 9600"));
        assert!(!told.contains("Thanks"));
        assert_eq!(hand_over(&ws, &[]), "");
    }

    #[test]
    fn an_answer_after_a_fresh_start_belongs_to_nothing_above_it() {
        let mut ws = sample();
        said(&mut ws, "m1", Author::You, "One");
        ws.apply_unchecked(Change::Message {
            place: Place::Channel("garden".into()),
            message: Message {
                id: "f".into(),
                note: Some(Note::Fresh {
                    checkpoint_id: None,
                    back: None,
                    kept: 0,
                }),
                ..Default::default()
            },
        });
        said(&mut ws, "m2", Author::Coordinator, "Hello");
        let list = ws.messages(&Place::Channel("garden".into()));
        assert_eq!(question_of(list, "m2"), None);
    }

    #[test]
    fn the_box_takes_the_words_for_a_fresh_start() {
        assert!(asks_fresh("/fresh") && asks_fresh("Start fresh.") && asks_fresh(" /new "));
        assert!(!asks_fresh("start fresh with the garden"));
        assert_eq!(
            asks_checkpoint("/checkpoint Before the move"),
            Some("Before the move")
        );
        assert_eq!(asks_checkpoint("/checkpoint"), Some(""));
        assert_eq!(asks_checkpoint("/checkpoints"), None);
    }

    #[test]
    fn limits_drop_the_oldest_that_is_not_pinned() {
        let mut c = Context::default();
        add(&mut c, talk("keep", true));
        for i in 0..KEEP_ITEMS + 5 {
            add(&mut c, talk(&format!("m{i}"), false));
        }
        assert_eq!(c.items.len(), KEEP_ITEMS);
        assert_eq!(c.items[0].id, "keep");
        checkpoint(&mut c, "mine".into(), "Mine", false, 0);
        for i in 0..KEEP_AUTO + 3 {
            checkpoint(&mut c, format!("k{i}"), "", true, 0);
        }
        assert_eq!(c.checkpoints.len(), KEEP_AUTO + 1);
        assert!(c.checkpoints.iter().any(|p| p.id == "mine"));
    }
}

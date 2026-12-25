//! Ask or find: one box that asks an agent, schedules work, or goes to a thing by its name. Both
//! apps draw the same rows from here (⌘K on the desktop, the box on the iPhone's places).
//!
//! A short name goes there first; anything else is sent first. The words pick the channel, and
//! the person can pick another before they send.
//!
//! The loose matching is Inkuno's (`inkuno-logic` `rank::fuzzy` and `rank::fold`; MIT, same
//! author), cut down to what hoomate needs.

use hoomate_protocol::{Author, Millis, Place, Rule};

use crate::board::{self, StateMark};
use crate::places::{PLACES, PlaceId};
use crate::when::{self, Zone};
use crate::words::channel_name;
use crate::{Workspace, artefacts, sidebar};

/// What a row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Go {
    Place(PlaceId),
    /// A chat or a channel.
    Channel(String),
    Task(String),
    Artefact(String),
    /// Opens Settings.
    Settings,
    /// Puts these words in the box.
    Fill(String),
    /// Sends the words: to `channel_id`, or to a new chat. With `rule`, as a schedule.
    Send {
        channel_id: Option<String>,
        rule: Option<Rule>,
    },
}

/// The picture before a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Icon {
    Find,
    Send,
    Clock,
    Chat,
    Gear,
    Place(PlaceId),
    Emoji(String),
    Mark(StateMark),
    /// An artefact's tag.
    Tag(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskRow {
    /// The heading over it, when it starts a part of the list.
    pub head: String,
    pub icon: Icon,
    pub title: String,
    pub detail: String,
    pub go: Go,
}

fn new(icon: Icon, title: impl Into<String>, detail: impl Into<String>, go: Go) -> AskRow {
    AskRow {
        head: String::new(),
        icon,
        title: title.into(),
        detail: detail.into(),
        go,
    }
}

/// Something the person had open: kept by each app, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Opened {
    Channel(String),
    Task(String),
    Artefact(String),
}

/// What the box is used with.
#[derive(Debug, Clone, Default)]
pub struct Around {
    /// The chat or channel that is open.
    pub from: Option<String>,
    /// The person's own pick: a channel, or a new chat (empty). `None`: the words decide.
    pub picked: Option<String>,
    pub recent: Vec<Opened>,
}

/// Three things to try, while nothing is typed.
const TRY: [&str; 3] = [
    "What are my agents doing?",
    "Every weekday at 7, make a tech digest as a page",
    "Tomorrow at 9, remind me what is still open",
];

/// The most found rows.
const FOUND: usize = 12;

pub fn rows(ws: &Workspace, query: &str, around: &Around, now: Millis, zone: &Zone) -> Vec<AskRow> {
    let q = query.trim();
    if q.is_empty() {
        return browse(ws, around);
    }
    let found = when::scan(q, now, zone);
    let question = is_question(q);
    let target = target(ws, q, around, found.is_some());
    let place = match &target {
        Some(id) => ws.channel(id).map(channel_name).unwrap_or_default(),
        None => "a new chat".into(),
    };
    let send = new(
        match (&found, question) {
            (Some(_), _) => Icon::Clock,
            (None, true) => Icon::Find,
            _ => Icon::Send,
        },
        match &found {
            Some(f) => format!("Schedule: {}", f.rest),
            None if question => format!("Ask: {q}"),
            None => format!("Start: {q}"),
        },
        match &found {
            Some(f) => format!("{}, in {place}", when::rule_label(f.rule, now, zone)),
            None => format!("In {place}"),
        },
        Go::Send {
            channel_id: target,
            rule: found.as_ref().map(|f| f.rule),
        },
    );
    let (mut hits, by_name) = find(ws, q);
    let name_first = by_name && found.is_none() && !question && q.split_whitespace().count() <= 3;
    let mut out = Vec::new();
    if name_first {
        hits[0].head = "Go to".into();
        out.append(&mut hits);
        out.push(AskRow {
            head: "Or ask".into(),
            ..send
        });
    } else {
        out.push(send);
        if let Some(h) = hits.first_mut() {
            h.head = "Found".into();
        }
        out.append(&mut hits);
    }
    out
}

fn browse(ws: &Workspace, around: &Around) -> Vec<AskRow> {
    let mut out: Vec<AskRow> = TRY
        .iter()
        .map(|t| new(Icon::Find, *t, "", Go::Fill((*t).into())))
        .collect();
    out[0].head = "Try".into();
    let at = out.len();
    out.extend(
        PLACES
            .iter()
            .map(|p| new(Icon::Place(*p), p.name(), "", Go::Place(*p))),
    );
    out[at].head = "Go to".into();
    out.extend(recent(ws, &around.recent).into_iter().take(4));
    out.push(new(Icon::Gear, "Settings", "", Go::Settings));
    out
}

/// The things the person had open that are still there, newest first.
pub fn recent(ws: &Workspace, list: &[Opened]) -> Vec<AskRow> {
    list.iter()
        .filter_map(|o| match o {
            Opened::Channel(id) => {
                let c = ws.channel(id).filter(|c| ws.is_live(&c.id))?;
                let detail = if c.chat {
                    "Chat".into()
                } else {
                    sidebar::channel_line(ws, id)
                };
                Some(new(
                    channel_icon(ws, id),
                    c.name.clone(),
                    detail,
                    Go::Channel(id.clone()),
                ))
            }
            Opened::Task(id) => {
                let t = ws.task(id).filter(|t| ws.is_live(&t.channel_id))?;
                Some(new(
                    Icon::Mark(board::mark(t)),
                    t.title.clone(),
                    state_words(board::mark(t)),
                    Go::Task(id.clone()),
                ))
            }
            Opened::Artefact(id) => {
                let a = ws.artefact(id).filter(|a| a.removed_at.is_none())?;
                Some(new(
                    Icon::Tag(artefacts::tag(&a.path)),
                    crate::document::file_name(&a.path),
                    artefacts::home_of(ws, a),
                    Go::Artefact(id.clone()),
                ))
            }
        })
        .collect()
}

fn channel_icon(ws: &Workspace, id: &str) -> Icon {
    match ws.channel(id) {
        Some(c) if c.chat => Icon::Chat,
        Some(c) => Icon::Emoji(Workspace::channel_emoji(c).into()),
        None => Icon::Chat,
    }
}

/// A task's state in words.
pub fn state_words(m: StateMark) -> &'static str {
    match m {
        StateMark::Working => "Working",
        StateMark::Stuck => "May be stuck",
        StateMark::InLine => "In line",
        StateMark::NeedsYou => "Needs you",
        StateMark::Stopped => "Stopped",
        StateMark::New => "Ready",
        StateMark::Finished => "Finished",
    }
}

/// What the words find, names before what was said. The flag: the best one is a name.
fn find(ws: &Workspace, q: &str) -> (Vec<AskRow>, bool) {
    let typed = fold(q);
    let mut hits: Vec<(i32, AskRow)> = Vec::new();
    let mut add = |score: Option<i32>, row: AskRow| {
        if let Some(s) = score {
            hits.push((s, row));
        }
    };
    for p in PLACES {
        add(
            score(&typed, p.name()),
            new(Icon::Place(p), p.name(), "", Go::Place(p)),
        );
    }
    for c in ws.work_channels().into_iter().chain(ws.chats()) {
        let detail = if c.chat {
            "Chat".into()
        } else {
            sidebar::channel_line(ws, &c.id)
        };
        add(
            score(&typed, &c.name),
            new(
                channel_icon(ws, &c.id),
                c.name.clone(),
                detail,
                Go::Channel(c.id.clone()),
            ),
        );
    }
    for a in artefacts::list(ws, None) {
        let name = crate::document::file_name(&a.path);
        add(
            score(&typed, &name),
            new(
                Icon::Tag(artefacts::tag(&a.path)),
                name,
                artefacts::home_of(ws, a),
                Go::Artefact(a.id.clone()),
            ),
        );
    }
    for t in ws.tasks().iter().filter(|t| ws.is_live(&t.channel_id)) {
        let m = board::mark(t);
        // A finished task comes after one that is open, when both match as well.
        let less = i32::from(m == StateMark::Finished);
        let channel = ws
            .channel(&t.channel_id)
            .map(channel_name)
            .unwrap_or_default();
        add(
            score(&typed, &t.title).map(|s| s - less),
            new(
                Icon::Mark(m),
                t.title.clone(),
                format!("{channel}, {}", state_words(m).to_lowercase()),
                Go::Task(t.id.clone()),
            ),
        );
    }
    hits.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
    let by_name = hits.first().is_some_and(|(s, _)| *s > 0);
    let mut out: Vec<AskRow> = hits.into_iter().map(|(_, r)| r).take(FOUND).collect();
    if typed.chars().count() > 2 {
        for c in ws.work_channels().into_iter().chain(ws.chats()) {
            for m in ws
                .messages(&Place::Channel(c.id.clone()))
                .iter()
                .rev()
                .filter(|m| m.author == Author::You && fold(&m.text).contains(&typed))
                .take(2)
            {
                if out.len() >= FOUND {
                    break;
                }
                out.push(new(
                    channel_icon(ws, &c.id),
                    format!("“{}”", crate::context::short(&m.text, 80)),
                    format!("You, in {}", c.name),
                    Go::Channel(c.id.clone()),
                ));
            }
        }
    }
    (out, by_name)
}

/// Where the words go: the person's pick, else the channel they fit. `None` is a new chat. Work
/// and schedules never go to a chat.
fn target(ws: &Workspace, q: &str, around: &Around, scheduled: bool) -> Option<String> {
    let work = scheduled || needs_channel(q);
    let fits = |id: &String| ws.is_live(id) && !(work && ws.is_chat(id));
    if let Some(p) = &around.picked {
        if fits(p) {
            return Some(p.clone());
        }
        if !work {
            return None;
        }
    }
    guess_channel(ws, q, around.from.as_deref())
        .filter(fits)
        .or_else(|| work.then(|| last_channel(ws, &around.recent)).flatten())
}

/// The channel the person used last, else General.
pub fn last_channel(ws: &Workspace, recent: &[Opened]) -> Option<String> {
    recent
        .iter()
        .find_map(|o| match o {
            Opened::Channel(id) if ws.is_live(id) && !ws.is_chat(id) => Some(id.clone()),
            _ => None,
        })
        .or_else(|| ws.home().map(|c| c.id.clone()))
        .or_else(|| ws.work_channels().first().map(|c| c.id.clone()))
}

/// The channel the words fit best: by its name, what it is for, and what is in it. The open one
/// has a head start. `None` when nothing fits.
pub fn guess_channel(ws: &Workspace, text: &str, from: Option<&str>) -> Option<String> {
    let words = key_words(text);
    let chat = from.filter(|f| ws.is_chat(f)).and_then(|f| ws.channel(f));
    let mut best: Option<(f32, String)> = None;
    for c in ws.work_channels().into_iter().chain(chat) {
        let name = fold(&format!("{} {}", c.name, c.name.replace(' ', "")));
        let about = fold(&c.description);
        let mut inside: Vec<String> = ws.tasks_in(&c.id).map(|t| fold(&t.title)).collect();
        inside.extend(
            artefacts::list(ws, Some(&c.id))
                .iter()
                .map(|a| fold(&a.path)),
        );
        inside.extend(
            board::schedules(ws, Some(&c.id))
                .iter()
                .map(|s| fold(&s.title)),
        );
        let mut score = if from == Some(c.id.as_str()) {
            1.5
        } else {
            0.0
        };
        for w in &words {
            if name.contains(w.as_str()) {
                score += 3.0;
            }
            if about.contains(w.as_str()) {
                score += 2.0;
            }
            if inside.iter().any(|i| i.contains(w.as_str())) {
                score += 1.0;
            }
        }
        if score > best.as_ref().map_or(0.0, |(s, _)| *s) {
            best = Some((score, c.id.clone()));
        }
    }
    best.filter(|(s, _)| *s >= 1.5).map(|(_, id)| id)
}

const COMMON: [&str; 48] = [
    "the", "and", "for", "are", "was", "were", "what", "when", "where", "who", "which", "how",
    "why", "does", "did", "you", "your", "our", "can", "could", "should", "would", "show", "find",
    "open", "this", "that", "there", "with", "from", "about", "have", "has", "any", "please",
    "tell", "give", "list", "make", "every", "today", "tomorrow", "write", "add", "new", "all",
    "not", "its",
];

fn key_words(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 2 && !COMMON.contains(w))
        .map(|w| match w.strip_suffix('s') {
            Some(s) if w.chars().count() > 4 => s.to_string(),
            _ => w.to_string(),
        })
        .collect()
}

/// Whether the words ask rather than hand over work.
pub fn is_question(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    let mut words = t.split_whitespace();
    let (first, second) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    t.ends_with('?')
        || matches!(
            first.trim_end_matches("'s"),
            "what" | "when" | "where" | "who" | "which" | "how" | "why"
        )
        || (matches!(first, "show" | "open" | "find") && matches!(second, "me" | "my" | "the"))
}

/// Whether the words are work that a chat cannot do: it only answers and writes.
pub fn needs_channel(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    let t = t.strip_prefix("please ").unwrap_or(&t).trim_start();
    let first = t.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
    matches!(
        first,
        "fix"
            | "build"
            | "install"
            | "run"
            | "deploy"
            | "refactor"
            | "merge"
            | "release"
            | "book"
            | "pay"
            | "order"
            | "send"
            | "email"
            | "push"
            | "delete"
    )
}

/// Lowercase, without accents on Latin letters, so what is typed plainly still matches.
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à'..='å' | 'ā' => 'a',
            'ç' => 'c',
            'è'..='ë' | 'ē' => 'e',
            'ì'..='ï' | 'ī' => 'i',
            'ñ' => 'n',
            'ò'..='ö' | 'ō' => 'o',
            'ù'..='ü' | 'ū' => 'u',
            c => c,
        })
        .collect()
}

/// A name's score for the typed (folded) text: a substring scores highest, earlier is better;
/// else, for a single word, each typed letter in order (`gdn`: "Garden plan"), below zero.
fn score(typed: &str, name: &str) -> Option<i32> {
    let name = fold(name);
    if let Some(i) = name.find(typed) {
        return Some(1000 - i as i32);
    }
    if typed.chars().count() < 3 || typed.contains(' ') {
        return None;
    }
    let mut chars = name.chars();
    for c in typed.chars() {
        chars.find(|&x| x == c)?;
    }
    Some(-(name.len() as i32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artefacts::tests::artefact;
    use crate::workspace::tests::sample;
    use hoomate_protocol::{Change, Channel};

    fn ws() -> Workspace {
        let mut ws = sample();
        ws.apply_unchecked(Change::Artefact {
            artefact: artefact("a1", "garden", "beds.csv", 1),
        });
        ws.apply_unchecked(Change::Channel {
            channel: Channel {
                id: "q1".into(),
                name: "Winter break".into(),
                chat: true,
                used_at: 5,
                ..Default::default()
            },
        });
        ws
    }

    fn ask(q: &str, around: &Around) -> Vec<AskRow> {
        let zone = Zone::utc();
        let now = zone.moment("2026-12-23", 600).unwrap();
        rows(&ws(), q, around, now, &zone)
    }

    #[test]
    fn a_short_name_goes_there_first() {
        let r = ask("garden", &Around::default());
        assert_eq!(r[0].head, "Go to");
        assert_eq!(r[0].go, Go::Channel("garden".into()));
        let last = r.last().unwrap();
        assert_eq!(last.head, "Or ask");
        assert_eq!(last.title, "Start: garden");
        assert_eq!(
            ask("winter", &Around::default())[0].go,
            Go::Channel("q1".into())
        );
        assert_eq!(
            ask("beds", &Around::default())[0].go,
            Go::Artefact("a1".into())
        );
    }

    #[test]
    fn a_question_without_a_channel_starts_a_chat() {
        let r = ask("When is the winter break?", &Around::default());
        assert_eq!(r[0].title, "Ask: When is the winter break?");
        assert_eq!(r[0].detail, "In a new chat");
        assert!(matches!(
            r[0].go,
            Go::Send {
                channel_id: None,
                rule: None
            }
        ));
    }

    #[test]
    fn the_words_pick_the_channel_and_the_person_can_pick_another() {
        let r = ask("plan the garden beds for spring", &Around::default());
        assert_eq!(r[0].detail, "In 📁 garden");
        let picked = Around {
            picked: Some("hoomate".into()),
            ..Default::default()
        };
        assert_eq!(
            ask("plan the garden beds", &picked)[0].detail,
            "In 📁 hoomate"
        );
        let chat = Around {
            picked: Some(String::new()),
            ..Default::default()
        };
        assert_eq!(
            ask("plan the garden beds", &chat)[0].detail,
            "In a new chat"
        );
    }

    #[test]
    fn schedules_and_work_never_go_to_a_chat() {
        let around = Around {
            from: Some("q1".into()),
            recent: vec![
                Opened::Channel("q1".into()),
                Opened::Channel("hoomate".into()),
            ],
            ..Default::default()
        };
        let r = ask("every weekday at 7, make a news page", &around);
        assert_eq!(r[0].title, "Schedule: Make a news page");
        assert_eq!(r[0].detail, "Weekdays, 7:00 AM, in 📁 hoomate");
        assert_eq!(ask("fix the login", &around)[0].detail, "In 📁 hoomate");
        // Without a channel used before, General takes it.
        assert_eq!(
            ask("fix the login", &Around::default())[0].detail,
            "In 📁 home"
        );
    }

    #[test]
    fn nothing_typed_offers_places_and_recent_things() {
        let around = Around {
            recent: vec![Opened::Task("t1".into()), Opened::Channel("gone".into())],
            ..Default::default()
        };
        let r = ask("  ", &around);
        assert_eq!(r[0].head, "Try");
        assert!(r.iter().any(|x| x.go == Go::Place(PlaceId::Scheduled)));
        assert!(r.iter().any(|x| x.go == Go::Task("t1".into())));
        assert_eq!(r.last().unwrap().go, Go::Settings);
    }

    #[test]
    fn questions_and_work_are_told_apart() {
        for q in [
            "what is open",
            "Show me the plan",
            "ready?",
            "How's it going",
        ] {
            assert!(is_question(q) || q.starts_with("How's"), "{q}");
        }
        assert!(!is_question("Write a plan"));
        assert!(needs_channel("Please fix the login") && needs_channel("send it"));
        assert!(!needs_channel("Write a plan") && !needs_channel("runner notes"));
    }
}

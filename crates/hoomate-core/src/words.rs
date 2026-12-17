//! The words both apps show for the same thing: an item's head, who wrote a line, a task's row
//! line, the cards on a task, its colour, and the hints in the reply fields.
//!
//! The desktop draws these with GPUI and the iPhone with SwiftUI (through `hoomate-ffi`), but
//! the words come from here, so the Mac and the iPhone never say different things.

use hoomate_protocol::{AskKind, Author, ItemKind, Task, TaskState};

use crate::{Workspace, feed};

/// The word after an agent's name on a task item: "🙋 Needs you", "✅ Done", "⏸️ Stopped".
/// Without emoji (Appearance › Use emoji for states off), the word alone. An ask already
/// answered (`settled`) says "Asked": it no longer needs the person.
pub fn item_word(kind: ItemKind, settled: bool, emoji: bool) -> &'static str {
    match (kind, emoji) {
        (ItemKind::Ask, true) if settled => "🙋 Asked",
        (ItemKind::Ask, false) if settled => "Asked",
        (ItemKind::Ask, true) => "🙋 Needs you",
        (ItemKind::Result, true) => "✅ Done",
        (ItemKind::Stop, true) => "⏸️ Stopped",
        (ItemKind::Ask, false) => "Needs you",
        (ItemKind::Result, false) => "Done",
        (ItemKind::Stop, false) => "Stopped",
    }
}

/// Who wrote a line of a task's conversation. Activity lines have no name.
pub fn author_name(author: Author) -> &'static str {
    match author {
        Author::You => "You",
        Author::Worker => "Worker",
        Author::Coordinator => "Channel agent",
        Author::Activity => "",
    }
}

/// A channel's emoji and name as both apps show them: 🏠 Home for the home channel.
fn emoji_and_name<'a>(ws: &'a Workspace, channel_id: &str) -> Option<(&'a str, &'a str)> {
    let c = ws.channel(channel_id)?;
    Some(if c.home {
        ("🏠", "Home")
    } else {
        (Workspace::channel_emoji(c), c.name.as_str())
    })
}

/// "Garden plan agent": the name on a channel agent's lines.
pub fn agent_name(ws: &Workspace, channel_id: &str) -> String {
    match emoji_and_name(ws, channel_id) {
        Some((_, name)) if !name.is_empty() => format!("{name} agent"),
        _ => "Channel agent".into(),
    }
}

/// "in 🌱 Garden plan": where a line in Home or Needs you comes from.
pub fn place_label(ws: &Workspace, channel_id: &str) -> String {
    emoji_and_name(ws, channel_id)
        .map(|(emoji, name)| format!("in {emoji} {name}"))
        .unwrap_or_default()
}

/// A group as the lists name it: its emoji, or 🗂️ when none is picked, then its name.
pub fn group_label(emoji: &str, name: &str) -> String {
    let e = if emoji.is_empty() { "🗂️" } else { emoji };
    format!("{e} {name}")
}

/// A channel as the lists name it: its emoji, or 📁 when none is picked, then its name.
pub fn channel_label(emoji: &str, name: &str) -> String {
    let e = if emoji.is_empty() { "📁" } else { emoji };
    format!("{e} {name}")
}

/// One line of folded tool activity, once unfolded: "✓ Ran the tests".
pub fn activity_line(text: &str) -> String {
    format!("✓ {text}")
}

/// What an empty feed says: Needs you, or a channel (Home included).
pub fn empty_feed(needs_you: bool) -> &'static str {
    if needs_you {
        "🎉 Nothing needs you right now."
    } else {
        "Nothing here yet. Ask something below. The agent answers, or starts a task."
    }
}

/// The empty Files list's title, and the line under it.
pub const EMPTY_FILES_TITLE: &str = "No files yet";
pub const EMPTY_FILES_DETAIL: &str = "Files you send and files the agents make show here.";

/// What the empty Files list says.
pub fn empty_files() -> &'static str {
    "No files yet. Files you send and files the agents make show here."
}

/// What the apps and the host say when they speak different protocol versions: no numbers, only
/// the advice to update the older one.
pub const VERSION_WORDS: &str =
    "This app and the host are different versions: update the older one.";

/// What a channel's message field says: "Message Garden plan…", or the reply hint once ↩ Reply
/// picked a task.
pub fn composer_hint(channel_name: &str, replying: bool) -> String {
    if replying {
        "Reply to the task…".into()
    } else {
        format!("Message {channel_name}…")
    }
}

/// What a task's reply field says, by where the task stands.
pub fn reply_hint(t: &Task) -> &'static str {
    match (&t.ask, t.state) {
        (Some(a), TaskState::NeedsYou) if a.kind == AskKind::Input => "Answer in your own words…",
        (_, TaskState::Done) => "Ask for a change (reopens the work)…",
        _ => "Message the worker directly…",
    }
}

/// The one line a task row shows after its title: what the task is on now.
pub fn task_line(t: &Task) -> String {
    if t.closed {
        return "Closed".into();
    }
    match t.state {
        TaskState::NeedsYou => t
            .ask
            .as_ref()
            .map(|a| a.question.clone())
            .unwrap_or_else(|| "Waiting for you".into()),
        TaskState::Stopped => t
            .failure
            .as_ref()
            .map(|f| format!("Failed: {f}"))
            .unwrap_or_else(|| "Stopped".into()),
        TaskState::Done if t.summary.is_empty() => "Done".into(),
        TaskState::Done => t.summary.clone(),
        TaskState::Working if t.queued => "Queued".into(),
        TaskState::Working => feed::checklist(t)
            .into_iter()
            .find(|(m, _)| *m == feed::Mark::Doing)
            .map(|(_, s)| format!("{s}…"))
            .unwrap_or_else(|| {
                if t.session.is_none() {
                    "Starting…".into()
                } else if !t.steps.is_empty() && t.steps.iter().all(|s| s.done) {
                    "Wrapping up…".into()
                } else {
                    "Working…".into()
                }
            }),
    }
}

/// "2/5", the steps done on a task row; `None` for a task with no plan.
pub fn steps_short(t: &Task) -> Option<String> {
    if t.steps.is_empty() {
        return None;
    }
    let done = t.steps.iter().filter(|s| s.done).count();
    Some(format!("{done}/{}", t.steps.len()))
}

/// The colour a task's state is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Closed, or stopped by the person: nothing to look at.
    Muted,
    /// Waits on the person (amber).
    NeedsYou,
    /// At work (the accent).
    Working,
    /// Stopped by a failure (red).
    Failed,
    /// Done, not yet closed (green).
    Done,
}

pub fn tone(t: &Task) -> Tone {
    match t.state {
        _ if t.closed => Tone::Muted,
        TaskState::NeedsYou => Tone::NeedsYou,
        TaskState::Working => Tone::Working,
        TaskState::Stopped if t.failure.is_some() => Tone::Failed,
        TaskState::Stopped => Tone::Muted,
        TaskState::Done => Tone::Done,
    }
}

/// The card at the top of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardKind {
    /// 🙋 Its ask, with the buttons or the answer field.
    Ask,
    /// ⏸️ Its stop, with Resume and Restart.
    Stop,
    /// ✅ Its result, with Close task (or Reopen once closed).
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCard {
    pub kind: CardKind,
    /// "🙋 Needs you", "⏸️ Stopped", "✅ Done · ready to review", "✅ Closed".
    pub title: &'static str,
    /// The stop's reason ("Failed: …", or what Resume does); empty otherwise.
    pub reason: String,
}

/// The card at the top of a task, or `None` while it works. A closed task that was stopped shows
/// none: Resume would bring back what the person put away.
pub fn task_card(t: &Task) -> Option<TaskCard> {
    match t.state {
        TaskState::NeedsYou if t.ask.is_some() => Some(TaskCard {
            kind: CardKind::Ask,
            title: "🙋 Needs you",
            reason: String::new(),
        }),
        TaskState::Stopped if !t.closed => Some(TaskCard {
            kind: CardKind::Stop,
            title: "⏸️ Stopped",
            reason: match &t.failure {
                Some(f) => format!("Failed: {f}"),
                None => "Resume picks up where it left off.".into(),
            },
        }),
        TaskState::Done => Some(TaskCard {
            kind: CardKind::Done,
            title: if t.closed {
                "✅ Closed"
            } else {
                "✅ Done · ready to review"
            },
            reason: String::new(),
        }),
        _ => None,
    }
}

/// Whether a task shows "Documents so far": the files its newest result made, while it is not
/// done (a done task shows them on its card).
pub fn shows_documents_so_far(t: &Task) -> bool {
    t.state != TaskState::Done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::{sample, task};
    use hoomate_protocol::{Ask, AskOption, OptionStyle, Step};

    fn ask(kind: AskKind) -> Ask {
        Ask {
            id: "a".into(),
            kind,
            question: "Which font?".into(),
            detail: String::new(),
            options: vec![AskOption {
                id: "x".into(),
                label: "X".into(),
                style: OptionStyle::Default,
            }],
        }
    }

    #[test]
    fn item_words_follow_the_emoji_setting() {
        assert_eq!(item_word(ItemKind::Ask, false, true), "🙋 Needs you");
        assert_eq!(item_word(ItemKind::Ask, true, false), "Asked");
        assert_eq!(item_word(ItemKind::Result, false, false), "Done");
        assert_eq!(item_word(ItemKind::Result, true, true), "✅ Done");
        assert_eq!(item_word(ItemKind::Stop, false, true), "⏸️ Stopped");
    }

    #[test]
    fn names_of_writers_and_agents() {
        assert_eq!(author_name(Author::Coordinator), "Channel agent");
        assert_eq!(author_name(Author::Activity), "");
        let ws = sample();
        assert_eq!(agent_name(&ws, "garden"), "garden agent");
        assert_eq!(place_label(&ws, "garden"), "in 📁 garden");
        assert_eq!(agent_name(&ws, "gone"), "Channel agent");
        assert_eq!(place_label(&ws, "gone"), "");
    }

    #[test]
    fn hints_by_where_the_task_stands() {
        let mut t = task("t", "c", TaskState::NeedsYou, 0);
        t.ask = Some(ask(AskKind::Input));
        assert_eq!(reply_hint(&t), "Answer in your own words…");
        t.ask = Some(ask(AskKind::Approval));
        assert_eq!(reply_hint(&t), "Message the worker directly…");
        t.state = TaskState::Done;
        assert_eq!(reply_hint(&t), "Ask for a change (reopens the work)…");
        assert_eq!(composer_hint("Garden", false), "Message Garden…");
        assert_eq!(composer_hint("Garden", true), "Reply to the task…");
    }

    #[test]
    fn a_task_rows_line_and_steps() {
        let mut t = task("t", "c", TaskState::Working, 0);
        assert_eq!(task_line(&t), "Starting…");
        assert_eq!(steps_short(&t), None);
        t.steps = vec![
            Step {
                text: "Pick seeds".into(),
                done: true,
            },
            Step {
                text: "Plant".into(),
                done: false,
            },
        ];
        assert_eq!(steps_short(&t).as_deref(), Some("1/2"));
        t.queued = true;
        assert_eq!(task_line(&t), "Queued");
        t.state = TaskState::Stopped;
        t.failure = Some("no network".into());
        assert_eq!(task_line(&t), "Failed: no network");
        t.closed = true;
        assert_eq!(task_line(&t), "Closed");
    }

    #[test]
    fn cards_and_tones() {
        let mut t = task("t", "c", TaskState::Working, 0);
        assert_eq!(task_card(&t), None);
        assert_eq!(tone(&t), Tone::Working);
        assert!(shows_documents_so_far(&t));
        t.state = TaskState::Stopped;
        let card = task_card(&t).unwrap();
        assert_eq!(card.kind, CardKind::Stop);
        assert!(card.reason.starts_with("Resume picks up"));
        assert_eq!(tone(&t), Tone::Muted);
        t.failure = Some("disk full".into());
        assert_eq!(task_card(&t).unwrap().reason, "Failed: disk full");
        assert_eq!(tone(&t), Tone::Failed);
        t.closed = true;
        assert_eq!(task_card(&t), None);
        t.state = TaskState::Done;
        assert_eq!(task_card(&t).unwrap().title, "✅ Closed");
        assert!(!shows_documents_so_far(&t));
        t.closed = false;
        assert_eq!(task_card(&t).unwrap().title, "✅ Done · ready to review");
        assert_eq!(tone(&t), Tone::Done);
        t.state = TaskState::NeedsYou;
        assert_eq!(task_card(&t), None);
        t.ask = Some(ask(AskKind::Approval));
        assert_eq!(task_card(&t).unwrap().kind, CardKind::Ask);
    }

    #[test]
    fn labels_fall_back_to_the_list_emoji() {
        assert_eq!(group_label("", "Home"), "🗂️ Home");
        assert_eq!(channel_label("", "garden"), "📁 garden");
        assert_eq!(channel_label("🌱", "garden"), "🌱 garden");
    }
}

/// "Earlier plans · 2": the folded line over a task's earlier to-do lists, or None without any.
/// It starts folded, and folds again once the current list is done.
pub fn earlier_plans(t: &hoomate_protocol::Task) -> Option<String> {
    match t.past_plans.len() {
        0 => None,
        1 => Some("Earlier plan · 1".into()),
        n => Some(format!("Earlier plans · {n}")),
    }
}

/// "3 of 4 done": a finished or earlier list in a few words.
pub fn plan_done(steps: &[hoomate_protocol::Step]) -> String {
    let done = steps.iter().filter(|s| s.done).count();
    format!("{done} of {} done", steps.len())
}

#[cfg(test)]
mod plan_words {
    use super::*;
    use hoomate_protocol::Step;

    #[test]
    fn earlier_plans_count() {
        let mut t =
            crate::workspace::tests::task("t", "c", hoomate_protocol::TaskState::Working, 0);
        assert_eq!(earlier_plans(&t), None);
        let s = |done| Step {
            text: "a".into(),
            done,
        };
        t.past_plans = vec![vec![s(true), s(false)]];
        assert_eq!(earlier_plans(&t).as_deref(), Some("Earlier plan · 1"));
        t.past_plans.push(vec![s(true)]);
        assert_eq!(earlier_plans(&t).as_deref(), Some("Earlier plans · 2"));
        assert_eq!(plan_done(&t.past_plans[0]), "1 of 2 done");
    }
}

#[cfg(test)]
mod version_words {
    use super::*;

    #[test]
    fn version_words_carry_no_numbers() {
        assert!(!VERSION_WORDS.chars().any(|c| c.is_ascii_digit()));
        assert!(VERSION_WORDS.ends_with("update the older one."));
    }
}

#[cfg(test)]
mod empty_files_words {
    use super::*;

    #[test]
    fn the_title_and_the_line_make_the_empty_files_words() {
        assert_eq!(
            empty_files(),
            format!("{EMPTY_FILES_TITLE}. {EMPTY_FILES_DETAIL}")
        );
    }
}

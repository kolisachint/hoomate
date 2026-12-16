//! What the person sees of the agents' work. Settings › Agents › "Show" picks one of two:
//!
//! - **Final answer** (the default): each turn's last words, without code or commands. The
//!   agents' in-between messages, the task's activity lines ("Ran cargo test") and the steps
//!   posted to the channel stay out.
//! - **Every step**: everything, as the agents wrote it.
//!
//! Both apps go through these functions, so the Mac and the iPhone show the same thing.

use std::borrow::Cow;

use hoomate_protocol::{Author, Message, PostToChannel};

use crate::Workspace;

/// The line that stands in for code the person does not see.
pub const CODE_LEFT_OUT: &str = "Code left out. Turn on Every step in Settings to see it.";

/// Whether the person sees every step, not only final answers.
pub fn every_step(ws: &Workspace) -> bool {
    ws.settings.agents.post == PostToChannel::Everything
}

/// A message's text as the person sees it: an agent's words lose their code and commands
/// unless the person asked for every step.
pub fn text<'a>(ws: &Workspace, m: &'a Message) -> Cow<'a, str> {
    match m.author {
        Author::Coordinator | Author::Worker if !every_step(ws) => without_code(&m.text),
        _ => Cow::Borrowed(&m.text),
    }
}

/// `text` without its code: each fenced block (``` or ~~~, closed or not) becomes one line of
/// [`CODE_LEFT_OUT`], and a line that is a shell prompt ("$ cargo test") goes. Inline `names`
/// stay: they are words, not code to run.
pub fn without_code(text: &str) -> Cow<'_, str> {
    let fenced = |l: &str| {
        let t = l.trim_start();
        t.starts_with("```") || t.starts_with("~~~")
    };
    let prompt = |l: &str| {
        let t = l.trim_start();
        t.starts_with("$ ") || t == "$"
    };
    if !text.lines().any(|l| fenced(l) || prompt(l)) {
        return Cow::Borrowed(text);
    }
    let mut out: Vec<&str> = Vec::new();
    let mut fence: Option<&str> = None;
    for line in text.lines() {
        let t = line.trim_start();
        if let Some(open) = fence {
            if t.starts_with(open) && t[open.len()..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if fenced(line) {
            fence = Some(if t.starts_with("```") { "```" } else { "~~~" });
            if out.last() != Some(&CODE_LEFT_OUT) {
                out.push(CODE_LEFT_OUT);
            }
            continue;
        }
        if prompt(line) {
            continue;
        }
        out.push(line);
    }
    // No run of blank lines where a block was, and none at either end.
    let mut tidy: Vec<&str> = Vec::new();
    for line in out {
        if line.trim().is_empty() && tidy.last().is_none_or(|l: &&str| l.trim().is_empty()) {
            continue;
        }
        tidy.push(line);
    }
    while tidy.last().is_some_and(|l| l.trim().is_empty()) {
        tidy.pop();
    }
    Cow::Owned(tidy.join("\n"))
}

/// The messages of one place that the person sees, in order. With every step, all of them.
/// With final answers only:
/// - an agent's answer stays when it is the last word before the person speaks again (or the
///   last word so far; in a task, the channel agent's brief speaks for the person), or when it carries an item (an ask, a result), a task card or files;
/// - activity lines go in a task (`in_task`); in a channel only those about a task do (its
///   posted steps), so a line like "I could not reach hoocode" still shows.
pub fn visible(list: &[Message], every_step: bool, in_task: bool) -> Vec<&Message> {
    if every_step {
        return list.iter().collect();
    }
    // In a task the channel agent writes the brief, so it asks as the person does; the worker
    // answers. In a channel the channel agent answers.
    let asks =
        |m: &Message| m.author == Author::You || (in_task && m.author == Author::Coordinator);
    let plain = |m: &Message| {
        !asks(m)
            && matches!(m.author, Author::Coordinator | Author::Worker)
            && m.item.is_none()
            && m.task_id.is_none()
            && m.attachments.is_empty()
    };
    list.iter()
        .enumerate()
        .filter(|(i, m)| match m.author {
            Author::Activity => !in_task && m.task_id.is_none(),
            _ if plain(m) => list[i + 1..]
                .iter()
                .find(|n| asks(n) || plain(n))
                .is_none_or(asks),
            _ => true,
        })
        .map(|(_, m)| m)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoomate_protocol::{FeedItem, ItemKind};

    fn m(id: &str, author: Author, text: &str) -> Message {
        Message {
            id: id.into(),
            author,
            text: text.into(),
            at: 0,
            task_id: None,
            item: None,
            attachments: Vec::new(),
        }
    }

    fn ids(list: Vec<&Message>) -> Vec<&str> {
        list.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn plain_words_stay_as_they_are() {
        let t = "Fixed the `login` page. Tests pass.";
        assert!(matches!(without_code(t), Cow::Borrowed(_)));
    }

    #[test]
    fn a_code_block_becomes_one_line() {
        let t = "I changed it:\n\n```rust\nfn main() {}\n```\n\nAll done.";
        assert_eq!(
            without_code(t),
            format!("I changed it:\n\n{CODE_LEFT_OUT}\n\nAll done.")
        );
    }

    #[test]
    fn blocks_in_a_row_leave_one_line_and_an_open_block_hides_the_rest() {
        let t = "Run:\n```\na\n```\n```\nb\n```\nThen:\n~~~sh\nrm -rf x";
        assert_eq!(
            without_code(t),
            format!("Run:\n{CODE_LEFT_OUT}\nThen:\n{CODE_LEFT_OUT}")
        );
    }

    #[test]
    fn a_fence_that_is_longer_text_does_not_close_the_block() {
        let t = "```\n```not the end\nsecret\n```\nAfter.";
        assert_eq!(without_code(t), format!("{CODE_LEFT_OUT}\nAfter."));
    }

    #[test]
    fn shell_prompts_go() {
        let t = "To check:\n$ cargo test\n  $ ls\nIt passes.";
        assert_eq!(without_code(t), "To check:\nIt passes.");
    }

    #[test]
    fn only_agents_lose_their_code_and_only_with_final_answers() {
        let mut ws = Workspace::default();
        let code = "```\nx\n```";
        let you = m("a", Author::You, code);
        let worker = m("b", Author::Worker, code);
        assert_eq!(text(&ws, &you), code);
        assert_eq!(text(&ws, &worker), CODE_LEFT_OUT);
        ws.settings.agents.post = PostToChannel::Everything;
        assert_eq!(text(&ws, &worker), code);
    }

    #[test]
    fn a_task_shows_each_turns_last_word() {
        let list = vec![
            m("1", Author::You, "fix it"),
            m("2", Author::Worker, "Looking at the code."),
            m("3", Author::Activity, "Ran cargo test"),
            m("4", Author::Worker, "Fixed."),
            m("5", Author::You, "thanks, and the docs?"),
            m("6", Author::Worker, "Reading them."),
        ];
        assert_eq!(ids(visible(&list, false, true)), ["1", "4", "5", "6"]);
        let mut briefed = list.clone();
        briefed[0].author = Author::Coordinator;
        assert_eq!(ids(visible(&briefed, false, true)), ["1", "4", "5", "6"]);
        assert_eq!(visible(&list, true, true).len(), 6);
    }

    #[test]
    fn asks_results_and_files_always_show() {
        let mut ask = m("2", Author::Worker, "May I run the tests?");
        ask.item = Some(FeedItem {
            kind: ItemKind::Ask,
            ask_id: None,
            documents: Vec::new(),
            settled: None,
        });
        let mut files = m("3", Author::Worker, "Here is the report.");
        files.attachments = vec!["report.md".into()];
        let list = vec![
            m("1", Author::Worker, "Plan ready."),
            ask,
            files,
            m("4", Author::Worker, "Done."),
        ];
        assert_eq!(ids(visible(&list, false, true)), ["2", "3", "4"]);
    }

    #[test]
    fn a_channel_keeps_its_own_lines_and_drops_posted_steps() {
        let mut step = m("2", Author::Activity, "Read the order list · Orders");
        step.task_id = Some("t1".into());
        let list = vec![
            m("1", Author::You, "hi"),
            step,
            m("3", Author::Activity, "I could not reach hoocode: gone"),
            m("4", Author::Coordinator, "Hello."),
        ];
        assert_eq!(ids(visible(&list, false, false)), ["1", "3", "4"]);
    }

    #[test]
    fn a_message_with_a_task_card_stays() {
        let mut started = m("1", Author::Coordinator, "I started a task for it.");
        started.task_id = Some("t1".into());
        let list = vec![started, m("2", Author::Coordinator, "Anything else?")];
        assert_eq!(ids(visible(&list, false, false)), ["1", "2"]);
    }
}

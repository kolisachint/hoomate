//! What the person sees of the agents' work. Settings › Agents › "Show" picks one of two:
//!
//! - **Final answer** (the default): each turn's last words, without code or commands. The
//!   agents' in-between messages, the task's activity lines ("Ran cargo test") and the steps
//!   posted to the channel stay out.
//! - **Every step**: everything, as the agents wrote it.
//!
//! Both apps go through these functions, so the Mac and the iPhone show the same thing.

use std::borrow::Cow;

use hoomate_protocol::{Author, Message, Place, PostToChannel, TaskState};

use crate::Workspace;

/// The line that stands in for code the person does not see.
pub const CODE_LEFT_OUT: &str = "Code left out. Turn on Every step in Settings to see it.";

/// Whether the person sees every step, not only final answers.
pub fn every_step(ws: &Workspace) -> bool {
    ws.settings.agents.post == PostToChannel::Everything
}

/// Whether an agent's turn still runs in `place`: a task whose worker is at work. Its newest
/// words are in-between words until the turn ends, so [`visible`] holds them back.
pub fn working(ws: &Workspace, place: &Place) -> bool {
    match place {
        Place::Task(id) => ws.task(id).is_some_and(|t| t.state == TaskState::Working),
        Place::Channel(_) => false,
    }
}

/// A message's text as the person sees it: an agent's words lose their code and commands
/// unless the person asked for every step. An activity line never shows a command: "Ran cargo
/// test" reads "Ran the tests" (see [`plain_step`]).
pub fn text<'a>(ws: &Workspace, m: &'a Message) -> Cow<'a, str> {
    match m.author {
        Author::Coordinator | Author::Worker if !every_step(ws) => without_code(&m.text),
        Author::Activity => plain_step(&m.text),
        _ => Cow::Borrowed(&m.text),
    }
}

/// An activity line in plain words. The engine writes "Ran <command>", "Ran <command> (exit N)"
/// and "Declined: <command>"; the person sees what kind of work it was, never the command:
/// "Ran the tests", "Built the project (it failed)", "Declined a command". A line whose rest is
/// already plain words ("Ran the tests") stays as it is.
pub fn plain_step(text: &str) -> Cow<'_, str> {
    if text.starts_with("Declined: ") {
        return Cow::Borrowed("Declined a command");
    }
    let Some(rest) = text.strip_prefix("Ran ") else {
        return Cow::Borrowed(text);
    };
    let (cmd, failed) = match rest.rfind(" (exit ") {
        Some(i) if rest.ends_with(')') => (&rest[..i], true),
        _ => (rest, false),
    };
    let Some(what) = command_words(cmd) else {
        return Cow::Borrowed(text);
    };
    Cow::Owned(if failed {
        format!("{what} (it failed)")
    } else {
        what.to_string()
    })
}

/// What a command does, in words; `None` when `cmd` reads as plain words already.
fn command_words(cmd: &str) -> Option<&'static str> {
    let mut words = cmd
        .split_whitespace()
        .filter(|w| !w.contains('=') && *w != "sudo" && *w != "env");
    let first = words.next()?;
    let tool = first.rsplit('/').next().unwrap_or(first);
    let rest: Vec<&str> = words.collect();
    let next = rest.first().copied().unwrap_or("");
    let has = |w: &[&str]| rest.iter().any(|r| w.contains(r));
    const RUNNERS: [&str; 16] = [
        "cargo", "npm", "pnpm", "yarn", "npx", "go", "swift", "python", "python3", "node", "bash",
        "sh", "zsh", "docker", "deno", "bun",
    ];
    let known = match (tool, next) {
        ("pytest" | "jest" | "vitest" | "rspec" | "ctest", _) => Some("Ran the tests"),
        ("make" | "ninja" | "xcodebuild" | "gradle" | "tsc", _) => Some("Built the project"),
        ("git" | "gh", _) => Some("Used git"),
        (
            "ls" | "find" | "cat" | "head" | "tail" | "rg" | "grep" | "sed" | "awk" | "wc" | "tree"
            | "pwd" | "stat" | "file" | "less",
            _,
        ) => Some("Looked through the files"),
        ("mkdir" | "cp" | "mv" | "rm" | "touch" | "chmod" | "ln", _) => Some("Changed files"),
        (
            "npm" | "pnpm" | "yarn" | "pip" | "pip3" | "brew" | "apt" | "apt-get" | "uv",
            "install" | "add" | "i",
        ) => Some("Installed packages"),
        ("curl" | "wget", _) => Some("Fetched a page"),
        _ if RUNNERS.contains(&tool) && has(&["test", "tests", "check"]) => Some("Ran the tests"),
        _ if RUNNERS.contains(&tool) && has(&["build"]) => Some("Built the project"),
        _ if RUNNERS.contains(&tool) => Some("Ran a command"),
        _ => None,
    };
    if known.is_some() {
        return known;
    }
    // Anything with a path, a flag, a pipe or a quote is a command, whatever it runs.
    let looks_like_code = cmd.chars().any(|c| "/-.=|&<>$\"'`;_*~".contains(c))
        || tool.chars().any(|c| c.is_ascii_digit());
    looks_like_code.then_some("Ran a command")
}

/// `text` without its code: each fenced block (``` or ~~~, closed or not) becomes one line of
/// [`CODE_LEFT_OUT`], and a line that is a shell prompt ("$ cargo test") goes. Inline `names`
/// stay: they are words, not code to run.
pub fn without_code(text: &str) -> Cow<'_, str> {
    strip(text, Some(CODE_LEFT_OUT))
}

/// `text` without its code and with nothing in its place: for a one-line summary, which has no
/// room for the note. Empty when the text was only code.
pub fn prose(text: &str) -> Cow<'_, str> {
    strip(text, None)
}

/// An opening fence, CommonMark's way: three or more backticks or tildes; a backtick fence's
/// info string holds no backtick. Gives the fence's character and length. Any indent counts, as
/// a fence inside a list item is indented by the item.
fn fence_open(line: &str) -> Option<(char, usize)> {
    let t = line.trim_start();
    let c = t.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = t.chars().take_while(|x| *x == c).count();
    if n < 3 || (c == '`' && t[n..].contains('`')) {
        return None;
    }
    Some((c, n))
}

/// Whether `line` closes a fence of `n` `c`s: as many or more of them, and nothing else.
fn fence_close(line: &str, (c, n): (char, usize)) -> bool {
    let t = line.trim_matches(|x: char| x == ' ' || x == '\r');
    let t = t.trim_start();
    t.chars().count() >= n && t.chars().all(|x| x == c)
}

fn prompt(line: &str) -> bool {
    let t = line.trim_start();
    // "$ cargo test", not "$5 a month": a word right after the "$ ".
    t == "$"
        || t.strip_prefix("$ ").is_some_and(|rest| {
            rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '.' || c == '/')
        })
}

fn strip<'a>(text: &'a str, note: Option<&'static str>) -> Cow<'a, str> {
    if !text.lines().any(|l| fence_open(l).is_some() || prompt(l)) {
        return Cow::Borrowed(text);
    }
    let mut out: Vec<&str> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for line in text.lines() {
        if let Some(open) = fence {
            if fence_close(line, open) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = fence_open(line) {
            fence = Some(open);
            if let Some(note) = note
                && out.last() != Some(&note)
            {
                out.push(note);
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

/// Whether an activity line is about the agents' tool work, shown with Every step only. The
/// host marks such lines ([`Message::step`]); lines saved before it did are known by their form:
/// in a task the engine's "Ran …", "Declined: …" and "Changed …", in a channel a task's step.
fn is_step(m: &Message, in_task: bool) -> bool {
    m.author == Author::Activity
        && (m.step
            || if in_task {
                ["Ran ", "Declined: ", "Changed "]
                    .iter()
                    .any(|p| m.text.starts_with(p))
            } else {
                m.task_id.is_some() && m.item.is_none()
            })
}

/// The messages of one place that the person sees, in order. With every step, all of them.
/// With final answers only:
/// - lines about the agents' tool work go: commands, file changes, posted plan steps;
/// - an agent's in-between words go: of a run of the agent's words, only the last stays, and
///   none while its turn still runs (`working`, a task's worker at work). The person's words,
///   the channel agent's brief in a task, an activity line in plain words ("You approved."), an
///   ask, a result, a task card and files end a run, and always show.
pub fn visible(list: &[Message], every_step: bool, in_task: bool, working: bool) -> Vec<&Message> {
    if every_step {
        return list.iter().collect();
    }
    // In a task the worker answers; in a channel the channel agent does.
    let answers = if in_task {
        Author::Worker
    } else {
        Author::Coordinator
    };
    let words = |m: &Message| {
        m.author == answers && m.item.is_none() && m.task_id.is_none() && m.attachments.is_empty()
    };
    list.iter()
        .enumerate()
        .filter(|(_, m)| !is_step(m, in_task))
        .filter(|(i, m)| {
            if !words(m) {
                return true;
            }
            match list[i + 1..].iter().find(|n| !is_step(n, in_task)) {
                Some(next) => !words(next),
                None => !working,
            }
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
            step: false,
            note: None,
            documents: Vec::new(),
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
        let t = "To check:\n$ cargo test\n  $ ls\n$ ./run.sh\nIt passes.";
        assert_eq!(without_code(t), "To check:\nIt passes.");
    }

    #[test]
    fn a_price_is_not_a_prompt() {
        let t = "Plans:\n$ 20 for basic\n$5 a month";
        assert!(matches!(without_code(t), Cow::Borrowed(_)));
    }

    #[test]
    fn a_longer_fence_holds_shorter_ones() {
        let t = "Use this:\n````md\n```sh\nrm x\n```\nsecret\n````\nAfter.";
        assert_eq!(
            without_code(t),
            format!("Use this:\n{CODE_LEFT_OUT}\nAfter.")
        );
    }

    #[test]
    fn a_closing_fence_can_be_longer_but_not_another_kind() {
        let t = "```\na\n~~~\nb\n`````\nAfter.";
        assert_eq!(without_code(t), format!("{CODE_LEFT_OUT}\nAfter."));
    }

    #[test]
    fn a_fence_in_a_list_item_goes_too() {
        let t = "Steps:\n\n1. Run:\n\n    ```sh\n    rm -rf x\n    ```\n2. Done.";
        assert_eq!(
            without_code(t),
            format!("Steps:\n\n1. Run:\n\n{CODE_LEFT_OUT}\n2. Done.")
        );
    }

    #[test]
    fn backticks_inside_a_line_are_words() {
        let t = "```foo``` is the flag.\nIt works.";
        assert!(matches!(without_code(t), Cow::Borrowed(_)));
    }

    #[test]
    fn prose_leaves_no_note() {
        assert_eq!(prose("Done:\n```\nx\n```\nAll good."), "Done:\nAll good.");
        assert_eq!(prose("```\nx\n```"), "");
    }

    #[test]
    fn your_choices_show_and_tool_steps_do_not() {
        let mut ran = m("3", Author::Activity, "Ran cargo test");
        ran.step = true;
        let list = vec![
            m("1", Author::You, "fix it"),
            m("2", Author::Worker, "I will fix the login."),
            m("3", Author::Activity, "You approved."),
            ran,
            m("5", Author::Activity, "Declined: rm -rf"),
            m("6", Author::Worker, "Fixed."),
            m("7", Author::Activity, "Stopped: you stopped it."),
        ];
        assert_eq!(
            ids(visible(&list, false, true, false)),
            ["1", "2", "3", "6", "7"]
        );
    }

    #[test]
    fn the_newest_words_wait_while_the_worker_is_at_work() {
        let list = vec![
            m("1", Author::You, "fix it"),
            m("2", Author::Worker, "Looking at the code."),
        ];
        assert_eq!(ids(visible(&list, false, true, true)), ["1"]);
        assert_eq!(ids(visible(&list, false, true, false)), ["1", "2"]);
        assert_eq!(visible(&list, true, true, true).len(), 2);
    }

    #[test]
    fn only_a_task_at_work_is_working() {
        use hoomate_protocol::Change;
        let mut ws = Workspace::default();
        let mut task = crate::workspace::tests::task("t1", "c1", TaskState::Working, 0);
        ws.apply_unchecked(Change::Task { task: task.clone() });
        assert!(working(&ws, &Place::Task("t1".into())));
        task.state = TaskState::NeedsYou;
        ws.apply_unchecked(Change::Task { task });
        assert!(!working(&ws, &Place::Task("t1".into())));
        assert!(!working(&ws, &Place::Channel("c1".into())));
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
        assert_eq!(
            ids(visible(&list, false, true, false)),
            ["1", "4", "5", "6"]
        );
        let mut briefed = list.clone();
        briefed[0].author = Author::Coordinator;
        assert_eq!(
            ids(visible(&briefed, false, true, false)),
            ["1", "4", "5", "6"]
        );
        assert_eq!(visible(&list, true, true, false).len(), 6);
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
        // The words before an ask say what it is about, so they stay.
        assert_eq!(
            ids(visible(&list, false, true, false)),
            ["1", "2", "3", "4"]
        );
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
        assert_eq!(ids(visible(&list, false, false, false)), ["1", "3", "4"]);
    }

    #[test]
    fn a_message_with_a_task_card_stays() {
        let mut started = m("1", Author::Coordinator, "I started a task for it.");
        started.task_id = Some("t1".into());
        let list = vec![started, m("2", Author::Coordinator, "Anything else?")];
        assert_eq!(ids(visible(&list, false, false, false)), ["1", "2"]);
    }

    #[test]
    fn steps_never_show_a_command() {
        assert_eq!(plain_step("Ran cargo test"), "Ran the tests");
        assert_eq!(
            plain_step("Ran cargo test (exit 101)"),
            "Ran the tests (it failed)"
        );
        assert_eq!(plain_step("Ran ls"), "Looked through the files");
        assert_eq!(
            plain_step("Ran /bin/zsh -lc 'npm run build'"),
            "Ran a command"
        );
        assert_eq!(plain_step("Ran npm run build"), "Built the project");
        assert_eq!(plain_step("Ran cargo fmt"), "Ran a command");
        assert_eq!(plain_step("Ran FOO=1 make"), "Built the project");
        assert_eq!(plain_step("Ran git status"), "Used git");
        assert_eq!(plain_step("Ran ./deploy.sh"), "Ran a command");
        assert_eq!(plain_step("Declined: rm -rf build"), "Declined a command");
        assert_eq!(plain_step("Ran the tests"), "Ran the tests");
        assert_eq!(
            plain_step("Changed 2 files: a.md, b.md"),
            "Changed 2 files: a.md, b.md"
        );
        assert_eq!(
            plain_step("Read the channel's notes"),
            "Read the channel's notes"
        );
    }
}

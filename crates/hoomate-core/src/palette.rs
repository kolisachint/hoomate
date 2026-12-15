//! The command palette (Cmd/Ctrl+K on desktop, the search button on iPhone): one list of the
//! channels, the tasks and the app's commands, filtered by what you type.
//!
//! Typing searches channels and tasks by name, loosely (`gdn` finds "Garden plan"), and commands by
//! word starts (`tog side` finds "Toggle sidebar"). A query that starts with `>` lists only the
//! commands. With nothing typed, the list shows what needs you, then the other open tasks, then
//! the channels.
//!
//! The matching is Inkuno's (`inkuno-logic` `rank::fuzzy`, `rank::command`, `rank::fold` and
//! `palette_list::parse_query`; MIT, same author), cut down to what hoomate needs. Each app
//! passes its own commands, since their actions differ.

use hoomate_protocol::TaskState;

use crate::Workspace;

/// What a palette row opens or runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    Channel(String),
    Task(String),
    /// One of the app's commands, by the id the app gave it.
    Command(String),
}

/// One row of the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub pick: Pick,
    /// The row's emoji: a task's state, a channel's own; empty for a command.
    pub emoji: String,
    pub title: String,
    /// The second line: a task's channel and state, a channel's group, a command's key.
    pub detail: String,
    /// The heading the row sits under.
    pub section: &'static str,
}

/// A command the app offers: its id (what `Pick::Command` carries back), its title, and its key
/// to show (empty when it has none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub id: String,
    pub title: String,
    pub key: String,
}

pub const NEEDS_YOU: &str = "Needs you";
pub const TASKS: &str = "Tasks";
pub const CHANNELS: &str = "Channels";
pub const COMMANDS: &str = "Commands";

/// The most rows the palette lists.
pub const LIMIT: usize = 50;

/// Whether `query` browses (nothing typed beyond an optional `>`): the rows then come in their
/// sections, which an app shows as headings. Typed rows come best first, sections mixed.
pub fn browsing(query: &str) -> bool {
    query.strip_prefix('>').unwrap_or(query).trim().is_empty()
}

/// The palette's rows for `query`, best first.
pub fn items(ws: &Workspace, query: &str, commands: &[Command]) -> Vec<Item> {
    let (only_commands, text) = match query.strip_prefix('>') {
        Some(rest) => (true, rest),
        None => (false, query),
    };
    let text = fold(text.trim());
    let mut scored: Vec<(i32, usize, Item)> = Vec::new();
    let mut add = |score: Option<i32>, item: Item| {
        if let Some(s) = score {
            let order = scored.len();
            scored.push((s, order, item));
        }
    };
    if !only_commands {
        // Open tasks first (newest first, as the workspace keeps them), then done ones only
        // when typed for.
        // Archived channels and their tasks are left out: Settings › Channels lists them.
        let mut tasks: Vec<_> = ws
            .tasks()
            .iter()
            .filter(|t| ws.is_live(&t.channel_id))
            .collect();
        tasks.sort_by_key(|t| match t.state {
            _ if t.closed => 2,
            TaskState::NeedsYou => 0,
            TaskState::Working | TaskState::Stopped | TaskState::Done => 1,
        });
        for t in tasks {
            if text.is_empty() && t.closed {
                continue;
            }
            let channel = ws
                .channel(&t.channel_id)
                .map(channel_name)
                .unwrap_or_default();
            let section = if t.state == TaskState::NeedsYou {
                NEEDS_YOU
            } else {
                TASKS
            };
            add(
                score(&text, &t.title),
                Item {
                    pick: Pick::Task(t.id.clone()),
                    emoji: crate::sidebar::state_emoji(t.state).into(),
                    title: t.title.clone(),
                    detail: format!("{channel} · {}", t.state.label()),
                    section,
                },
            );
        }
        for c in ws.channels.iter().filter(|c| ws.is_live(&c.id)) {
            let group = ws
                .group(&c.group_id)
                .map(|g| g.name.clone())
                .unwrap_or_default();
            add(
                score(&text, &channel_name(c)),
                Item {
                    pick: Pick::Channel(c.id.clone()),
                    emoji: if c.home {
                        "🏠".into()
                    } else {
                        Workspace::channel_emoji(c).into()
                    },
                    title: channel_name(c),
                    detail: group,
                    section: CHANNELS,
                },
            );
        }
    }
    // With nothing typed, commands show only after `>`: the list opens on your work.
    if only_commands || !text.is_empty() {
        for c in commands {
            add(
                command(&text, &c.title).then_some(0),
                Item {
                    pick: Pick::Command(c.id.clone()),
                    emoji: String::new(),
                    title: c.title.clone(),
                    detail: c.key.clone(),
                    section: COMMANDS,
                },
            );
        }
    }
    if !text.is_empty() {
        scored.sort_by_key(|(s, order, _)| (std::cmp::Reverse(*s), *order));
    }
    scored
        .into_iter()
        .take(LIMIT)
        .map(|(_, _, item)| item)
        .collect()
}

fn channel_name(c: &hoomate_protocol::Channel) -> String {
    if c.home {
        "Home".into()
    } else {
        c.name.clone()
    }
}

/// A name's score for the typed (folded) text: a substring scores highest, earlier is better;
/// else each typed letter in order (`gdn`: "Garden plan"). `None` when it does not match. Nothing
/// typed matches everything equally.
fn score(typed: &str, name: &str) -> Option<i32> {
    if typed.is_empty() {
        return Some(0);
    }
    let name = fold(name);
    if let Some(i) = name.find(typed) {
        return Some(1000 - i as i32);
    }
    let mut chars = name.chars();
    for c in typed.chars() {
        chars.find(|&x| x == c)?;
    }
    Some(-(name.len() as i32))
}

/// A command matches when its title contains the typed text, or each typed word starts one of
/// its words (`tog side`: "Toggle sidebar"). No loose letters: `plan` would find too much.
fn command(typed: &str, title: &str) -> bool {
    let title = fold(title);
    if title.contains(typed) {
        return true;
    }
    let words: Vec<&str> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    typed
        .split_whitespace()
        .all(|t| words.iter().any(|w| w.starts_with(t)))
}

/// Lowercase, without common accents: "Café" is found by typing "cafe".
fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::tests::sample;

    fn cmds() -> Vec<Command> {
        let c = |id: &str, title: &str| Command {
            id: id.into(),
            title: title.into(),
            key: String::new(),
        };
        vec![
            c("sidebar", "Toggle sidebar"),
            c("needs-you", "Show what needs you"),
        ]
    }

    fn picks(items: &[Item]) -> Vec<Pick> {
        items.iter().map(|i| i.pick.clone()).collect()
    }

    #[test]
    fn nothing_typed_opens_on_your_work() {
        let ws = sample();
        let items = items(&ws, "", &cmds());
        // What needs you comes first, then other open tasks, then channels; no done tasks and
        // no commands.
        let first_other = items.iter().position(|i| i.section != NEEDS_YOU).unwrap();
        assert!(first_other > 0);
        assert!(items[..first_other].iter().all(|i| i.section == NEEDS_YOU));
        assert!(items.iter().all(|i| i.section != COMMANDS));
        assert!(
            items
                .iter()
                .all(|i| !i.detail.ends_with(TaskState::Done.label()))
        );
        assert_eq!(
            items.iter().filter(|i| i.section == CHANNELS).count(),
            ws.channels.len()
        );
        assert_eq!(items.last().unwrap().section, CHANNELS);
    }

    #[test]
    fn typing_finds_channels_tasks_and_commands() {
        let ws = sample();
        let found = items(&ws, "gard", &cmds());
        assert_eq!(found[0].pick, Pick::Channel("garden".into()));
        // Loose letters find a name.
        assert!(picks(&items(&ws, "hmt", &cmds())).contains(&Pick::Channel("hoomate".into())));
        // "Home" is the home channel's name.
        assert!(picks(&items(&ws, "home", &cmds())).contains(&Pick::Channel("home".into())));
        // Commands match by word starts, not loose letters.
        assert_eq!(
            picks(&items(&ws, "tog side", &cmds())),
            vec![Pick::Command("sidebar".into())]
        );
        assert!(!picks(&items(&ws, "tsb", &cmds())).contains(&Pick::Command("sidebar".into())));
        assert!(items(&ws, "zzzz", &cmds()).is_empty());
    }

    #[test]
    fn a_greater_than_sign_lists_only_commands() {
        let ws = sample();
        let all = items(&ws, ">", &cmds());
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|i| i.section == COMMANDS));
        assert_eq!(
            picks(&items(&ws, "> needs", &cmds())),
            vec![Pick::Command("needs-you".into())]
        );
    }

    #[test]
    fn a_task_says_where_it_is() {
        let ws = sample();
        let t = &ws.tasks()[0];
        let found = items(&ws, &t.title, &[]);
        let row = found
            .iter()
            .find(|i| i.pick == Pick::Task(t.id.clone()))
            .unwrap();
        let channel = ws.channel(&t.channel_id).map(channel_name).unwrap();
        assert_eq!(row.detail, format!("{channel} · {}", t.state.label()));
        assert_eq!(row.emoji, crate::sidebar::state_emoji(t.state));
    }

    #[test]
    fn rows_carry_their_emoji() {
        let ws = sample();
        let all = items(&ws, "", &[]);
        let emoji = |p: Pick| all.iter().find(|i| i.pick == p).unwrap().emoji.clone();
        assert_eq!(emoji(Pick::Channel("home".into())), "🏠");
        assert_eq!(emoji(Pick::Channel("garden".into())), "📁");
        let typed = items(&ws, ">", &cmds());
        assert!(typed.iter().all(|i| i.emoji.is_empty()));
    }

    #[test]
    fn browsing_is_nothing_typed() {
        assert!(browsing(""));
        assert!(browsing(">  "));
        assert!(!browsing("k"));
        assert!(!browsing(">k"));
    }

    #[test]
    fn accents_do_not_matter() {
        assert_eq!(score("cafe", "Café plans"), Some(1000));
        assert!(command("cafe", "Café"));
    }
}

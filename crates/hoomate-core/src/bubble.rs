//! A message as a chat bubble: the person's words on the right, an agent's on the left, with
//! only the time over them (no agent name). An agent's reply shows short: at most
//! [`MAX_LINES`] lines, list items as bullets, Markdown marks and code left out. "More" opens the
//! whole reply in Inkuno's reader. Both apps draw [`short_reply`], so they show the same lines.

use hoomate_protocol::Author;

/// The most lines a reply shows in its bubble.
pub const MAX_LINES: usize = 5;

/// The longest line a bubble shows; a longer one ends in "…".
pub const MAX_LINE_CHARS: usize = 220;

/// Which side a message's bubble sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The person: on the right.
    Mine,
    /// An agent: on the left, without a name.
    Agent,
    /// A line about what happened: no bubble, a quiet line across.
    Note,
}

pub fn side(author: Author) -> Side {
    match author {
        Author::You => Side::Mine,
        Author::Coordinator | Author::Worker => Side::Agent,
        Author::Activity => Side::Note,
    }
}

/// One line of a short reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyLine {
    /// A list item: drawn after "•".
    pub bullet: bool,
    pub text: String,
}

/// A reply as its bubble shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShortReply {
    pub lines: Vec<ReplyLine>,
    /// Something was left out (more lines, a long line, code, a table): the bubble offers "More".
    pub more: bool,
}

/// The first [`MAX_LINES`] lines of `text` in plain words. Headings lose their `#`, list items
/// become bullets, bold, italic and code marks go, and code blocks, tables and blank lines are
/// left out. A reply that is only those shows one line saying what it is, never an empty bubble.
pub fn short_reply(text: &str) -> ShortReply {
    let mut out = ShortReply::default();
    let mut in_code = false;
    let (mut code, mut table) = (false, false);
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            in_code = !in_code;
            code = true;
            out.more = true;
            continue;
        }
        if in_code {
            continue;
        }
        if line.starts_with('|') || line.chars().all(|c| "-=*_ ".contains(c)) {
            table |= line.starts_with('|');
            out.more |= !line.is_empty();
            continue;
        }
        let (bullet, rest) = list_item(line);
        let rest = rest.trim_start_matches('#').trim_start_matches('>').trim();
        let plain = plain(rest);
        // A link's address is left out of the bubble: More still reaches it.
        out.more |= plain.len() < rest.len() && rest.contains("](");
        if plain.is_empty() {
            continue;
        }
        if out.lines.len() == MAX_LINES {
            out.more = true;
            break;
        }
        let text = if plain.chars().count() > MAX_LINE_CHARS {
            out.more = true;
            let cut: String = plain.chars().take(MAX_LINE_CHARS - 1).collect();
            format!("{}…", cut.trim_end())
        } else {
            plain
        };
        out.lines.push(ReplyLine { bullet, text });
    }
    if out.lines.is_empty() && !text.trim().is_empty() {
        let words = if code {
            "A code block"
        } else if table {
            "A table"
        } else {
            "See the full reply"
        };
        out.lines.push(ReplyLine {
            bullet: false,
            text: words.into(),
        });
        out.more = true;
    }
    out
}

/// Whether `line` is a list item ("- ", "* ", "+ ", "1. ", "2) ", "- [ ] "), and its words.
fn list_item(line: &str) -> (bool, &str) {
    for mark in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ ", "• "] {
        if let Some(rest) = line.strip_prefix(mark) {
            return (true, rest);
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && digits < 4 {
        let rest = &line[digits..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return (true, r);
        }
    }
    (false, line)
}

/// `s` without Markdown's emphasis and code marks; a link keeps its words.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '*' | '`' => {}
            '_' if (i > 0 && chars[i - 1] == '_') || chars.get(i + 1) == Some(&'_') => {}
            '[' => {
                // [words](link) keeps "words".
                if let Some(close) = chars[i..].iter().position(|&c| c == ']')
                    && chars.get(i + close + 1) == Some(&'(')
                    && let Some(end) = chars[i + close..].iter().position(|&c| c == ')')
                {
                    out.extend(&chars[i + 1..i + close]);
                    i += close + end + 1;
                    continue;
                }
                out.push(c);
            }
            _ => out.push(c),
        }
        i += 1;
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(r: &ShortReply) -> Vec<String> {
        r.lines
            .iter()
            .map(|l| format!("{}{}", if l.bullet { "• " } else { "" }, l.text))
            .collect()
    }

    #[test]
    fn sides_follow_the_author() {
        assert_eq!(side(Author::You), Side::Mine);
        assert_eq!(side(Author::Worker), Side::Agent);
        assert_eq!(side(Author::Coordinator), Side::Agent);
        assert_eq!(side(Author::Activity), Side::Note);
    }

    #[test]
    fn a_link_leaves_more_so_its_address_is_reached() {
        let r = short_reply("See [the report](https://x.y/r).");
        assert_eq!(lines(&r), vec!["See the report."]);
        assert!(r.more);
    }

    #[test]
    fn a_short_reply_stays_as_it_is() {
        let r = short_reply("Found 3 seed kits.");
        assert_eq!(lines(&r), vec!["Found 3 seed kits."]);
        assert!(!r.more);
    }

    #[test]
    fn marks_go_and_list_items_are_bullets() {
        let r = short_reply(
            "## Summary\n\n**Done.** I wrote `plan.md`:\n\n- Three kits\n* Two _shops_\n1. See [the list](https://x.y/z)\n",
        );
        assert_eq!(
            lines(&r),
            vec![
                "Summary",
                "Done. I wrote plan.md:",
                "• Three kits",
                "• Two _shops_",
                "• See the list"
            ]
        );
        // The link's address is only in the whole reply.
        assert!(r.more);
    }

    #[test]
    fn code_and_tables_are_left_out_and_say_more() {
        let r = short_reply("Here:\n```rust\nfn main() {}\n```\n| a | b |\n|---|---|\nDone.");
        assert_eq!(lines(&r), vec!["Here:", "Done."]);
        assert!(r.more);
    }

    #[test]
    fn five_lines_at_most() {
        let text = (1..=8)
            .map(|i| format!("- item {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let r = short_reply(&text);
        assert_eq!(r.lines.len(), MAX_LINES);
        assert_eq!(r.lines[4].text, "item 5");
        assert!(r.more);
    }

    #[test]
    fn a_reply_of_only_code_or_a_table_says_what_it_is() {
        let r = short_reply("```rust\nfn main() {}\n```");
        assert_eq!(lines(&r), vec!["A code block"]);
        assert!(r.more);
        let r = short_reply("| a | b |\n|---|---|\n| 1 | 2 |");
        assert_eq!(lines(&r), vec!["A table"]);
        assert!(r.more);
    }

    #[test]
    fn a_reply_with_no_words_still_shows_a_line() {
        for text in ["---", "> ", "**", "  \n# \n"] {
            let r = short_reply(text);
            assert_eq!(lines(&r), vec!["See the full reply"], "{text:?}");
            assert!(r.more);
        }
        assert_eq!(short_reply("").lines, vec![]);
        assert_eq!(short_reply("   \n\n").lines, vec![]);
    }

    #[test]
    fn a_long_line_is_cut() {
        let r = short_reply(&"word ".repeat(100));
        assert!(r.more);
        assert!(r.lines[0].text.ends_with('…'));
        assert!(r.lines[0].text.chars().count() <= MAX_LINE_CHARS);
    }
}

//! An agent's words as an app draws them in a bubble: paragraphs, list items, headings and code,
//! with bold, code and links inside. A small part of Markdown, enough for a message; a document
//! opens in the viewer.

/// What a line of a bubble is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Text,
    Heading,
    /// With "•" before it.
    Bullet,
    /// With its number before it, which is in the text.
    Number,
    /// Drawn in the fixed-width font, with its spaces.
    Code,
}

/// Part of a line with one look.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub code: bool,
    /// Where it leads: a web address, or a file. Empty: nowhere.
    pub link: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichLine {
    pub kind: LineKind,
    /// How deep a list item is.
    pub depth: u32,
    pub spans: Vec<Span>,
    /// A little room goes above it: a new paragraph, a heading, a list or code after words.
    pub gap: bool,
}

impl RichLine {
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

/// `text` as lines. Lines of one paragraph join, as Markdown reads them, unless the line before
/// ends a sentence: agents often mean the break.
pub fn lines(text: &str) -> Vec<RichLine> {
    let mut out: Vec<RichLine> = Vec::new();
    let mut fence: Option<&str> = None;
    let mut blank = true;
    let mut open = false; // The last line is a paragraph or an item that can go on.
    for raw in text.lines() {
        let line = raw.trim_end();
        let t = line.trim_start();
        if let Some(f) = fence {
            if t.starts_with(f) && t.trim_start_matches(&f[..1]).is_empty() {
                fence = None;
                blank = true;
            } else {
                push(&mut out, LineKind::Code, 0, vec![plain(line)], blank);
                blank = false;
            }
            continue;
        }
        if t.is_empty() {
            blank = true;
            open = false;
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = Some(&t[..3]);
            blank = true;
            open = false;
            continue;
        }
        let depth = ((line.len() - t.len()) / 2).min(3) as u32;
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            let words = spans(t[hashes..].trim().trim_end_matches('#').trim_end());
            push(&mut out, LineKind::Heading, 0, words, true);
            blank = false;
            open = false;
        } else if is_rule(t) {
            blank = true;
            open = false;
        } else if let Some(rest) = bullet(t) {
            let list = out.last().is_some_and(|l| l.kind == LineKind::Bullet);
            push(
                &mut out,
                LineKind::Bullet,
                depth,
                spans(rest),
                blank && !list,
            );
            blank = false;
            open = true;
        } else if let Some(n) = number(t) {
            let list = out.last().is_some_and(|l| l.kind == LineKind::Number);
            push(&mut out, LineKind::Number, depth, spans(n), blank && !list);
            blank = false;
            open = true;
        } else if t.starts_with('|') && t.ends_with('|') {
            // A table row, without its bars. The line of dashes under the head goes.
            let cells: Vec<&str> = t.trim_matches('|').split('|').map(str::trim).collect();
            if !cells.iter().all(|c| c.trim_matches([':', '-']).is_empty()) {
                push(
                    &mut out,
                    LineKind::Text,
                    0,
                    spans(&cells.join("  ·  ")),
                    blank,
                );
            }
            blank = false;
            open = false;
        } else {
            let words = t.strip_prefix("> ").unwrap_or(t);
            let ended = |l: &RichLine| l.text().ends_with(['.', '!', '?', ':', '…']);
            match out.last_mut().filter(|l| open && !ended(l)) {
                Some(l) => {
                    l.spans.push(plain(" "));
                    l.spans.extend(spans(words));
                }
                None => push(&mut out, LineKind::Text, 0, spans(words), blank),
            }
            blank = false;
            open = true;
        }
    }
    if let Some(first) = out.first_mut() {
        first.gap = false;
    }
    out
}

fn push(out: &mut Vec<RichLine>, kind: LineKind, depth: u32, spans: Vec<Span>, gap: bool) {
    out.push(RichLine {
        kind,
        depth,
        spans,
        gap,
    });
}

fn plain(text: &str) -> Span {
    Span {
        text: text.into(),
        ..Default::default()
    }
}

fn is_rule(t: &str) -> bool {
    t.len() >= 3 && ['-', '*', '_'].iter().any(|c| t.chars().all(|x| x == *c))
}

fn bullet(t: &str) -> Option<&str> {
    let rest = ["- ", "* ", "+ ", "• "]
        .iter()
        .find_map(|p| t.strip_prefix(p))?;
    // A task list's box reads as words: "☑ Draft".
    Some(rest.trim_start())
}

/// "1. First" or "1) First", kept whole: the number is part of the words.
fn number(t: &str) -> Option<&str> {
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let after = &t[digits..];
    ((1..=3).contains(&digits) && (after.starts_with(". ") || after.starts_with(") "))).then_some(t)
}

/// The looks inside one line: `**bold**`, `` `code` `` and `[words](link)`; bare web addresses are
/// links too. A mark without its other half stays as it is.
pub fn spans(text: &str) -> Vec<Span> {
    let text = text
        .strip_prefix("[ ] ")
        .map(|r| format!("☐ {r}"))
        .or_else(|| {
            text.strip_prefix("[x] ")
                .or(text.strip_prefix("[X] "))
                .map(|r| format!("☑ {r}"))
        })
        .unwrap_or_else(|| text.to_string());
    let mut out: Vec<Span> = Vec::new();
    let mut words = String::new();
    let mut rest = text.as_str();
    let mut before = ' ';
    while let Some(c) = rest.chars().next() {
        let found = match c {
            '`' => between(rest, "`", "`").map(|(t, n)| {
                (
                    Span {
                        text: t.into(),
                        code: true,
                        ..Default::default()
                    },
                    n,
                )
            }),
            '*' if rest.starts_with("**") => strong(rest, "**"),
            '_' if rest.starts_with("__") && !before.is_alphanumeric() => strong(rest, "__"),
            // Slant is not drawn: its marks go.
            '*' | '_' if !before.is_alphanumeric() => slant(rest, c),
            '[' => link(rest),
            'h' if !before.is_alphanumeric() => address(rest),
            _ => None,
        };
        match found {
            Some((span, n)) => {
                if !words.is_empty() {
                    out.push(plain(&std::mem::take(&mut words)));
                }
                before = rest[..n].chars().next_back().unwrap_or(' ');
                out.push(span);
                rest = &rest[n..];
            }
            None => {
                words.push(c);
                before = c;
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    if !words.is_empty() {
        out.push(plain(&words));
    }
    out
}

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<(&'a str, usize)> {
    let inner = s.strip_prefix(open)?;
    let end = inner.find(close)?;
    (end > 0).then(|| (&inner[..end], open.len() + end + close.len()))
}

fn strong(s: &str, mark: &str) -> Option<(Span, usize)> {
    let (t, n) = between(s, mark, mark)?;
    if t.starts_with(' ') || t.ends_with(' ') {
        return None;
    }
    let inner = spans(t);
    // Code or a link inside bold keeps its words; one look per span is enough here.
    let text = inner.iter().map(|x| x.text.as_str()).collect();
    let link = inner
        .iter()
        .find(|x| !x.link.is_empty())
        .map(|x| x.link.clone())
        .unwrap_or_default();
    Some((
        Span {
            text,
            bold: true,
            link,
            ..Default::default()
        },
        n,
    ))
}

fn slant(s: &str, mark: char) -> Option<(Span, usize)> {
    let m = mark.to_string();
    let (t, n) = between(s, &m, &m)?;
    let after = s[n..].chars().next().unwrap_or(' ');
    let fits = !t.starts_with(' ') && !t.ends_with(' ') && !after.is_alphanumeric();
    fits.then(|| (plain(t), n))
}

fn link(s: &str) -> Option<(Span, usize)> {
    let close = s.find("](")?;
    if s[1..close].contains('[') {
        return None;
    }
    let end = close + 2 + s[close + 2..].find(')')?;
    let to = s[close + 2..end].trim();
    let words = &s[1..close];
    if words.is_empty() || to.is_empty() || to.contains(' ') {
        return None;
    }
    let text: String = spans(words).into_iter().map(|x| x.text).collect();
    Some((
        Span {
            text,
            link: to.into(),
            ..Default::default()
        },
        end + 1,
    ))
}

fn address(s: &str) -> Option<(Span, usize)> {
    if !s.starts_with("https://") && !s.starts_with("http://") {
        return None;
    }
    let end = s
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`'))
        .unwrap_or(s.len());
    let t = s[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '*']);
    (t.len() > 8).then(|| {
        (
            Span {
                text: t.into(),
                link: t.into(),
                ..Default::default()
            },
            t.len(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(text: &str) -> Vec<String> {
        lines(text)
            .iter()
            .map(|l| {
                let gap = if l.gap { "~" } else { "" };
                let mark = match l.kind {
                    LineKind::Text => "",
                    LineKind::Heading => "# ",
                    LineKind::Bullet => "• ",
                    LineKind::Number => "",
                    LineKind::Code => "| ",
                };
                format!("{gap}{}{mark}{}", " ".repeat(l.depth as usize), l.text())
            })
            .collect()
    }

    #[test]
    fn a_reply_becomes_lines() {
        let text = "Two **good** ones,\nboth cheap.\nPick one.\n\n- `Red`: warm\n  - deep\n- [x] Blue\n\n## Then\n1. Go\n2. Stay\n\n```rust\nfn a() {\n    b();\n}\n```\nDone";
        assert_eq!(
            draw(text),
            [
                "Two good ones, both cheap.",
                "Pick one.",
                "~• Red: warm",
                " • deep",
                "• ☑ Blue",
                "~# Then",
                "1. Go",
                "2. Stay",
                "~| fn a() {",
                "|     b();",
                "| }",
                "~Done",
            ]
        );
    }

    #[test]
    fn looks_inside_a_line() {
        let s = spans("See **the plan**, `cargo test` or [notes](docs/n.md) at https://a.dev/x.");
        let looks: Vec<(&str, bool, bool, &str)> = s
            .iter()
            .map(|s| (s.text.as_str(), s.bold, s.code, s.link.as_str()))
            .collect();
        assert_eq!(
            looks,
            [
                ("See ", false, false, ""),
                ("the plan", true, false, ""),
                (", ", false, false, ""),
                ("cargo test", false, true, ""),
                (" or ", false, false, ""),
                ("notes", false, false, "docs/n.md"),
                (" at ", false, false, ""),
                ("https://a.dev/x", false, false, "https://a.dev/x"),
                (".", false, false, ""),
            ]
        );
    }

    #[test]
    fn marks_that_are_not_marks_stay() {
        for t in [
            "2 * 3 * 4",
            "snake_case_name",
            "a ** b",
            "[not a link]",
            "`open",
        ] {
            let all: String = spans(t).into_iter().map(|s| s.text).collect();
            assert_eq!(all, t);
        }
        let all: String = spans("an *odd* one").into_iter().map(|s| s.text).collect();
        assert_eq!(all, "an odd one");
    }

    #[test]
    fn a_table_reads_as_rows() {
        assert_eq!(
            draw("| A | B |\n|---|:-:|\n| 1 | 2 |"),
            ["A  ·  B", "1  ·  2"]
        );
        assert!(lines("").is_empty() && lines("---").is_empty());
    }
}

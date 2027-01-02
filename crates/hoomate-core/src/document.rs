//! A document the person opened in the viewer (a result file in a channel's folder): its name
//! and where its text stands. Both apps keep one of these for the open viewer.

use crate::artefacts::{FileKind, rows_as_markdown, table_as_markdown};

/// Where an opened document stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocState {
    /// Asked the host; no answer yet.
    Loading,
    Ready {
        text: String,
    },
    /// A picture (PNG, JPEG, GIF or WebP), as its bytes.
    Picture {
        bytes: Vec<u8>,
    },
    /// A video: it plays from the device's own copy.
    Video,
    /// The host could not read it; the reason is in plain words.
    Refused {
        reason: String,
    },
}

/// The open document: which file, and its text (or picture) once the host sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenDocument {
    pub channel_id: String,
    /// Relative to the channel folder.
    pub path: String,
    pub state: DocState,
}

impl OpenDocument {
    pub fn new(channel_id: &str, path: &str) -> OpenDocument {
        OpenDocument {
            channel_id: channel_id.into(),
            path: path.into(),
            // Nobody reads a video as words.
            state: match crate::artefacts::FileKind::of(path) {
                crate::artefacts::FileKind::Video => DocState::Video,
                _ => DocState::Loading,
            },
        }
    }

    /// True when an answer from the host is about this document.
    pub fn is(&self, channel_id: &str, path: &str) -> bool {
        self.channel_id == channel_id && self.path == path
    }

    /// The title bar's words: the file name, as in the v2 prototype.
    pub fn name(&self) -> String {
        file_name(&self.path)
    }

    /// True for a file the Markdown viewer draws; other text shows as Source.
    pub fn is_markdown(&self) -> bool {
        is_markdown(&self.path)
    }
}

/// The last part of a path ("notes/plan.md" gives "plan.md").
pub fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .find(|p| !p.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// True for `.md`, `.markdown` and `.mdx` (any case).
pub fn is_markdown(path: &str) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    [".md", ".markdown", ".mdx"]
        .iter()
        .any(|ext| name.ends_with(ext))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_page_in_the_browser_gets_nothing_from_the_network() {
        let page = |html| super::page_for_browser(html, "/w/my garden");
        let p = page("<!DOCTYPE html><html lang=\"en\"><HEAD><title>A</title>");
        assert!(p.starts_with("<!DOCTYPE html><meta http-equiv"), "{p}");
        assert!(p.contains("<base href=\"file:///w/my%20garden/\">"), "{p}");
        assert!(p.ends_with("<title>A</title>") && !p.contains("http:"));
        // Links to its own parts keep working.
        assert!(!page("<a href=\"#costs\">Costs</a>").contains("<base"));
        assert!(!super::page_for_browser("<p>Hi</p>", "").contains("<base"));
        // Nothing in the page comes before the policy, nor hides it.
        for html in [
            "<!-- <head> --><script>go()</script>",
            "\n<script>go()</script><head></head>",
            "<!--><script>go()</script><!doctype html>-->",
        ] {
            assert!(page(html).trim_start().starts_with("<meta"), "{html}");
        }
    }

    #[test]
    fn a_table_in_a_page_stays_a_table() {
        let html = "<h1>Beds</h1><table class=\"x\"><thead><tr><th>Bed</th><th>What</th></tr>\
                    </thead><tr><td>1</td><td><p>Peas | <b>beans</b></p></td></tr></table><p>End</p>";
        assert_eq!(
            super::html_as_markdown(html),
            "# Beds\n\n| Bed | What |\n| ---: | --- |\n| 1 | Peas \\| **beans** |\n\nEnd\n"
        );
        let layout = "<table><tr><td><table><tr><td>In</td></tr></table></td></tr></table>";
        assert_eq!(super::html_as_markdown(layout), "In\n");
    }

    #[test]
    fn a_table_reads_as_a_page() {
        assert!(super::reads_as_page("costs.csv") && super::reads_as_page("a/b.tsv"));
        assert_eq!(
            super::text_to_show("costs.csv", "Item,Price\nSeed,4\n"),
            "| Item | Price |\n| --- | ---: |\n| Seed | 4 |\n"
        );
    }

    use super::*;

    #[test]
    fn the_name_is_the_file_name() {
        assert_eq!(OpenDocument::new("c", "notes/plan.md").name(), "plan.md");
    }

    #[test]
    fn markdown_by_extension() {
        assert!(is_markdown("a/B.MD"));
        assert!(is_markdown("x.markdown"));
        assert!(!is_markdown("main.rs"));
        assert!(!is_markdown("md"));
        assert_eq!(file_name("a/b/"), "b");
    }

    #[test]
    fn answers_match_the_open_document() {
        let d = OpenDocument::new("c", "plan.md");
        assert!(d.is("c", "plan.md"));
        assert!(!d.is("c", "other.md"));
        assert!(!d.is("d", "plan.md"));
    }
}

/// True for `.html` and `.htm` (any case).
pub fn is_html(path: &str) -> bool {
    let name = file_name(path).to_ascii_lowercase();
    name.ends_with(".html") || name.ends_with(".htm")
}

/// An HTML page for the system's browser, as a copy outside its folder: its scripts run, and it
/// gets nothing from the network (the page says so itself, before anything it holds). `folder` is
/// where its pictures and styles are. A page with links to its own parts goes without them: the
/// browser would look for those parts in the folder.
pub fn page_for_browser(html: &str, folder: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let own_parts = ["href=\"#", "href='#", "href=#"]
        .iter()
        .any(|p| lower.contains(p));
    let base = if folder.is_empty() || own_parts || lower.contains("<base") {
        String::new()
    } else {
        let folder = crate::web_page::escaped(folder);
        format!("<base href=\"file://{folder}/\">")
    };
    in_head(
        html,
        &format!(
            "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src file: data: blob: \
             'unsafe-inline' 'unsafe-eval'; connect-src data: blob:; form-action 'none'\">{base}"
        ),
    )
}

/// Puts a line before anything the page holds, right after its doctype. The browser makes the head
/// around it. Further down, a script could run before a policy, or a comment could swallow it.
pub(crate) fn in_head(html: &str, line: &str) -> String {
    let start = html.len()
        - html
            .trim_start_matches([' ', '\t', '\r', '\n', '\u{feff}'])
            .len();
    let doctype = html[start..]
        .get(..9)
        .is_some_and(|d| d.eq_ignore_ascii_case("<!doctype"));
    let at = match html[start..].find('>') {
        Some(end) if doctype => start + end + 1,
        _ => start,
    };
    format!("{}{line}{}", &html[..at], &html[at..])
}

/// True for a file of rows: `.csv` and `.tsv`.
pub fn is_table(path: &str) -> bool {
    FileKind::of(path) == FileKind::Table
}

/// True for a file the reader draws as a page (Markdown, or HTML or a table turned into
/// Markdown); other text shows as its source.
pub fn reads_as_page(path: &str) -> bool {
    is_markdown(path) || is_html(path) || is_table(path)
}

/// The file that the document at `page` links to as `link`, by its own path.
pub fn linked(page: &str, link: &str) -> String {
    if link.starts_with('/') {
        return link.to_string();
    }
    let mut parts: Vec<&str> = page.split('/').collect();
    parts.pop();
    for part in link.split('/') {
        match part {
            "." | "" => {}
            ".." if parts.last().is_some_and(|p| !p.is_empty() && *p != "..") => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

/// True for `.svg`: a drawing in words. A web view or the reader draws it from its file.
pub fn is_svg(path: &str) -> bool {
    file_name(path).to_ascii_lowercase().ends_with(".svg")
}

/// The most rows of a table the reader draws.
const TABLE_ROWS: usize = 500;

/// The text the reader shows for a file: an HTML page as Markdown (headings, paragraphs, lists,
/// links, bold and code kept; scripts, styles and other tags left out), a table as a Markdown
/// table, any other file as it is.
pub fn text_to_show(path: &str, text: &str) -> String {
    if is_html(path) {
        html_as_markdown(text)
    } else if is_table(path) {
        table_as_markdown(path, text, TABLE_ROWS)
    } else {
        text.to_string()
    }
}

/// A simple HTML page as Markdown, for Inkuno's reader: enough for the pages an agent writes
/// (a report, a summary), not a browser.
pub fn html_as_markdown(html: &str) -> String {
    /// What follows `</name ...>`, found without regard to case; nothing when there is no end tag.
    fn past_end_tag<'a>(rest: &'a str, name: &str) -> &'a str {
        let lower = rest.to_ascii_lowercase();
        let end = format!("</{name}");
        match lower.find(&end) {
            Some(at) => rest[at..].find('>').map_or("", |gt| &rest[at + gt + 1..]),
            None => "",
        }
    }
    let mut out = String::new();
    let mut rest = html;
    let mut list_depth: usize = 0;
    let mut ordered: Vec<usize> = Vec::new();
    // The width of each open list item's marker, so a nested list lines up under its text.
    let mut widths: Vec<usize> = Vec::new();
    let mut href: Vec<String> = Vec::new();
    let mut pre = false;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            push_text(&mut out, rest, pre);
            break;
        };
        push_text(&mut out, &rest[..lt], pre);
        rest = &rest[lt..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |e| &rest[e + 3..]);
            continue;
        }
        let Some(gt) = rest.find('>') else {
            break;
        };
        let tag = &rest[1..gt];
        rest = &rest[gt + 1..];
        let closing = tag.starts_with('/');
        let body = tag.trim_start_matches('/');
        let name: String = body
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        match (name.as_str(), closing) {
            // Their text is left out: jump straight to the end tag, since a script's `<` is no tag.
            ("script" | "style" | "title" | "noscript" | "svg", false) => {
                if !body.ends_with('/') {
                    rest = past_end_tag(rest, &name);
                }
            }
            ("table", false) if let Some((rows, after)) = table_rows(rest) => {
                block(&mut out);
                out.push_str(&rows_as_markdown(&rows));
                block(&mut out);
                rest = after;
            }
            ("p" | "div", false) if list_depth > 0 => {
                if !(out.ends_with("- ") || out.ends_with(". ")) {
                    line(&mut out);
                    out.push_str(&" ".repeat(widths.iter().sum()));
                }
            }
            ("p" | "div", true) if list_depth > 0 => {}
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                let level = name[1..].parse::<usize>().unwrap_or(1);
                block(&mut out);
                out.push_str(&"#".repeat(level));
                out.push(' ');
            }
            ("p" | "div" | "section" | "article" | "header" | "footer" | "main" | "table", _)
            | ("h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote", true) => block(&mut out),
            ("blockquote", false) => {
                block(&mut out);
                out.push_str("> ");
            }
            ("br", _) => out.push('\n'),
            ("hr", _) => {
                block(&mut out);
                out.push_str("---\n\n");
            }
            ("tr", true) => out.push('\n'),
            ("td" | "th", true) => out.push_str("  "),
            ("ul", false) => {
                list_depth += 1;
                ordered.push(0);
                widths.push(0);
                line(&mut out);
            }
            ("ol", false) => {
                list_depth += 1;
                ordered.push(1);
                widths.push(0);
                line(&mut out);
            }
            ("ul" | "ol", true) => {
                list_depth = list_depth.saturating_sub(1);
                ordered.pop();
                widths.pop();
                if list_depth == 0 {
                    block(&mut out);
                }
            }
            ("li", false) => {
                line(&mut out);
                let parents: usize = widths.iter().rev().skip(1).sum();
                out.push_str(&" ".repeat(parents));
                let marker = match ordered.last_mut() {
                    Some(n) if *n > 0 => {
                        let m = format!("{n}. ");
                        *n += 1;
                        m
                    }
                    _ => "- ".to_string(),
                };
                if let Some(w) = widths.last_mut() {
                    *w = marker.len();
                }
                out.push_str(&marker);
            }
            ("strong" | "b", _) => out.push_str("**"),
            ("em" | "i", _) => out.push('*'),
            ("code", _) if !pre => out.push('`'),
            ("pre", false) => {
                block(&mut out);
                out.push_str("```\n");
                pre = true;
            }
            ("pre", true) => {
                line(&mut out);
                out.push_str("```\n\n");
                pre = false;
            }
            ("a", false) => {
                href.push(attr(body, "href").unwrap_or_default());
                out.push('[');
            }
            ("a", true) => {
                let link = href.pop().unwrap_or_default();
                out.push_str(&format!("]({link})"));
            }
            ("img", _) => {
                let alt = attr(body, "alt").unwrap_or_default();
                if !alt.is_empty() {
                    out.push_str(&format!("[picture: {alt}]"));
                }
            }
            _ => {}
        }
    }
    let mut tidy = String::new();
    let mut blank = 0;
    for l in out.lines() {
        let l = l.trim_end();
        if l.trim().is_empty() {
            blank += 1;
            if blank > 1 || tidy.is_empty() {
                continue;
            }
        } else {
            blank = 0;
        }
        tidy.push_str(l);
        tidy.push('\n');
    }
    tidy.trim_end().to_string() + "\n"
}

/// The rows of the table that `html` starts in (after its `<table>`), and what follows it.
/// Nothing for a table that lays out the page: one with another table in it, or a single cell.
fn table_rows(html: &str) -> Option<(Vec<Vec<String>>, &str)> {
    let low = html.to_ascii_lowercase();
    let end = low.find("</table")?;
    if low[..end].contains("<table") {
        return None;
    }
    let after = html[end..].find('>').map_or("", |gt| &html[end + gt + 1..]);
    /// Where each `<tr>` (or `<td>` and `<th>`) starts.
    fn starts(low: &str, names: &[&str]) -> Vec<usize> {
        low.match_indices('<')
            .filter(|(at, _)| {
                names.iter().any(|n| {
                    low[at + 1..].strip_prefix(n).is_some_and(|r| {
                        r.starts_with(|c: char| c == '>' || c.is_ascii_whitespace())
                    })
                })
            })
            .map(|(at, _)| at)
            .collect()
    }
    let pieces = |from: usize, to: usize, names: &[&str]| -> Vec<(usize, usize)> {
        let at: Vec<usize> = starts(&low[from..to], names)
            .iter()
            .map(|a| a + from)
            .collect();
        let ends = at.iter().skip(1).copied().chain([to]).collect::<Vec<_>>();
        at.into_iter().zip(ends).collect()
    };
    let rows: Vec<Vec<String>> = pieces(0, end, &["tr"])
        .into_iter()
        .map(|(from, to)| {
            pieces(from, to, &["td", "th"])
                .into_iter()
                .map(|(from, to)| {
                    let words = html_as_markdown(&html[from..to]);
                    words.split_whitespace().collect::<Vec<_>>().join(" ")
                })
                .collect()
        })
        .filter(|r: &Vec<String>| !r.is_empty())
        .collect();
    let cells = rows.iter().map(Vec::len).max()?;
    (cells > 1).then_some((rows, after))
}

/// Ends the paragraph: a blank line after what came before.
fn block(out: &mut String) {
    let trimmed = out.trim_end_matches([' ', '\t']).len();
    out.truncate(trimmed);
    if !out.is_empty() && !out.ends_with("\n\n") {
        out.push_str(if out.ends_with('\n') { "\n" } else { "\n\n" });
    }
}

/// Starts a new line.
fn line(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

/// Text between tags: runs of white space become one space (as a browser draws them), outside
/// `<pre>`; entities read.
fn push_text(out: &mut String, text: &str, pre: bool) {
    let text = entities(text);
    if pre {
        out.push_str(&text);
        return;
    }
    let mut last_space = out.is_empty() || out.ends_with([' ', '\n']);
    for c in text.chars() {
        if c.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(c);
            last_space = false;
        }
    }
}

fn entities(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&hellip;", "…")
        .replace("&ldquo;", "“")
        .replace("&rdquo;", "”")
        .replace("&lsquo;", "‘")
        .replace("&rsquo;", "’")
        .replace("&middot;", "·")
        .replace("&bull;", "•")
        .replace("&times;", "×")
        .replace("&deg;", "°")
        .replace("&euro;", "€")
        .replace("&pound;", "£")
        .replace("&copy;", "©")
        .replace("&amp;", "&")
}

/// An attribute's value in a tag's text (`a href="x"` gives `x` for "href").
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let at = lower.find(&format!("{name}="))? + name.len() + 1;
    let rest = &tag[at..];
    let value = match rest.chars().next()? {
        q @ ('"' | '\'') => rest[1..].split(q).next()?.to_string(),
        _ => rest
            .split(|c: char| c.is_whitespace() || c == '>')
            .next()?
            .to_string(),
    };
    Some(entities(&value))
}

#[cfg(test)]
mod html_tests {
    use super::*;

    #[test]
    fn a_link_names_a_file_from_its_document() {
        for (page, link, file) in [
            ("plan.md", "beds.md", "beds.md"),
            ("notes/plan.md", "./beds.md", "notes/beds.md"),
            ("notes/may/plan.md", "../beds.md", "notes/beds.md"),
            ("notes/plan.md", "/w/beds.md", "/w/beds.md"),
            ("/w/notes/plan.md", "../beds.md", "/w/beds.md"),
            // The host refuses what leaves the folder.
            ("plan.md", "../beds.md", "../beds.md"),
            ("/plan.md", "../beds.md", "/../beds.md"),
        ] {
            assert_eq!(linked(page, link), file, "{page} {link}");
        }
    }

    #[test]
    fn a_page_reads_as_markdown() {
        let html = r#"<!doctype html><html><head><title>T</title><style>p{color:red}</style></head>
<body><h1>Seed kits</h1><p>Three kits <b>fit</b> the beds &amp; the &ldquo;budget&rdquo;.</p>
<ul><li>Kit A</li><li><a href="https://a.example">Kit B</a></li></ul>
<ol><li>Order</li><li>Plant</li></ol><script>alert(1)</script><pre>a  b</pre></body></html>"#;
        assert_eq!(
            html_as_markdown(html),
            "# Seed kits\n\nThree kits **fit** the beds & the “budget”.\n\n- Kit A\n- [Kit B](https://a.example)\n\n1. Order\n2. Plant\n\n```\na  b\n```\n"
        );
    }

    #[test]
    fn only_html_is_turned_into_markdown() {
        assert!(is_html("out/report.HTML"));
        assert!(reads_as_page("notes.md") && reads_as_page("page.htm"));
        assert!(reads_as_page("data.csv"), "a table is a page too");
        assert_eq!(text_to_show("a.txt", "<b>x</b>"), "<b>x</b>");
        assert_eq!(text_to_show("a.html", "<b>x</b>"), "**x**\n");
    }

    #[test]
    fn a_script_with_a_less_than_sign_keeps_the_rest_of_the_page() {
        let html =
            "<head><meta charset=utf-8><SCRIPT>for(i=0;i<n;i++){}</Script><body><p>After</p>";
        assert_eq!(html_as_markdown(html), "After\n");
    }

    #[test]
    fn list_items_with_paragraphs_and_nested_lists_stay_lists() {
        let html = "<ol><li><p>One</p><ul><li>Inner</li></ul></li><li><p>Two</p></li></ol>";
        assert_eq!(html_as_markdown(html), "1. One\n   - Inner\n2. Two\n");
    }
}

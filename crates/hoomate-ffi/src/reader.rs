//! Android's document reader: Markdown and tables as a page for the web view.
//!
//! The iPhone and the desktop draw documents with Inkuno's own viewers, and Android has none. Here
//! the document becomes one HTML page in the app's colours, with Inkuno's diagrams and formulas
//! drawn into it. It only shows: it has no scripts, and its policy lets in nothing but the pictures
//! of its folder. What the document writes as HTML stays words, but for a few harmless marks.

use hoomate_core::{document, web_page};
use inkuno_figures::{self as figures, Look};
use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd, html};

/// The size of the words, in CSS pixels. The person's own text size scales the whole page.
const WORDS: f32 = 16.;

/// What the page may load: pictures, from its own folder or written into it.
const POLICY: &str = "default-src 'none'; img-src hoomate-page: data:; \
style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'";

/// The policy of a document's page over `host` (see `web_page::https_host`).
#[uniffi::export]
pub fn reader_policy(host: String) -> String {
    POLICY.replace("hoomate-page:", &format!("https://{host}"))
}

/// The https name that a channel's pages have in Android's web view.
#[uniffi::export]
pub fn page_https_host(channel_id: String) -> String {
    web_page::https_host(&channel_id)
}

/// A page's address over `host`.
#[uniffi::export]
pub fn page_to_https(url: String, host: String) -> String {
    web_page::to_https(&url, &host)
}

/// The page address that an address over `host` stands for; any other stays as it is.
#[uniffi::export]
pub fn page_from_https(url: String, host: String) -> String {
    web_page::from_https(&url, &host)
}

/// The Content-Security-Policy of a web page over `host`.
#[uniffi::export]
pub fn page_https_policy(host: String) -> String {
    web_page::https_policy(&host)
}

/// The fonts that diagrams are measured with: the phone's own text face, by its bytes.
#[uniffi::export]
pub fn register_reader_font(regular: Vec<u8>, family: String) {
    figures::svg::register_fonts(&[&regular], &family, &family, &family);
}

/// The document at `path` as a page. Slow for one with many figures: call it off the main thread.
#[uniffi::export]
pub fn document_as_page(path: String, text: String, dark: bool) -> String {
    page(&document::text_to_show(&path, &text), dark)
}

fn page(markdown: &str, dark: bool) -> String {
    let mut body = String::with_capacity(markdown.len() * 2);
    html::push_html(&mut body, events(markdown, dark).into_iter());
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<style>{}{STYLE}</style></head><body>{body}</body></html>",
        if dark { DARK } else { LIGHT }
    )
}

/// What the page is made of, with the figures drawn and the document's own HTML made safe.
fn events(markdown: &str, dark: bool) -> Vec<Event<'_>> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_MATH
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let look = look(dark);
    let mut out = Vec::new();
    // The words of the diagram that is open, and of the notes at the top, which don't show.
    let mut diagram: Option<String> = None;
    let mut notes = false;
    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Start(Tag::MetadataBlock(_)) => notes = true,
            Event::End(TagEnd::MetadataBlock(_)) => notes = false,
            _ if notes => {}
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(ref kind)))
                if kind.trim().eq_ignore_ascii_case("mermaid") =>
            {
                diagram = Some(String::new());
            }
            Event::Text(ref words) if diagram.is_some() => {
                if let Some(source) = &mut diagram {
                    source.push_str(words);
                }
            }
            Event::End(TagEnd::CodeBlock) if diagram.is_some() => {
                let source = diagram.take().unwrap_or_default();
                out.push(raw(match figures::mermaid(&source, &look) {
                    Ok(svg) => format!("<figure>{}</figure>", svg_only(&svg)),
                    // A diagram that can't be drawn shows its words.
                    Err(_) => format!("<pre><code>{}</code></pre>", escaped(&source)),
                }));
            }
            Event::InlineMath(source) => out.push(formula(&source, false, dark)),
            Event::DisplayMath(source) => out.push(formula(&source, true, dark)),
            Event::Start(Tag::Table(columns)) => {
                out.push(raw("<div class=\"table\">".into()));
                out.push(Event::Start(Tag::Table(columns)));
            }
            Event::End(TagEnd::Table) => {
                out.push(Event::End(TagEnd::Table));
                out.push(raw("</div>".into()));
            }
            Event::Html(words) | Event::InlineHtml(words) => out.push(mark(words)),
            other => out.push(other),
        }
    }
    out
}

fn raw(html: String) -> Event<'static> {
    Event::InlineHtml(CowStr::from(html))
}

/// The few marks a document may use. Any other tag shows as it is written.
fn mark(words: CowStr<'_>) -> Event<'_> {
    const MARKS: [&str; 16] = [
        "<br>",
        "<br/>",
        "<br />",
        "<hr>",
        "<sub>",
        "</sub>",
        "<sup>",
        "</sup>",
        "<kbd>",
        "</kbd>",
        "<mark>",
        "</mark>",
        "<details>",
        "</details>",
        "<summary>",
        "</summary>",
    ];
    let word = words.trim().to_ascii_lowercase();
    if MARKS.contains(&word.as_str()) {
        Event::InlineHtml(words)
    } else if word.starts_with("<!--") {
        raw(String::new())
    } else {
        // `Text` is escaped as it is written out.
        Event::Text(words)
    }
}

fn formula(source: &str, display: bool, dark: bool) -> Event<'static> {
    // The figure comes with red and blue swapped and swapped back: give it them swapped.
    let ink = if dark {
        [0xEF, 0xEC, 0xEC]
    } else {
        [0x20, 0x1D, 0x1C]
    };
    let Some((svg, w, h)) = figures::latex(source, display, ink, WORDS) else {
        return raw(format!("<code>{}</code>", escaped(source)));
    };
    if display {
        return raw(format!(
            "<figure class=\"math\" style=\"width:{w:.1}px;height:{h:.1}px\">{}</figure>",
            svg_only(&svg)
        ));
    }
    let under = figures::latex_baseline(source, false, WORDS).unwrap_or(0.) * h;
    // The room around a formula is for its ink, not for the line.
    let room = WORDS * figures::FORMULA_ROOM;
    raw(format!(
        "<span class=\"math\" style=\"width:{w:.1}px;height:{h:.1}px;vertical-align:-{under:.1}px;\
margin:-{room:.1}px\">{}</span>",
        svg_only(&svg)
    ))
}

fn look(dark: bool) -> Look {
    const FONT: &str = "Roboto, sans-serif";
    if dark {
        Look::themed(true, "#18181b", "#242429", "#ececef", "#9d9da7", FONT)
    } else {
        Look::themed(false, "#fdfcfa", "#f6f4ef", "#1c1d20", "#6a6b72", FONT)
    }
}

/// An SVG without what stands before it in a file of its own.
fn svg_only(svg: &str) -> &str {
    svg.find("<svg").map_or("", |at| &svg[at..])
}

fn escaped(words: &str) -> String {
    words
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

const LIGHT: &str = ":root{color-scheme:light;--bg:#fdfcfa;--panel:#f6f4ef;--card:#fffefc;\
--border:#e4e0d7;--text:#1c1d20;--muted:#6a6b72;--accent:#4b45c0}";
const DARK: &str = ":root{color-scheme:dark;--bg:#18181b;--panel:#1d1d21;--card:#1e1e22;\
--border:#303037;--text:#ececef;--muted:#9d9da7;--accent:#a5a0f5}";
const STYLE: &str = "\
html{background:var(--bg);-webkit-text-size-adjust:100%}\
body{margin:0;padding:14px 16px 24px;background:var(--bg);color:var(--text);\
font:16px/1.55 system-ui,Roboto,sans-serif;overflow-wrap:break-word}\
h1,h2,h3,h4,h5,h6{line-height:1.25;margin:1.4em 0 .5em}\
h1{font-size:1.7em}h2{font-size:1.35em}h3{font-size:1.15em}h4,h5,h6{font-size:1em}\
body>:first-child{margin-top:0}\
p,ul,ol,blockquote,pre,figure,.table,details{margin:0 0 .85em}\
ul,ol{padding-left:1.4em}li{margin:.25em 0}li>p{margin-bottom:.35em}\
li:has(>input),li:has(>p>input){list-style:none;margin-left:-1.4em}\
input[type=checkbox]{width:1.05em;height:1.05em;margin:0 .5em 0 0;vertical-align:-.15em;\
accent-color:var(--accent);pointer-events:none}\
a{color:var(--accent);text-decoration:none}\
code{font:.88em/1.45 ui-monospace,monospace;background:var(--panel);border-radius:5px;padding:.1em .35em}\
pre{background:var(--panel);border:1px solid var(--border);border-radius:12px;padding:12px 14px;overflow-x:auto}\
pre code{background:none;padding:0}\
blockquote{border-left:3px solid var(--border);padding-left:14px;color:var(--muted)}\
hr{border:0;border-top:1px solid var(--border);margin:1.6em 0}\
img{max-width:100%;height:auto;border-radius:10px}\
.table{overflow-x:auto;border:1px solid var(--border);border-radius:12px;background:var(--card)}\
table{border-collapse:collapse;min-width:100%}\
th,td{padding:9px 13px;text-align:left;border-bottom:1px solid var(--border);vertical-align:top}\
tr:last-child td{border-bottom:0}th{font-weight:600;color:var(--muted);font-size:.9em;white-space:nowrap}\
figure{overflow-x:auto}figure>svg{display:block;max-width:100%;height:auto;margin:0 auto}\
.math{display:inline-block;max-width:none}.math>svg{width:100%;height:100%;max-width:none}\
figure.math{display:block;margin:0 auto .85em;overflow:visible}\
.footnote-definition{font-size:.88em;color:var(--muted)}.footnote-definition p{display:inline}";

#[cfg(test)]
mod tests {
    use super::*;

    fn body(markdown: &str) -> String {
        let page = page(markdown, false);
        let at = page.find("<body>").unwrap() + 6;
        page[at..page.len() - "</body></html>".len()].to_string()
    }

    #[test]
    fn a_document_reads_as_a_page() {
        let b = body(
            "---\ntitle: x\n---\n# Plan\n\n- [x] Seeds\n- [ ] Compost\n\n[more](notes/a.md)\n",
        );
        assert!(b.starts_with("<h1>Plan</h1>"), "{b}");
        assert!(b.contains("checkbox") && b.contains("checked"), "{b}");
        assert!(b.contains("<a href=\"notes/a.md\">more</a>"), "{b}");
    }

    #[test]
    fn a_table_scrolls_by_itself() {
        let p = document_as_page("a.csv".into(), "Seed,Cost\nPea,2\n".into(), true);
        assert!(p.contains("<div class=\"table\"><table>"), "{p}");
        assert!(p.contains("<td>Pea</td>") && p.contains("color-scheme:dark"));
    }

    #[test]
    fn a_document_brings_no_code_of_its_own() {
        let b = body(
            "Hi<br>there <script>go()</script>\n\n<iframe src=\"https://a.org\"></iframe>\n\n<!-- a note -->\n",
        );
        assert!(b.contains("Hi<br>there"), "{b}");
        assert!(!b.contains("<script") && !b.contains("<iframe"), "{b}");
        assert!(b.contains("&lt;script&gt;") && !b.contains("a note"), "{b}");
        let policy = reader_policy("c1.hoomate.invalid".into());
        assert!(
            policy.starts_with("default-src 'none'; img-src https://c1.hoomate.invalid data:;")
        );
        assert!(!policy.contains("script"));
    }

    #[test]
    fn figures_are_drawn_and_a_broken_one_shows_its_words() {
        let b = body(
            "```mermaid\nflowchart LR\n  A[Start] --> B[Done]\n```\n\nSo $a^2$ and\n\n$$\\frac{1}{2}$$\n",
        );
        assert!(b.contains("<figure><svg"), "{b}");
        assert!(
            b.contains("<span class=\"math\"") && b.contains("<figure class=\"math\""),
            "{b}"
        );
        let b = body("```mermaid\nnot <a> diagram\n```\n");
        assert!(!b.contains("<a> diagram"), "{b}");
        // Other code stays code.
        assert!(body("```rust\nlet a = 1;\n```\n").contains("language-rust"));
    }
}

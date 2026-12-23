//! Reading a document a client opens: a result file in a channel's folder.
//!
//! The phone is not on the laptop, so every client gets the text from the host (one path for
//! all apps). Only files inside the channel folder can be read: text up to [`MAX_BYTES`], and a
//! picture (a file the person sent, say) up to [`attach::MAX_BYTES`], as its bytes. A path that
//! leaves the folder, by `..` or by a link, is refused. An HTML page goes out with the assets it
//! names (`img`/`link`/`source` references and CSS `url(..)`s) inlined as data URIs, each read
//! under the same rule, so a client with no folder of its own can still draw the page as it is.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use hoomate_core::attach;
use hoomate_core::document::is_html;

/// The largest document the host sends.
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// Why a document could not be read, in words the app can show as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocError {
    /// The path is empty, absolute, or leaves the channel folder.
    Outside,
    /// No such file, or it is a folder.
    Missing,
    TooBig {
        bytes: u64,
    },
    /// Not UTF-8 text.
    NotText,
    Io(String),
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DocError::Outside => f.write_str("only files in the channel folder can open"),
            DocError::Missing => f.write_str("the file is not there any more"),
            DocError::TooBig { bytes } => write!(
                f,
                "the file is {} MB; the viewer opens files up to {} MB",
                bytes.div_ceil(1024 * 1024),
                MAX_BYTES / (1024 * 1024)
            ),
            DocError::NotText => f.write_str(
                "this kind of file can't be shown here; it's saved in the channel folder",
            ),
            DocError::Io(e) => write!(f, "could not read the file: {e}"),
        }
    }
}

/// What an opened file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    Text(String),
    /// A picture's bytes (PNG, JPEG, GIF or WebP).
    Picture(Vec<u8>),
}

/// Opens `rel` (relative to `folder`): a picture by its name and first bytes, else text.
pub fn open(folder: &Path, rel: &str) -> Result<Opened, DocError> {
    if attach::is_picture(rel) {
        let file = inside(folder, rel)?;
        let bytes = read_up_to(&file, attach::MAX_BYTES as u64)?;
        if attach::picture_kind(&bytes).is_some() {
            return Ok(Opened::Picture(bytes));
        }
    }
    let text = read(folder, rel)?;
    // A page's own pictures, styles and fonts are not on a remote client: they ride inside the
    // page as data URIs (see `inline_assets`).
    let text = if is_html(rel) {
        inline_assets(folder, rel, &text)
    } else {
        text
    };
    Ok(Opened::Text(text))
}

/// The most bytes of assets inlined into one page: the page's own text is capped by [`MAX_BYTES`]
/// and a frame on the wire holds 8 MiB in all, base64 included.
const MAX_INLINE: u64 = 2 * 1024 * 1024;

/// `html` (the page at `page_rel` in `folder`) with its local assets inlined as data URIs: an
/// `img`, `source` or `video` `src`, a `video` `poster`, a `link` `href`, and every CSS `url(..)`
/// in a `style` element, a `style` attribute or an inlined stylesheet. A reference is inlined
/// only when it is relative, names a file inside the folder (the rule of [`inside`]) and fits
/// [`MAX_INLINE`] with the assets already inlined; anything else (a web address, a missing file,
/// one that leaves the folder, a script) is left exactly as written.
fn inline_assets(folder: &Path, page_rel: &str, html: &str) -> String {
    let mut inline = Inliner {
        folder,
        left: MAX_INLINE,
    };
    let base = dir_of(page_rel);
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        rest = &rest[lt..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(rest.len(), |e| e + 3);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let Some(gt) = tag_end(rest) else { break };
        let tag = &rest[..=gt];
        let name = tag_name(tag);
        let styled = name == "style" && !tag.starts_with("</");
        if styled {
            out.push_str(tag);
            rest = &rest[gt + 1..];
            let lower = rest.to_ascii_lowercase();
            match lower.find("</style") {
                Some(at) => {
                    out.push_str(&inline.css_urls(&rest[..at], &base));
                    rest = &rest[at..];
                }
                None => {
                    out.push_str(&inline.css_urls(rest, &base));
                    rest = "";
                }
            }
            continue;
        }
        out.push_str(&inline.tag(tag, &name, &base));
        rest = &rest[gt + 1..];
    }
    out.push_str(rest);
    out
}

/// One page's inlining, with its remaining budget.
struct Inliner<'a> {
    folder: &'a Path,
    left: u64,
}

impl Inliner<'_> {
    /// The data URI for `reference` (against `base`, the page's folder relative to the channel
    /// folder), when it is a local file that may ride along.
    fn data_uri(&mut self, base: &str, reference: &str) -> Option<String> {
        let reference = reference.trim();
        if reference.is_empty() || reference.starts_with(['#', '/', '\\']) || has_scheme(reference)
        {
            return None;
        }
        let reference = reference.split(['?', '#']).next().unwrap();
        let rel = normalize(base, &percent_decoded(reference))?;
        let file = inside(self.folder, &rel).ok()?;
        let max = (attach::MAX_BYTES as u64).min(self.left);
        let mut bytes = read_up_to(&file, max).ok()?;
        self.left -= bytes.len() as u64;
        let mime = mime_of(&rel)?;
        if mime == "text/css"
            && let Ok(css) = String::from_utf8(bytes.clone())
        {
            bytes = self.css_urls(&css, &dir_of(&rel)).into_bytes();
        }
        Some(format!(
            "data:{mime};base64,{}",
            attach::base64_encode(&bytes)
        ))
    }

    /// `css` with each local `url(..)` against `base` inlined.
    fn css_urls(&mut self, css: &str, base: &str) -> String {
        let mut out = String::with_capacity(css.len());
        let mut rest = css;
        while let Some(at) = find_ascii_ci(rest, "url(") {
            out.push_str(&rest[..at + 4]);
            rest = &rest[at + 4..];
            rest = rest.trim_start();
            let (value, tail) = match rest.chars().next() {
                Some(q @ ('"' | '\'')) => match rest[1..].find(q) {
                    Some(end) => (&rest[1..1 + end], &rest[1 + end + 1..]),
                    None => (rest, ""),
                },
                _ => match rest.find(')') {
                    Some(end) => (&rest[..end], &rest[end..]),
                    None => (rest, ""),
                },
            };
            let value = value.trim();
            match self.data_uri(base, value) {
                Some(uri) => {
                    out.push_str(&uri);
                    out.push(')');
                    rest = tail.strip_prefix(')').unwrap_or(tail);
                }
                None => {
                    out.push_str(value);
                    rest = tail;
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// One tag (`<...>`) with the assets it names inlined: which attributes carry assets depends
    /// on the tag, and a `style` attribute holds CSS like any style.
    fn tag(&mut self, tag: &str, name: &str, base: &str) -> String {
        let assets: &[&str] = match name {
            "link" => &["href"],
            "img" | "source" | "input" | "track" => &["src"],
            "video" => &["src", "poster"],
            "audio" => &["src"],
            _ => &[],
        };
        let mut out = String::with_capacity(tag.len());
        let mut rest = tag;
        while let Some(value) = next_attr(rest) {
            let (head, attr, span, after) = value;
            out.push_str(head);
            out.push_str(attr);
            let (raw, _) = span;
            let attr = attr_name(attr);
            let shown = if assets.contains(&attr.as_str()) {
                let reference = raw
                    .trim_matches(['"', '\''])
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                match self.data_uri(base, reference) {
                    Some(uri) => match raw.chars().next() {
                        Some(q @ ('"' | '\'')) => format!("{q}{uri}{q}"),
                        _ => uri,
                    },
                    None => raw.to_string(),
                }
            } else if attr == "style" {
                let inner = raw
                    .strip_prefix(['"', '\''])
                    .and_then(|r| r.strip_suffix(['"', '\'']))
                    .unwrap_or(raw);
                let quote = raw.chars().next().filter(|c| matches!(c, '"' | '\''));
                match quote {
                    Some(q) => format!("{q}{}{q}", self.css_urls(inner, base)),
                    None => self.css_urls(inner, base),
                }
            } else {
                raw.to_string()
            };
            out.push_str(&shown);
            rest = after;
        }
        out.push_str(rest);
        out
    }
}

/// The next attribute value in a tag's text: everything before it, the `name=` (with its quote
/// still on the value), the value as written (quotes included) and what follows. `None` when no
/// `name=value` is left.
fn next_attr(tag: &str) -> Option<(&str, &str, (&str, ()), &str)> {
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // An attribute name: letters, digits and `-`/`:`/`_`.
        let start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b':' | b'_'))
        {
            i += 1;
        }
        if i > start {
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if bytes.get(j) == Some(&b'=') {
                let mut k = j + 1;
                while k < bytes.len() && bytes[k] == b' ' {
                    k += 1;
                }
                if k < bytes.len() {
                    let (end, after) = match bytes[k] {
                        q @ (b'"' | b'\'') => match tag[k + 1..].find(q as char) {
                            Some(e) => (k + 1 + e + 1, k + 1 + e + 1),
                            None => (tag.len(), tag.len()),
                        },
                        _ => {
                            let e = tag[k..]
                                .find(|c: char| c == '>' || c.is_whitespace())
                                .unwrap_or(tag.len() - k)
                                + k;
                            (e, e)
                        }
                    };
                    return Some((
                        &tag[..start],
                        &tag[start..k],
                        (&tag[k..end], ()),
                        &tag[after..],
                    ));
                }
            }
        }
        i += 1;
    }
    None
}

/// An attribute's name, lowercased: ` src=` gives `src`.
fn attr_name(attr: &str) -> String {
    attr.trim_end_matches(['=', ' '])
        .trim()
        .to_ascii_lowercase()
}

/// Where a tag starting at `<` ends, `>` included: a `>` inside a quoted value does not end it.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in tag.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return Some(i),
            None => {}
        }
    }
    None
}

/// A tag's name, lowercased (`</IMG` gives `img`); empty when it has none.
fn tag_name(tag: &str) -> String {
    tag.trim_start_matches('<')
        .trim_start_matches('/')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

/// `reference` against `base`, with `.` and `..` folded: `None` when it climbs out of `base`'s
/// root (the channel folder) or names nothing.
fn normalize(base: &str, reference: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for part in reference.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The folder `rel` sits in, relative to the channel folder ("" at its root).
fn dir_of(rel: &str) -> String {
    match rel.rsplit_once('/') {
        Some((dir, _)) => dir.to_string(),
        None => String::new(),
    }
}

/// Whether `reference` carries a scheme (`https:`, `data:`, `mailto:`): a `:` before any `/`.
fn has_scheme(reference: &str) -> bool {
    match reference.split_once(':') {
        Some((scheme, _)) if !scheme.is_empty() => {
            scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                && scheme
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic())
        }
        _ => false,
    }
}

/// `text` with its `%XX` escapes decoded (a malformed escape is left as written).
fn percent_decoded(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = text.get(i + 1..i + 3)
            && let Ok(n) = u8::from_str_radix(hex, 16)
        {
            out.push(n);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// Where `needle` (lowercase ASCII) occurs in `text`, whatever its case.
fn find_ascii_ci(text: &str, needle: &str) -> Option<usize> {
    text.to_ascii_lowercase().find(needle)
}

/// The media type of a file by its ending; unknown endings are not inlined.
fn mime_of(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let ext = name.rsplit('.').next().filter(|_| name.contains('.'))?;
    Some(match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "css" => "text/css",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "json" => "application/json",
        "txt" => "text/plain",
        _ => return None,
    })
}

/// Reads `rel` (relative to `folder`) as text.
pub fn read(folder: &Path, rel: &str) -> Result<String, DocError> {
    let file = inside(folder, rel)?;
    let bytes = read_up_to(&file, MAX_BYTES)?;
    String::from_utf8(bytes).map_err(|_| DocError::NotText)
}

/// The file `rel` names, once it is known to be a file inside `folder`.
fn inside(folder: &Path, rel: &str) -> Result<PathBuf, DocError> {
    let rel_path = Path::new(rel);
    if rel.trim().is_empty()
        || !rel_path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(DocError::Outside);
    }
    let root = fs::canonicalize(folder).map_err(|_| DocError::Missing)?;
    let file = fs::canonicalize(root.join(rel_path)).map_err(|_| DocError::Missing)?;
    if !file.starts_with(&root) {
        return Err(DocError::Outside);
    }
    let meta = fs::metadata(&file).map_err(|_| DocError::Missing)?;
    if !meta.is_file() {
        return Err(DocError::Missing);
    }
    Ok(file)
}

/// The whole file, when it is `max` bytes or less.
fn read_up_to(file: &Path, max: u64) -> Result<Vec<u8>, DocError> {
    let meta = fs::metadata(file).map_err(|_| DocError::Missing)?;
    if meta.len() > max {
        return Err(DocError::TooBig { bytes: meta.len() });
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    fs::File::open(file)
        .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
        .map_err(|e| DocError::Io(e.to_string()))?;
    if bytes.len() as u64 > max {
        return Err(DocError::TooBig {
            bytes: bytes.len() as u64,
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder for one test (nextest runs each test in its own process).
    struct Dir(std::path::PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("hoomate-doc-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn folder(name: &str) -> Dir {
        let d = Dir::new(name);
        fs::create_dir(d.path().join("notes")).unwrap();
        fs::write(d.path().join("notes/plan.md"), "# Plan\n\n- one\n").unwrap();
        d
    }

    #[test]
    fn reads_a_file_in_the_folder() {
        let d = folder("reads");
        assert_eq!(
            read(d.path(), "notes/plan.md").unwrap(),
            "# Plan\n\n- one\n"
        );
        assert_eq!(
            read(d.path(), "./notes/plan.md").unwrap(),
            "# Plan\n\n- one\n"
        );
    }

    #[test]
    fn refuses_paths_that_leave_the_folder() {
        let d = folder("leave");
        let outside = Dir::new("outside");
        fs::write(outside.path().join("secret.md"), "no").unwrap();
        assert_eq!(read(d.path(), "../secret.md"), Err(DocError::Outside));
        assert_eq!(read(d.path(), ""), Err(DocError::Outside));
        let abs = outside.path().join("secret.md");
        assert_eq!(
            read(d.path(), abs.to_str().unwrap()),
            Err(DocError::Outside)
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&abs, d.path().join("link.md")).unwrap();
            assert_eq!(read(d.path(), "link.md"), Err(DocError::Outside));
        }
    }

    #[test]
    fn refuses_missing_big_and_binary_files() {
        let d = folder("missing");
        assert_eq!(read(d.path(), "nope.md"), Err(DocError::Missing));
        assert_eq!(read(d.path(), "notes"), Err(DocError::Missing));
        fs::write(d.path().join("big.md"), vec![b'a'; MAX_BYTES as usize + 1]).unwrap();
        assert!(matches!(
            read(d.path(), "big.md"),
            Err(DocError::TooBig { .. })
        ));
        fs::write(d.path().join("pic.png"), [0xff, 0xfe, 0x00, 0x81]).unwrap();
        assert_eq!(read(d.path(), "pic.png"), Err(DocError::NotText));
    }

    #[test]
    fn a_picture_opens_as_its_bytes() {
        let d = folder("picture");
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        fs::write(d.path().join("bed.PNG"), &png).unwrap();
        assert_eq!(open(d.path(), "bed.PNG"), Ok(Opened::Picture(png)));
        // Named like a picture but not one: read as text, as before.
        fs::write(d.path().join("fake.png"), "just words").unwrap();
        assert_eq!(
            open(d.path(), "fake.png"),
            Ok(Opened::Text("just words".into()))
        );
        assert_eq!(
            open(d.path(), "notes/plan.md"),
            Ok(Opened::Text("# Plan\n\n- one\n".into()))
        );
        assert_eq!(open(d.path(), "../x.png"), Err(DocError::Outside));
    }

    #[test]
    fn a_page_inlines_its_local_assets() {
        let d = folder("inline");
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        fs::write(d.path().join("notes/pic.png"), &png).unwrap();
        fs::write(
            d.path().join("notes/style.css"),
            "a{background:url(bg.png)}",
        )
        .unwrap();
        fs::write(d.path().join("notes/bg.png"), &png).unwrap();
        fs::write(
            d.path().join("notes/page.html"),
            "<link href=\"style.css\"><img src=\"pic.png\">\
             <p style=\"background:url('pic.png')\">x</p>\
             <style>b{background:url(pic.png)}</style>\
             <img src=\"https://a.example/x.png\"><img src=\"../gone.png\">\
             <script src=\"pic.png\"></script>",
        )
        .unwrap();
        let Opened::Text(page) = open(d.path(), "notes/page.html").unwrap() else {
            panic!("a page opens as text");
        };
        let uri = format!("data:image/png;base64,{}", attach::base64_encode(&png));
        assert_eq!(page.matches(&uri).count(), 3, "{page}");
        // The stylesheet's own url(..) rides inside it as well.
        let css = attach::base64_decode(
            page.split("data:text/css;base64,")
                .nth(1)
                .unwrap()
                .split(['"', '\''])
                .next()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            css,
            format!("a{{background:url({uri})}}").into_bytes(),
            "{page}"
        );
        // Web addresses, escapes and scripts are left as written.
        assert!(page.contains("https://a.example/x.png"), "{page}");
        assert!(page.contains("../gone.png"), "{page}");
        assert!(page.contains("<script src=\"pic.png\">"), "{page}");
    }

    #[test]
    fn inlining_crosses_no_folder_edge() {
        let d = folder("inline-edge");
        let outside = Dir::new("inline-outside");
        let secret = b"\x89PNG\r\n\x1a\nsecret".to_vec();
        fs::write(outside.path().join("secret.png"), &secret).unwrap();
        fs::write(
            d.path().join("notes/page.html"),
            "<img src=\"../../secret.png\"><img src=\"missing.png\">",
        )
        .unwrap();
        let Opened::Text(page) = open(d.path(), "notes/page.html").unwrap() else {
            panic!("a page opens as text");
        };
        assert!(!page.contains("base64"), "{page}");
        assert!(page.contains("../../secret.png"), "{page}");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                outside.path().join("secret.png"),
                d.path().join("notes/link.png"),
            )
            .unwrap();
            fs::write(d.path().join("notes/linked.html"), "<img src=\"link.png\">").unwrap();
            let Opened::Text(page) = open(d.path(), "notes/linked.html").unwrap() else {
                panic!("a page opens as text");
            };
            assert!(!page.contains("base64"), "{page}");
        }
    }

    #[test]
    fn inlining_stops_at_the_budget_and_skips_big_assets() {
        let d = folder("inline-big");
        fs::write(
            d.path().join("notes/page.html"),
            "<img src=\"big.png\"><img src=\"pic.png\">",
        )
        .unwrap();
        fs::write(
            d.path().join("notes/big.png"),
            vec![b'x'; (MAX_INLINE + 1) as usize],
        )
        .unwrap();
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        fs::write(d.path().join("notes/pic.png"), &png).unwrap();
        let Opened::Text(page) = open(d.path(), "notes/page.html").unwrap() else {
            panic!("a page opens as text");
        };
        assert!(page.contains("big.png"), "{page}");
        assert!(page.contains("data:image/png;base64,"), "{page}");
    }
}

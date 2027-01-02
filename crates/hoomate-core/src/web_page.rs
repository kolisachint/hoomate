//! An HTML page in an app's web view, as Inkuno shows one: its scripts run, its pictures, styles
//! and other pages come from the folder it is in, and nothing comes from the network. The policy,
//! the file types and where a link goes are Inkuno's (`inkuno-platform`'s `web`, the same author's
//! MIT code), over hoomate's own address: `hoomate-page://folder/<path>`.
//!
//! The iPhone asks the host for each file. On the Mac Inkuno's own view reads them from the disk.

use crate::artefacts::FileKind;
use crate::document::{in_head, is_html};

pub const SCHEME: &str = "hoomate-page";
const HOST: &str = "folder";

/// What a page may load: its own folder, and what it makes itself. Never the network.
pub const POLICY: &str = "default-src hoomate-page: data: blob:; \
script-src hoomate-page: 'unsafe-inline' 'unsafe-eval' data: blob:; \
style-src hoomate-page: 'unsafe-inline' data:; img-src hoomate-page: data: blob:; \
font-src hoomate-page: data:; media-src hoomate-page: data: blob:; \
connect-src hoomate-page: data: blob:; frame-src hoomate-page:; form-action 'none'; \
base-uri hoomate-page:";

/// The address of the file at `path`, as a document is opened with it.
pub fn url_of(path: &str) -> String {
    format!("{SCHEME}://{HOST}{}", escaped(path))
}

/// A path with a slash in front of each part, as an address writes it.
pub(crate) fn escaped(path: &str) -> String {
    let mut out = String::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        out.push('/');
        for b in part.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                out.push(char::from(b));
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

/// The path an address names, without a slash in front. `None` when it is no page address.
pub fn path_of(url: &str) -> Option<String> {
    let url = url.split(['?', '#']).next()?;
    let (scheme, rest) = url.split_once("://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if !scheme.eq_ignore_ascii_case(SCHEME) || !host.eq_ignore_ascii_case(HOST) {
        return None;
    }
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.bytes();
    while let Some(b) = rest.next() {
        if b == b'%' {
            let hex = [rest.next()?, rest.next()?];
            let hex = std::str::from_utf8(&hex).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).ok()
}

/// A page as the phone's web view gets it: as wide as the screen, unless it says how wide it is.
pub fn for_phone(html: &str) -> String {
    if html.to_ascii_lowercase().contains("viewport") {
        return html.to_string();
    }
    in_head(
        html,
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
    )
}

/// What a file is served as, by its ending.
pub fn content_type(path: &str) -> &'static str {
    let end = path.rsplit(['.', '/']).next().unwrap_or("");
    match end.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "csv" => "text/csv; charset=utf-8",
        "txt" | "md" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "wasm" => "application/wasm",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Where an address in a page goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// It loads in the web view.
    Stay,
    /// A tapped file that has a viewer of its own (Markdown, a table, a picture), by its path.
    Open(String),
    /// A tapped link to the outside: the app asks before the browser opens it.
    Ask,
    /// Nothing happens.
    Stop,
}

/// Where `url` goes from the page opened as `page`. `tapped`: the person pressed a link; a script
/// can only move inside the folder.
pub fn route(url: &str, page: &str, tapped: bool) -> Route {
    if let Some(mut path) = path_of(url) {
        if page.starts_with('/') {
            path.insert(0, '/');
        }
        let shown_by_us = matches!(
            FileKind::of(&path),
            FileKind::Document | FileKind::Table | FileKind::Picture
        );
        return if tapped && shown_by_us && !is_html(&path) {
            Route::Open(path)
        } else {
            Route::Stay
        };
    }
    let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
    match scheme.as_str() {
        "about" | "blob" => Route::Stay,
        "http" | "https" | "mailto" if tapped => Route::Ask,
        _ => Route::Stop,
    }
}

/// Android's web view keeps what a page remembers, and lets it load its own files, only for an
/// `https` address. So there a page has one of its own, which leads nowhere: the app answers every
/// request itself. `.invalid` names never resolve, and each channel's pages have their own.
pub fn https_host(channel_id: &str) -> String {
    // FNV-1a: an address has no room for every letter an id may have.
    let hash = channel_id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("c{hash:016x}.hoomate.invalid")
}

/// A page's address over `host`; any other address stays as it is.
pub fn to_https(url: &str, host: &str) -> String {
    match url.strip_prefix(&format!("{SCHEME}://{HOST}")) {
        Some(rest) => format!("https://{host}{rest}"),
        None => url.to_string(),
    }
}

/// The page address that an address over `host` stands for; any other stays as it is.
pub fn from_https(url: &str, host: &str) -> String {
    match url.strip_prefix(&format!("https://{host}")) {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '?', '#']) => {
            format!("{SCHEME}://{HOST}{rest}")
        }
        _ => url.to_string(),
    }
}

/// [`POLICY`] for a page over `host`.
pub fn https_policy(host: &str) -> String {
    POLICY.replace(&format!("{SCHEME}:"), &format!("https://{host}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_names_its_file_and_back() {
        for path in ["notes/page.html", "a b/ü#1?.png", "w/garden/100%.css"] {
            assert_eq!(path_of(&url_of(path)).as_deref(), Some(path));
        }
        // A full path loses its first slash: the host knows the page was opened by a full path.
        assert_eq!(url_of("/w/a.html"), "hoomate-page://folder/w/a.html");
        assert_eq!(
            path_of("hoomate-page://folder/a.html?x=1#top").as_deref(),
            Some("a.html")
        );
        for other in [
            "https://a.org/a.html",
            "hoomate-page://other/a",
            "a.html",
            "hoomate-page://folder/%zz",
        ] {
            assert_eq!(path_of(other), None, "{other}");
        }
    }

    #[test]
    fn links_stay_in_the_folder_or_ask() {
        let route = |url: &str, tapped| super::route(url, "p.html", tapped);
        assert_eq!(route("hoomate-page://folder/b.html#x", true), Route::Stay);
        assert_eq!(
            route("hoomate-page://folder/plan.md", true),
            Route::Open("plan.md".into())
        );
        assert_eq!(
            super::route("hoomate-page://folder/w/plan.md", "/w/p.html", true),
            Route::Open("/w/plan.md".into())
        );
        // A picture in the page is not a link to it.
        assert_eq!(route("hoomate-page://folder/a.png", false), Route::Stay);
        assert_eq!(route("https://a.org", true), Route::Ask);
        assert_eq!(route("https://a.org", false), Route::Stop);
        for no in ["file:///etc/passwd", "javascript:alert(1)", "tel:123", ""] {
            assert_eq!(route(no, true), Route::Stop, "{no}");
        }
        assert_eq!(route("about:srcdoc", false), Route::Stay);
    }

    #[test]
    fn nothing_comes_from_the_network() {
        assert!(!POLICY.contains("http") && !POLICY.contains('*'));
        for part in POLICY.split("; ") {
            assert!(!part.contains("  "), "{part}");
        }
    }

    #[test]
    fn a_page_is_as_wide_as_the_phone() {
        let page = for_phone("<!doctype html><script>go()</script>");
        assert!(page.starts_with("<!doctype html><meta name=\"viewport\""));
        assert!(page.ends_with("<script>go()</script>"));
        let own = "<head><meta content=\"width=600\" name=viewport>";
        assert_eq!(for_phone(own), own);
    }

    #[test]
    fn files_have_their_types() {
        assert_eq!(content_type("a/App.MJS"), "text/javascript; charset=utf-8");
        assert_eq!(content_type("a.b/page"), "application/octet-stream");
    }

    #[test]
    fn a_page_over_https_stays_in_its_channel() {
        let host = https_host("c-1");
        assert_ne!(host, https_host("c-2"));
        assert!(host.ends_with(".hoomate.invalid") && host.len() < 63);
        let url = to_https(&url_of("plans/bed plan.html"), &host);
        assert_eq!(url, format!("https://{host}/plans/bed%20plan.html"));
        assert_eq!(from_https(&url, &host), url_of("plans/bed plan.html"));
        // Another name that starts the same is the outside.
        let other = format!("https://{host}.example.org/x");
        assert_eq!(from_https(&other, &host), other);
        assert_eq!(super::route(&other, "bed plan.html", true), Route::Ask);
        assert_eq!(
            from_https("https://example.org/", &host),
            "https://example.org/"
        );
        let policy = https_policy(&host);
        assert!(!policy.contains("hoomate-page:"));
        assert!(policy.contains(&format!("connect-src https://{host} data: blob:")));
    }
}

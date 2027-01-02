//! The document viewer: a result file from a channel's folder, drawn by Inkuno's read-only
//! Markdown view, with an outline of its headings. It takes the whole space; the bar above it (Back,
//! name, outline, options) is the app's.
//!
//! The host reads the file (`open_document`); the view shows "Opening…" until the text comes, or
//! the host's reason when it refuses. A file that is not Markdown shows as Source.

use crate::device::zpx;
use std::path::{Path, PathBuf};

use gpui::{
    ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, Window, WindowAppearance,
    div, prelude::*,
};
use hoomate_core::document::{DocState, OpenDocument};
use inkuno_logic::markdown::Link;
use inkuno_markdown::picture::{Picture, PictureSource};
use inkuno_markdown::reader::{Mode, Reader, ReaderEvent};

use crate::html_page::{HtmlPage, HtmlPageEvent, PageKey};
use crate::theme::Theme;

gpui::actions!(
    hoomate,
    [
        /// Escape: close the document, else the task.
        Back,
        /// Cmd + (Ctrl +): a picture one step larger.
        ZoomIn,
        /// Cmd − (Ctrl −): a picture one step smaller.
        ZoomOut,
        /// Cmd 0 (Ctrl 0): a picture fitted again.
        ZoomFit
    ]
);

/// The keys of the document view: Escape goes back; copy and select all work in the text.
pub fn bindings() -> Vec<gpui::KeyBinding> {
    use gpui::KeyBinding;
    use inkuno_markdown::editor;
    let w = |mac: &'static str, other: &'static str| {
        if cfg!(target_os = "macos") {
            mac
        } else {
            other
        }
    };
    let doc = Some("Document");
    // With the text's focus, or with the window's own: a picture has no text to focus.
    let zoom = Some("Document || Keys");
    let text = Some("Document > Editor");
    vec![
        KeyBinding::new("escape", Back, doc),
        KeyBinding::new(w("cmd-=", "ctrl-="), ZoomIn, zoom),
        KeyBinding::new(w("cmd-+", "ctrl-+"), ZoomIn, zoom),
        KeyBinding::new(w("cmd-shift-=", "ctrl-shift-="), ZoomIn, zoom),
        KeyBinding::new(w("cmd--", "ctrl--"), ZoomOut, zoom),
        KeyBinding::new(w("cmd-0", "ctrl-0"), ZoomFit, zoom),
        KeyBinding::new(w("cmd-c", "ctrl-c"), editor::Copy, text),
        KeyBinding::new(w("cmd-a", "ctrl-a"), editor::SelectAll, text),
    ]
}

/// Inkuno's colours for hoomate's light or dark theme, its text sized by ⌘+ / ⌘− (`zoom`).
fn inkuno_theme(t: Theme, zoom: f32) -> inkuno_ui::theme::Theme {
    let appearance = if t.dark {
        WindowAppearance::Dark
    } else {
        WindowAppearance::Light
    };
    let mut prefs = inkuno_logic::prefs::Prefs::parse("");
    prefs.size = (prefs.size * zoom).clamp(11., 32.);
    inkuno_ui::theme::Theme {
        // A page to read, not a file to edit: what was pressed shows no text cursor.
        line_numbers: false,
        ..inkuno_ui::theme::Theme::of(&prefs, appearance)
    }
}

/// The text size the keys chose, on this machine.
fn zoom_of(cx: &gpui::App) -> f32 {
    cx.try_global::<crate::device::DeviceSettings>()
        .map_or(1.0, crate::device::DeviceSettings::zoom)
}

pub enum DocumentEvent {
    Close,
    /// The open page handed a key to the app.
    PageKey(PageKey),
    /// Play the open video.
    Play,
    /// A link in the text: an address of the web, or a file by its path.
    Follow(String),
}

pub struct DocumentView {
    pub doc: OpenDocument,
    reader: Entity<Reader>,
    /// The outline shows beside the text (when there is more than one heading and not in Source).
    pub outline: bool,
    /// The last file shown was not Markdown, so the mode was set to Source for it.
    forced_source: bool,
    /// The open picture, drawn by Inkuno's picture viewer (fit, zoom, pan, caption), made once
    /// from its bytes (a picture the person sent, say). None when the bytes are no picture.
    picture: Option<Entity<Picture>>,
    /// The folder the open file is served from (its channel folder, or the folder its artefact
    /// is kept in): an HTML page's webview reads only inside it. Empty when unknown.
    root: String,
    /// An HTML page shown as it is, in Inkuno's webview, over the reader's area. Built when
    /// the page's text arrives; `page_failed` once building it failed (then: its text instead).
    page: Option<Entity<HtmlPage>>,
    /// The words the page was built from.
    page_text: Option<String>,
    page_failed: bool,
    covered: bool,
    _page_sub: Option<gpui::Subscription>,
    theme: Theme,
    /// The ⌘+ / ⌘− scale the reader was last drawn at.
    zoom: f32,
    focus: FocusHandle,
}

impl EventEmitter<DocumentEvent> for DocumentView {}

impl Focusable for DocumentView {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DocumentView {
    pub fn new(doc: OpenDocument, theme: Theme, root: String, cx: &mut Context<Self>) -> Self {
        let zoom = zoom_of(cx);
        let reader = cx.new(|cx| Reader::new(inkuno_theme(theme, zoom), cx));
        cx.subscribe(&reader, |this, _, e: &ReaderEvent, cx| {
            let (ReaderEvent::Open(link) | ReaderEvent::OpenAside(link)) = e else {
                return;
            };
            match link {
                Link::Url(url) => cx.emit(DocumentEvent::Follow(url.clone())),
                Link::Note { path, .. } => cx.emit(DocumentEvent::Follow(
                    hoomate_core::document::linked(&this.doc.path, path),
                )),
                // "#week-by-week" and "#Week by week" name the same heading.
                Link::Heading(title) => {
                    let bare = |s: &str| -> String {
                        let letters = s.chars().filter(|c| c.is_alphanumeric());
                        letters.flat_map(char::to_lowercase).collect()
                    };
                    let headings = this.reader.read(cx).outline(cx);
                    if let Some(h) = headings.iter().find(|h| bare(&h.title) == bare(title)) {
                        let at = h.at;
                        this.reader.update(cx, |r, cx| r.go_to(at, cx));
                    }
                }
                _ => {}
            }
        })
        .detach();
        let mut this = DocumentView {
            doc: OpenDocument::new("", ""),
            reader,
            outline: true,
            forced_source: false,
            picture: None,
            root: String::new(),
            page: None,
            page_text: None,
            page_failed: false,
            covered: false,
            _page_sub: None,
            theme,
            zoom,
            focus: cx.focus_handle(),
        };
        this.open(doc, root, cx);
        this
    }

    /// Shows another document (or the same one again, read afresh). `root` is the folder it is
    /// served from, for an HTML page's webview.
    pub fn open(&mut self, doc: OpenDocument, root: String, cx: &mut Context<Self>) {
        self.root = root;
        self.doc = doc;
        let state = self.doc.state.clone();
        self.answer(state, cx);
    }

    /// Hides the open page's webview. The app calls this before each frame; a page whose area
    /// is drawn is placed and shown again at its paint.
    pub fn hide_page(&self, cx: &gpui::App) {
        if let Some(page) = &self.page {
            page.read(cx).hide();
        }
    }

    /// Whether an HTML page is shown as it is (not as its text).
    pub fn shows_page(&self, cx: &gpui::App) -> bool {
        !self.page_failed && self.page.as_ref().is_some_and(|p| !p.read(cx).failed())
    }

    /// The host's answer for the open document.
    pub fn answer(&mut self, state: DocState, cx: &mut Context<Self>) {
        self.picture = match &state {
            DocState::Picture { bytes } => PictureSource::bytes(&self.doc.name(), bytes.clone())
                .map(|source| match self.picture.take() {
                    Some(picture) => {
                        picture.update(cx, |p, cx| {
                            if p.show(source, cx) {
                                cx.notify();
                            }
                        });
                        picture
                    }
                    None => {
                        let theme = inkuno_theme(self.theme, self.zoom);
                        cx.new(|cx| Picture::new(source, theme, cx))
                    }
                }),
            _ => None,
        };
        self.settle_page(&state, cx);
        if let DocState::Ready { text } = &state {
            // Markdown, or an HTML page turned into Markdown, reads as a page.
            // Its pictures come from its own folder, or from the channel's, when the file is on this
            // machine. A drawing (SVG) is one such picture.
            let file = self.file();
            let drawing = file.is_some() && hoomate_core::document::is_svg(&self.doc.path);
            let dirs = file.as_deref().map(|f| self.picture_dirs(f));
            let markdown = drawing || hoomate_core::document::reads_as_page(&self.doc.path);
            let text = if drawing {
                format!("![](<{}>)", self.doc.name())
            } else {
                hoomate_core::document::text_to_show(&self.doc.path, text)
            };
            let forced = self.forced_source;
            self.reader.update(cx, |r, cx| {
                r.show(text, dirs.unwrap_or_default(), cx);
                // Other text has only its source; Markdown keeps the mode last chosen.
                if !markdown {
                    r.set_mode(Mode::Source, cx);
                } else if forced {
                    r.set_mode(Mode::Read, cx);
                }
            });
            self.forced_source = !markdown;
        }
        self.doc.state = state;
        cx.notify();
    }

    /// The open file, when it is on this machine.
    pub fn file(&self) -> Option<PathBuf> {
        let path = Path::new(&self.doc.path);
        let file = if path.is_absolute() {
            path.to_path_buf()
        } else if self.root.is_empty() {
            return None;
        } else {
            Path::new(&self.root).join(path)
        };
        file.is_file().then_some(file)
    }

    /// Where a document's pictures are looked up: nearest first, and never outside the last.
    fn picture_dirs(&self, file: &Path) -> Vec<PathBuf> {
        let root = Path::new(&self.root);
        let mut dirs: Vec<PathBuf> = file.parent().map(Path::to_path_buf).into_iter().collect();
        if !self.root.is_empty() && file.starts_with(root) && dirs.first().is_none_or(|d| d != root)
        {
            dirs.push(root.to_path_buf());
        }
        dirs
    }

    /// Shows an HTML page as it is when there is a webview for it. A page that cannot be built (no
    /// webview here, or the file is on another machine) is marked failed, and its text is shown
    /// instead, as Markdown. The same words again keep the page as it is, with its scroll.
    fn settle_page(&mut self, state: &DocState, cx: &mut Context<Self>) {
        let DocState::Ready { text } = state else {
            return self.drop_page();
        };
        if !hoomate_core::document::is_html(&self.doc.path) {
            return self.drop_page();
        }
        let Some(file) = self.file() else {
            return self.drop_page();
        };
        if self.page_text.as_ref() == Some(text)
            && self
                .page
                .as_ref()
                .is_some_and(|p| p.read(cx).path() == file)
        {
            return;
        }
        self.drop_page();
        // A file kept elsewhere than its channel's folder is served from its own.
        let root = Path::new(&self.root);
        let root = if self.root.is_empty() || !file.starts_with(root) {
            file.parent().unwrap_or(root)
        } else {
            root
        };
        let page = cx.new(|_| HtmlPage::new(&file, root));
        self._page_sub = Some(
            cx.subscribe(&page, |this, _, e: &HtmlPageEvent, cx| match e {
                // No webview for this page: the reader below shows its text as Markdown instead.
                HtmlPageEvent::Failed => {
                    this.page_failed = true;
                    cx.notify();
                }
                HtmlPageEvent::Keys(key) => cx.emit(DocumentEvent::PageKey(key.clone())),
            }),
        );
        self.page_failed = page.read(cx).failed();
        self.page_text = Some(text.clone());
        self.page = Some(page);
    }

    fn drop_page(&mut self) {
        self.page = None;
        self.page_text = None;
        self._page_sub = None;
        self.page_failed = false;
    }

    /// The page is built again when its words come next: what it names may have changed too.
    pub fn forget_page(&mut self) {
        self.page_text = None;
    }

    /// Whether something of the window is open over the page (it is not placed then), and where the
    /// notices end.
    pub fn cover_page(&mut self, covered: bool, notices: f32, cx: &mut Context<Self>) {
        if covered && !self.covered {
            self.release_keys(cx);
        }
        self.covered = covered;
        if let Some(page) = &self.page {
            page.update(cx, |p, _| p.set_clear_below(notices));
        }
    }

    /// Gives the keyboard back from the page to the app.
    pub fn release_keys(&self, cx: &gpui::App) {
        if let Some(page) = &self.page {
            page.read(cx).focus_parent();
        }
    }

    pub fn mode(&self, cx: &gpui::App) -> Mode {
        self.reader.read(cx).mode()
    }

    #[cfg(test)]
    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.reader.update(cx, |r, cx| r.set_mode(mode, cx));
        cx.notify();
    }

    pub fn toggle_outline(&mut self, cx: &mut Context<Self>) {
        self.outline = !self.outline;
        cx.notify();
    }

    /// Puts the text on the clipboard; true when there was text.
    pub fn copy(&mut self, cx: &mut Context<Self>) -> bool {
        let DocState::Ready { text } = &self.doc.state else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        true
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        let zoom = self.zoom;
        self.reader
            .update(cx, |r, cx| r.set_theme(inkuno_theme(theme, zoom), cx));
        if let Some(picture) = &self.picture {
            picture.update(cx, |p, cx| {
                p.set_theme(inkuno_theme(theme, zoom));
                cx.notify();
            });
        }
        cx.notify();
    }

    /// Zooms the open picture (nothing for text: Inkuno's reader has its own size).
    /// Without a picture the keys go on to the app: they size the text.
    pub fn zoom(&mut self, step: Zoom, cx: &mut Context<Self>) {
        if self.picture.is_none() || !matches!(self.doc.state, DocState::Picture { .. }) {
            cx.propagate();
            return;
        }
        if let Some(picture) = &self.picture {
            picture.update(cx, |p, cx| match step {
                Zoom::In => p.zoom_in(cx),
                Zoom::Out => p.zoom_out(cx),
                Zoom::Fit => p.fit(cx),
            });
        }
    }

    /// The open file was renamed or moved: the same words, at another path.
    pub fn moved(&mut self, channel: &str, path: &str, root: String) {
        let state = std::mem::replace(&mut self.doc.state, DocState::Loading);
        self.doc = OpenDocument::new(channel, path);
        self.doc.state = state;
        self.root = root;
        // The page was the old file's; the re-read answer builds the new one's.
        self.drop_page();
    }

    /// The text's focus: with it, copy and the arrows work there.
    pub fn text_focus(&self, cx: &gpui::App) -> FocusHandle {
        self.reader.focus_handle(cx)
    }

    /// True when the outline is shown: on, not in Source, and more than one heading.
    pub fn shows_outline(&self, cx: &gpui::App) -> bool {
        self.outline
            && matches!(self.doc.state, DocState::Ready { .. })
            && self.mode(cx) != Mode::Source
            && self.reader.read(cx).outline(cx).len() > 1
    }

    fn render_outline(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let mut nav = div()
            .id("document-outline")
            .w(zpx(180.))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(t.border)
            .px(zpx(8.))
            .py(zpx(12.))
            .text_size(zpx(12.))
            .flex()
            .flex_col();
        for (i, h) in self.reader.read(cx).outline(cx).into_iter().enumerate() {
            let indent = match h.level {
                1 => 6.,
                2 => 16.,
                _ => 26.,
            };
            let at = h.at;
            nav = nav.child(
                div()
                    .id(("outline", i))
                    .w_full()
                    .pl(zpx(indent))
                    .pr(zpx(6.))
                    .py(zpx(3.))
                    .rounded(zpx(5.))
                    .text_color(t.muted)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover).text_color(t.text))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(h.title)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.reader.update(cx, |r, cx| r.go_to(at, cx));
                        let f = this.text_focus(cx);
                        window.focus(&f, cx);
                    })),
            );
        }
        nav
    }
}

/// A zoom step for the open picture.
#[derive(Clone, Copy)]
pub enum Zoom {
    In,
    Out,
    Fit,
}

impl Render for DocumentView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // ⌘+ / ⌘− changed the text size: the reader follows.
        let zoom = zoom_of(cx);
        if (zoom - self.zoom).abs() > 0.001 {
            self.zoom = zoom;
            self.set_theme(self.theme, cx);
        }
        let t = self.theme;
        let name = self.doc.name();
        let body = match &self.doc.state {
            DocState::Loading => div()
                .p(zpx(24.))
                .text_color(t.muted)
                .child(format!("Opening {name}…"))
                .into_any_element(),
            DocState::Refused { reason } => div()
                .p(zpx(24.))
                .flex()
                .flex_col()
                .gap(zpx(4.))
                .child(
                    div()
                        .text_color(t.red)
                        .child(format!("Could not open {name}")),
                )
                .child(div().text_color(t.muted).child(reason.clone()))
                .into_any_element(),
            DocState::Ready { .. } if self.shows_page(cx) => div()
                .size_full()
                .children(self.page.clone().filter(|_| !self.covered))
                .into_any_element(),
            DocState::Ready { .. } => div()
                .flex()
                .size_full()
                .min_h_0()
                .when(self.shows_outline(cx), |d| d.child(self.render_outline(cx)))
                // Cut off at its edges: the reader paints lines and pictures that are half scrolled
                // away whole, which covered the bar over it.
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_hidden()
                        .child(self.reader.clone()),
                )
                .into_any_element(),
            DocState::Video => div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(zpx(14.))
                .child(
                    div()
                        .id("document-play")
                        .debug_selector(|| "document-play".into())
                        .size(zpx(72.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(t.accent)
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .child(
                            gpui::svg()
                                .path("play.svg")
                                .size(zpx(32.))
                                .text_color(t.on_accent),
                        )
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(DocumentEvent::Play))),
                )
                .child(
                    div()
                        .text_color(t.muted)
                        .child("Plays in this computer's own player"),
                )
                .into_any_element(),
            DocState::Picture { .. } => match self.picture.clone() {
                Some(picture) => div()
                    .id("document-picture")
                    .size_full()
                    .child(picture)
                    .into_any_element(),
                None => div()
                    .p(zpx(24.))
                    .text_color(t.red)
                    .child(format!("Could not show {name}: it is no picture"))
                    .into_any_element(),
            },
        };
        div()
            .key_context("Document")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Back, _, cx| cx.emit(DocumentEvent::Close)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom(Zoom::In, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom(Zoom::Out, cx)))
            .on_action(cx.listener(|this, _: &ZoomFit, _, cx| this.zoom(Zoom::Fit, cx)))
            .flex_1()
            .min_h_0()
            .bg(t.bg)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    fn view<'a>(
        cx: &'a mut TestAppContext,
        path: &str,
    ) -> (Entity<DocumentView>, &'a mut VisualTestContext) {
        cx.update(inkuno_ui::assets::init_fonts);
        let doc = OpenDocument::new("c", path);
        cx.add_window_view(|_, cx| DocumentView::new(doc, Theme::light(), String::new(), cx))
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let _ = cx.update(|window, cx| window.draw(cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_markdown_file_opens_in_read_with_its_outline(cx: &mut TestAppContext) {
        let (view, cx) = view(cx, "notes/plan.md");
        draw(cx);
        view.read_with(cx, |v, _| assert_eq!(v.doc.state, DocState::Loading));
        let text = "# Plan\n\nIntro.\n\n## Steps\n\n1. one\n";
        view.update(cx, |v, cx| {
            v.answer(DocState::Ready { text: text.into() }, cx)
        });
        draw(cx);
        view.read_with(cx, |v, cx| {
            assert_eq!(v.mode(cx), Mode::Read);
            assert!(v.shows_outline(cx));
            assert_eq!(v.doc.name(), "plan.md");
        });
        view.update(cx, |v, cx| v.set_mode(Mode::Source, cx));
        draw(cx);
        view.read_with(cx, |v, cx| assert!(!v.shows_outline(cx)));
        view.update(cx, |v, cx| v.toggle_outline(cx));
        view.update(cx, |v, cx| v.set_mode(Mode::Read, cx));
        view.read_with(cx, |v, cx| assert!(!v.shows_outline(cx)));
    }

    #[gpui::test]
    fn links_are_followed_and_pictures_are_beside(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("hoomate-links-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("notes")).unwrap();
        std::fs::write(folder.join("notes/beds.svg"), "<svg/>").unwrap();
        let (view, cx) = view(cx, "notes/plan.md");
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let h = heard.clone();
        let _sub = cx.update(|_, cx| {
            cx.subscribe(&view, move |_, e: &DocumentEvent, _| {
                if let DocumentEvent::Follow(to) = e {
                    h.borrow_mut().push(to.clone());
                }
            })
        });
        let reader = view.read_with(cx, |v, _| v.reader.clone());
        for link in [
            Link::Url("https://a.org".into()),
            Link::Note {
                path: "beds.svg".into(),
                anchor: None,
            },
        ] {
            reader.update(cx, |_, cx| cx.emit(ReaderEvent::Open(link)));
        }
        cx.run_until_parked();
        assert_eq!(*heard.borrow(), ["https://a.org", "notes/beds.svg"]);

        // A drawing on this machine is drawn; its words are for when it is not.
        let root = folder.to_string_lossy().into_owned();
        let text = "<svg/>".to_string();
        for (root, dirs, shown) in [(root, 2, "![](<beds.svg>)"), (String::new(), 0, "<svg/>")] {
            view.update(cx, |v, cx| {
                v.open(OpenDocument::new("c", "notes/beds.svg"), root, cx);
                let found = v.file().map(|f| v.picture_dirs(&f).len());
                assert_eq!(found.unwrap_or_default(), dirs);
                v.answer(DocState::Ready { text: text.clone() }, cx);
                assert_eq!(v.reader.read(cx).text(cx), shown);
            });
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn other_text_shows_as_source(cx: &mut TestAppContext) {
        let (view, cx) = view(cx, "main.rs");
        view.update(cx, |v, cx| {
            v.answer(
                DocState::Ready {
                    text: "fn main() {}\n".into(),
                },
                cx,
            )
        });
        draw(cx);
        view.read_with(cx, |v, cx| assert_eq!(v.mode(cx), Mode::Source));
    }

    #[gpui::test]
    fn a_sent_picture_shows_as_a_picture(cx: &mut TestAppContext) {
        let (view, cx) = view(cx, "attachments/bed.jpg");
        view.update(cx, |v, cx| v.answer(DocState::Picture { bytes: png() }, cx));
        draw(cx);
        draw(cx);
        view.update(cx, |v, cx| {
            let p = v.picture.clone().expect("the picture is kept");
            // Inkuno's viewer decoded it and names it with its size.
            assert_eq!(p.read(cx).legend().as_deref(), Some("bed.jpg · 1 × 1 px"));
            // The zoom keys reach it: larger, then fitted again.
            let fitted = p.read(cx).shown();
            v.zoom(Zoom::In, cx);
            assert!(p.read(cx).shown() > fitted);
            v.zoom(Zoom::Fit, cx);
            assert_eq!(p.read(cx).shown(), fitted);
            assert!(!v.shows_outline(cx));
            // Nothing to copy as text.
            assert!(!v.copy(cx));
            // Another answer drops it.
            v.answer(DocState::Loading, cx);
            assert!(v.picture.is_none());
        });
    }

    #[gpui::test]
    fn bytes_that_are_no_picture_say_so(cx: &mut TestAppContext) {
        let (view, cx) = view(cx, "attachments/odd.png");
        view.update(cx, |v, cx| {
            v.answer(
                DocState::Picture {
                    bytes: b"not a picture".to_vec(),
                },
                cx,
            );
            assert!(v.picture.is_none());
        });
        draw(cx);
    }

    #[gpui::test]
    fn an_html_page_with_no_webview_shows_its_text_as_a_page(cx: &mut TestAppContext) {
        // No folder to serve it from (or the file is not on this machine): the reader draws
        // the page's text as Markdown, as before.
        let (view, cx) = view(cx, "report.html");
        view.update(cx, |v, cx| {
            v.answer(
                DocState::Ready {
                    text: "<h1>Kites</h1><p>Three <b>fit</b>.</p>".into(),
                },
                cx,
            );
            assert!(v.page.is_none());
            assert!(!v.shows_page(cx));
            assert_eq!(v.mode(cx), Mode::Read);
        });
        draw(cx);
    }

    #[gpui::test]
    fn an_html_page_without_a_webview_falls_back_to_its_text(cx: &mut TestAppContext) {
        cx.update(inkuno_ui::assets::init_fonts);
        let folder = std::env::temp_dir().join(format!("hoomate-page-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        std::fs::write(folder.join("sub/report.html"), "<h1>Kites</h1>").unwrap();
        let root = folder.to_string_lossy().into_owned();
        let doc = OpenDocument::new("c", "sub/report.html");
        let (view, cx) =
            cx.add_window_view(|_, cx| DocumentView::new(doc, Theme::light(), root.clone(), cx));
        let ready = |text: &str| DocState::Ready { text: text.into() };
        view.update(cx, |v, cx| {
            assert_eq!(v.file(), Some(folder.join("sub/report.html")));
            v.answer(ready("<h1>Kites</h1>"), cx);
            assert!(v.page.is_some());
        });
        draw(cx);
        draw(cx);
        // The test window has no native view to put a webview in (and Linux has none at all): the
        // failure is noted and the text is drawn instead.
        view.read_with(cx, |v, cx| {
            assert!(v.page_failed && !v.shows_page(cx));
            assert_eq!(v.mode(cx), Mode::Read);
        });
        let page = |v: &DocumentView| v.page.as_ref().map(Entity::entity_id);
        view.update(cx, |v, cx| {
            let first = page(v);
            // The same words keep the page; new ones, or a reload, build it again.
            v.answer(ready("<h1>Kites</h1>"), cx);
            assert_eq!(page(v), first);
            v.answer(ready("<h1>Two kites</h1>"), cx);
            let second = page(v);
            assert_ne!(second, first);
            v.forget_page();
            v.answer(ready("<h1>Two kites</h1>"), cx);
            assert_ne!(page(v), second);
            // A file that is not here is read as text.
            v.moved("c", "gone.html", root.clone());
            v.answer(ready("<h1>Kites</h1>"), cx);
            assert!(v.page.is_none() && v.file().is_none());
        });
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A 1×1 PNG.
    fn png() -> Vec<u8> {
        vec![
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9c, 0x63, 0x60, 0x60, 0x60, 0xf8, 0x0f, 0x00, 0x01, 0x04, 0x01, 0x00, 0x5f, 0xe5,
            0xc3, 0x4b, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ]
    }

    #[gpui::test]
    fn a_refusal_and_copy(cx: &mut TestAppContext) {
        let (view, cx) = view(cx, "plan.md");
        view.update(cx, |v, cx| {
            v.answer(
                DocState::Refused {
                    reason: "the file is not there any more".into(),
                },
                cx,
            );
            assert!(!v.copy(cx));
        });
        draw(cx);
        view.update(cx, |v, cx| {
            v.answer(
                DocState::Ready {
                    text: "# A\n".into(),
                },
                cx,
            );
            assert!(v.copy(cx));
        });
        assert_eq!(
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text())),
            Some("# A\n".to_string())
        );
    }

    #[gpui::test]
    fn escape_asks_to_close(cx: &mut TestAppContext) {
        let (view, cx) = view(cx, "plan.md");
        cx.update(|_, cx| cx.bind_keys(bindings()));
        let closed = std::rc::Rc::new(std::cell::Cell::new(false));
        let seen = closed.clone();
        cx.update(|_, cx| {
            cx.subscribe(&view, move |_, e: &DocumentEvent, _| {
                if matches!(e, DocumentEvent::Close) {
                    seen.set(true);
                }
            })
            .detach()
        });
        view.update_in(cx, |v, window, cx| window.focus(&v.focus_handle(cx), cx));
        draw(cx);
        cx.simulate_keystrokes("escape");
        assert!(closed.get());
    }
}

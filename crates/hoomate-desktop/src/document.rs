//! The document viewer: a result file from a channel's folder, drawn by Inkuno's read-only
//! Markdown view (Read, Live or Source), with an outline of its headings. It takes the task pane's
//! place, as in the v2 prototype; the band above it (name, modes, outline, copy, back) is the app's.
//!
//! The host reads the file (`open_document`); the view shows "Opening…" until the text comes, or
//! the host's reason when it refuses. A file that is not Markdown shows as Source.

use std::sync::Arc;

use gpui::{
    ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, Image, ImageFormat,
    ObjectFit, Window, WindowAppearance, div, img, prelude::*, px,
};
use hoomate_core::document::{DocState, OpenDocument};
use inkuno_markdown::reader::{Mode, Reader};

use crate::theme::Theme;

gpui::actions!(
    hoomate,
    [
        /// Escape: close the document, else the task.
        Back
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
    let text = Some("Document > Editor");
    vec![
        KeyBinding::new("escape", Back, doc),
        KeyBinding::new(w("cmd-c", "ctrl-c"), editor::Copy, text),
        KeyBinding::new(w("cmd-a", "ctrl-a"), editor::SelectAll, text),
    ]
}

/// Inkuno's colours for hoomate's light or dark theme.
fn inkuno_theme(t: Theme) -> inkuno_ui::theme::Theme {
    let appearance = if t.dark {
        WindowAppearance::Dark
    } else {
        WindowAppearance::Light
    };
    inkuno_ui::theme::Theme::of(&inkuno_logic::prefs::Prefs::parse(""), appearance)
}

pub enum DocumentEvent {
    Close,
}

pub struct DocumentView {
    pub doc: OpenDocument,
    reader: Entity<Reader>,
    /// The outline shows beside the text (when there is more than one heading and not in Source).
    pub outline: bool,
    /// The text was copied (the button shows a check until the next document).
    pub copied: bool,
    /// The last file shown was not Markdown, so the mode was set to Source for it.
    forced_source: bool,
    /// The open picture, made once from its bytes (a picture the person sent, say).
    picture: Option<Arc<Image>>,
    theme: Theme,
    focus: FocusHandle,
}

impl EventEmitter<DocumentEvent> for DocumentView {}

impl Focusable for DocumentView {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DocumentView {
    pub fn new(doc: OpenDocument, theme: Theme, cx: &mut Context<Self>) -> Self {
        let reader = cx.new(|cx| Reader::new(inkuno_theme(theme), cx));
        let mut this = DocumentView {
            doc: OpenDocument::new("", ""),
            reader,
            outline: true,
            copied: false,
            forced_source: false,
            picture: None,
            theme,
            focus: cx.focus_handle(),
        };
        this.open(doc, cx);
        this
    }

    /// Shows another document (or the same one again, read afresh).
    pub fn open(&mut self, doc: OpenDocument, cx: &mut Context<Self>) {
        self.doc = doc;
        self.copied = false;
        let state = self.doc.state.clone();
        self.answer(state, cx);
    }

    /// The host's answer for the open document.
    pub fn answer(&mut self, state: DocState, cx: &mut Context<Self>) {
        self.picture = match &state {
            DocState::Picture { bytes } => Some(Arc::new(Image::from_bytes(
                picture_format(bytes),
                bytes.clone(),
            ))),
            _ => None,
        };
        if let DocState::Ready { text } = &state {
            let markdown = self.doc.is_markdown();
            let text = text.clone();
            let forced = self.forced_source;
            self.reader.update(cx, |r, cx| {
                // Local pictures are not sent by the host yet: no folder to look them up in.
                r.show(text, Vec::new(), cx);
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

    pub fn mode(&self, cx: &gpui::App) -> Mode {
        self.reader.read(cx).mode()
    }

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
        self.copied = true;
        cx.notify();
        true
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        self.reader
            .update(cx, |r, cx| r.set_theme(inkuno_theme(theme), cx));
        cx.notify();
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
            .w(px(180.))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(t.border)
            .px(px(8.))
            .py(px(12.))
            .text_size(px(12.))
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
                    .pl(px(indent))
                    .pr(px(6.))
                    .py(px(3.))
                    .rounded(px(5.))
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

impl Render for DocumentView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let name = self.doc.name();
        let body = match &self.doc.state {
            DocState::Loading => div()
                .p(px(24.))
                .text_color(t.muted)
                .child(format!("Opening {name}…"))
                .into_any_element(),
            DocState::Refused { reason } => div()
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_color(t.red)
                        .child(format!("Could not open {name}")),
                )
                .child(div().text_color(t.muted).child(reason.clone()))
                .into_any_element(),
            DocState::Ready { .. } => div()
                .flex()
                .size_full()
                .min_h_0()
                .when(self.shows_outline(cx), |d| d.child(self.render_outline(cx)))
                .child(div().flex_1().min_w_0().h_full().child(self.reader.clone()))
                .into_any_element(),
            DocState::Picture { .. } => div()
                .id("document-picture")
                .size_full()
                .p(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .children(self.picture.clone().map(|p| {
                    img(p)
                        .max_w_full()
                        .max_h_full()
                        .object_fit(ObjectFit::ScaleDown)
                }))
                .into_any_element(),
        };
        div()
            .key_context("Document")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Back, _, cx| cx.emit(DocumentEvent::Close)))
            .flex_1()
            .min_h_0()
            .bg(t.bg)
            .child(body)
    }
}

/// GPUI's format for a picture's bytes (the host sends only pictures it knows).
fn picture_format(bytes: &[u8]) -> ImageFormat {
    match hoomate_core::attach::picture_kind(bytes) {
        Some("jpeg") => ImageFormat::Jpeg,
        Some("gif") => ImageFormat::Gif,
        Some("webp") => ImageFormat::Webp,
        _ => ImageFormat::Png,
    }
}

/// Read, Live and Source as one segmented control; the pressed one stands out.
pub fn modes(view: &Entity<DocumentView>, t: Theme, cx: &gpui::App) -> impl IntoElement {
    let current = view.read(cx).mode(cx);
    let source_only = !view.read(cx).doc.is_markdown();
    let mut seg = div()
        .flex()
        .flex_none()
        .p(px(2.))
        .rounded(px(7.))
        .bg(t.hover)
        .text_size(px(12.));
    for mode in Mode::ALL {
        let on = mode == current;
        let label = match mode {
            Mode::Read => "Read",
            Mode::Live => "Live",
            Mode::Source => "Source",
        };
        // A file that is not Markdown has only its source to show.
        let off = source_only && mode != Mode::Source;
        let view = view.clone();
        seg = seg.child(
            div()
                .id(label)
                .debug_selector(move || format!("mode-{label}"))
                .px(px(9.))
                .py(px(3.))
                .rounded(px(5.))
                .when(on, |d| {
                    d.bg(t.bg)
                        .text_color(t.text)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                })
                .when(!on, |d| d.text_color(t.muted))
                .when(off, |d| d.opacity(0.5))
                .when(!off, |d| {
                    d.cursor_pointer().on_click(move |_, _, cx| {
                        view.update(cx, |v, cx| v.set_mode(mode, cx));
                    })
                })
                .child(label),
        );
    }
    seg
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
        cx.add_window_view(|_, cx| DocumentView::new(doc, Theme::light(), cx))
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
        let jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 0];
        view.update(cx, |v, cx| {
            v.answer(
                DocState::Picture {
                    bytes: jpeg.clone(),
                },
                cx,
            )
        });
        draw(cx);
        view.update(cx, |v, cx| {
            let p = v.picture.clone().expect("the picture is kept");
            assert_eq!(p.format(), ImageFormat::Jpeg);
            assert!(!v.shows_outline(cx));
            // Nothing to copy as text.
            assert!(!v.copy(cx));
            // Another answer drops it.
            v.answer(DocState::Loading, cx);
            assert!(v.picture.is_none());
        });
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
            assert!(v.copied);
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

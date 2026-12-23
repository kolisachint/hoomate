//! The one-line input field: the composer, a task's reply, the pairing line. Its text is a
//! [`Line`] (cursor, selection, word moves, clipboard), and an input method composes in it.
//!
//! Copied from Inkuno (MIT, same author): `crates/inkuno/src/views/field.rs` at 98480cd. Changes:
//! its own Confirm and Dismiss actions, a placeholder, and no test-only accessor.

use std::{cell::Cell, ops::Range, rc::Rc};

use gpui::{
    App, Bounds, Context, ElementInputHandler, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, Pixels, Point, SharedString, TextLayout, UTF16Selection, Window, canvas, div,
    prelude::*,
};

use crate::{
    line::{self, Line},
    theme::Theme,
};

gpui::actions!(field, [Confirm, Dismiss]);

/// Enter confirms a field, Escape gives up.
pub fn bindings() -> Vec<gpui::KeyBinding> {
    vec![
        gpui::KeyBinding::new("enter", Confirm, Some("Field")),
        gpui::KeyBinding::new("escape", Dismiss, Some("Field")),
    ]
}

pub enum FieldEvent {
    /// Enter: the text is confirmed.
    Done,
    Cancel,
    /// The text changed: typed, erased, pasted, composed.
    Changed,
}

pub struct Field {
    focus: FocusHandle,
    pub line: Line,
    theme: Theme,
    /// The text as last drawn, to place the cursor on a click and the input method's window.
    layout: Option<TextLayout>,
    /// One line that scrolls to keep the cursor in sight (a search field), instead of wrapping (a card).
    scrolls: bool,
    /// How far it has scrolled, set after drawing.
    scroll: Rc<Cell<Pixels>>,
    /// Shown in grey while the field is empty.
    placeholder: SharedString,
}

impl EventEmitter<FieldEvent> for Field {}

impl Field {
    pub fn new(text: &str, theme: Theme, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            line: Line::new(text),
            theme,
            layout: None,
            scrolls: false,
            scroll: Rc::default(),
            placeholder: SharedString::default(),
        }
    }

    pub fn placeholder(mut self, text: &'static str) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Changes the grey hint, such as "Message Garden plan…" when the channel changes.
    pub fn set_placeholder(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        if text != self.placeholder {
            self.placeholder = text;
            cx.notify();
        }
    }

    /// Takes the text out, leaving the field empty (after sending it).
    pub fn take(&mut self, cx: &mut Context<Self>) -> String {
        let text = std::mem::take(&mut self.line).text;
        cx.notify();
        text
    }

    pub fn text(&self) -> &str {
        &self.line.text
    }

    /// Replaces the text (cursor at the end), keeping a multi-line field multi-line.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.line = if self.line.multiline {
            Line::multiline(text)
        } else {
            Line::new(text)
        };
        cx.notify();
    }

    /// Selects all of it, so typing replaces it (a name being changed).
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.line.select_all();
        cx.notify();
    }

    /// Several lines: Enter starts a new line instead of confirming (Settings' instructions).
    pub fn multiline(mut self) -> Self {
        self.line = Line::multiline(std::mem::take(&mut self.line.text));
        self
    }

    /// One line that scrolls to keep the cursor in sight: a long search never makes its bar grow.
    pub fn scrolling(mut self) -> Self {
        self.scrolls = true;
        self
    }

    /// The theme it is drawn in: the window's, once the theme changes.
    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }
}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        Some(self.line.text_utf16(range))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(self.line.utf16())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.line.marked_utf16()
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.line.unmark();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.line.commit(range, text);
        self.changed(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.line.compose(range, text, selected);
        self.changed(cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // The input method's window opens under the composed text.
        let layout = self.layout.as_ref()?;
        let at = layout.position_for_index(self.line.text_utf16(0..range.start).len())?;
        Some(Bounds::new(
            at,
            gpui::size(self.theme.px(2.), layout.line_height()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (Ok(at) | Err(at)) = self.layout.as_ref()?.index_for_position(point);
        Some(
            self.line.text[..at.min(self.line.text.len())]
                .encode_utf16()
                .count(),
        )
    }
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        // The caret is drawn only in a focused field: an unfocused one shows its text alone.
        let focused = self.focus.is_focused(window);
        let (focus, entity) = (self.focus.clone(), cx.entity());
        let input = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx)
            },
        )
        .size_0();
        let (shown, layout) = self.line.shown_with(t, focused);
        self.layout = Some(layout.clone());
        let placed = layout.clone();
        let field = div()
            // The palette's keys (Enter confirms, Escape gives up) and those of a line.
            .key_context("Field Line")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Confirm, _, cx| {
                if this.line.multiline {
                    this.line.insert("\n");
                    this.changed(cx);
                } else {
                    cx.emit(FieldEvent::Done);
                }
            }))
            .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(FieldEvent::Cancel)))
            // A click in the text puts the cursor there.
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    let (Ok(at) | Err(at)) = placed.index_for_position(e.position);
                    this.line.place(at);
                    cx.notify();
                }),
            );
        let field = line::keys(field, cx, |this| Some(&mut this.line), Self::changed)
            .flex_1()
            .min_w_0()
            .cursor_text()
            .child(input);
        if self.line.text.is_empty() && !self.placeholder.is_empty() {
            // The hint sits over the empty line; the caret still shows where typing goes.
            let hint = div()
                .absolute()
                .left_0()
                .top_0()
                .text_color(t.muted)
                .child(self.placeholder.clone());
            return field.relative().child(shown).child(hint);
        }
        if !self.scrolls {
            return field.child(shown);
        }
        // The cursor kept in sight: after drawing, the line moves by what it went out of the frame.
        let (scroll, at, room) = (self.scroll.clone(), self.line.cursor(), t.px(6.));
        let follow = canvas(
            |_, _, _| (),
            move |frame, _, window, _| {
                let Some(caret) = layout.position_for_index(at) else {
                    return;
                };
                let x = caret.x - layout.bounds().left();
                let was = scroll.get();
                let now = if x - was > frame.size.width - room {
                    x - frame.size.width + room
                } else if x < was {
                    x
                } else {
                    was
                };
                if now != was {
                    scroll.set(now.max(gpui::px(0.)));
                    window.refresh();
                }
            },
        );
        field
            .relative()
            .overflow_hidden()
            .whitespace_nowrap()
            .child(shown.flex_none().ml(-self.scroll.get()))
            .child(follow.absolute().inset_0())
    }
}

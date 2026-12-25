//! The parts every view is made of, so a task, an artefact or a decision looks the same wherever
//! it shows: the ring, the state marks, an artefact's row, a decision with its answers, an
//! agent's words with their lists and links, and the buttons. What they say comes from
//! `hoomate_core` (`board`, `artefacts`, `rich`).

use std::ops::Range;

use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, Entity, FontWeight, HighlightStyle, Hsla,
    InteractiveText, IntoElement, MouseButton, MouseDownEvent, PathBuilder, Rems, SharedString,
    Stateful, StyledText, UnderlineStyle, canvas, div, point, prelude::*, rems, svg,
};
use hoomate_core::artefacts::{ArtefactRow, FileKind};
use hoomate_core::board::{self, Progress, StateMark, Turn, WorkRow};
use hoomate_core::live::{Alive, Live};
use hoomate_core::reorganise::Node;
use hoomate_core::{ask, rich};
use hoomate_protocol::ClientMessage;

use super::{Hoomate, mono};
use crate::chrome::Tip;
use crate::device::{DeviceSettings, zpx};
use crate::field::Field;
use crate::theme::{Theme, mix};

/// A text size on the 14 px base: it follows Settings › Appearance and ⌘+ / ⌘−.
pub(super) fn fs(v: f32) -> Rems {
    rems(v / 14.)
}

/// How a button looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Main,
    Plain,
    Danger,
}

pub(super) fn emoji(e: &str, size: f32) -> Div {
    div()
        .flex_none()
        .w(zpx(size * 1.35))
        .flex()
        .justify_center()
        .text_size(zpx(size))
        .line_height(gpui::relative(1.2))
        .child(e.to_string())
}

pub(super) fn icon(name: &'static str, size: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(name)
        .size(zpx(size))
        .flex_none()
        .text_color(color)
}

/// The number of things that wait on the person.
pub(super) fn amber(t: Theme, n: usize) -> Div {
    div()
        .flex_none()
        .min_w(zpx(18.))
        .h(zpx(18.))
        .px(zpx(5.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(t.amber_soft)
        .text_color(t.amber)
        .text_size(fs(11.))
        .font_weight(FontWeight::BOLD)
        .child(n.to_string())
}

pub(super) fn dot(color: Hsla) -> Div {
    div().size(zpx(8.)).rounded_full().flex_none().bg(color)
}

/// A key's name on or beside a button.
pub(super) fn key_cap(t: Theme, k: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex_none()
        .px(zpx(4.))
        .rounded(zpx(4.))
        .border_1()
        .border_color(if color == t.faint {
            t.border
        } else {
            color.opacity(0.45)
        })
        .font_family(mono())
        .text_size(fs(11.))
        .line_height(gpui::relative(1.35))
        .text_color(color)
        .child(k.into())
}

/// How far a task is, as a ring. `color`: how what runs is doing; `None`: nothing runs.
pub(super) fn ring(
    t: Theme,
    size: f32,
    stroke: f32,
    part: f32,
    color: Option<Hsla>,
) -> impl IntoElement {
    let (width, part) = (zpx(stroke), part.clamp(0.03, 1.));
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let middle = b.center();
            let r = (b.size.width - width) / 2.;
            let mut arc = |part: f32, color: Hsla| {
                let steps = (64. * part).ceil().max(2.) as usize;
                let mut path = PathBuilder::stroke(width);
                for i in 0..=steps {
                    let a = std::f32::consts::TAU * part * i as f32 / steps as f32;
                    let at = point(middle.x + r * a.sin(), middle.y - r * a.cos());
                    if i == 0 {
                        path.move_to(at);
                    } else {
                        path.line_to(at);
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            };
            arc(1., t.border);
            if let Some(color) = color {
                arc(part, color);
            }
        },
    )
    .flex_none()
    .size(zpx(size))
}

/// The ring of a task at work, or a clock while it waits for a free place. Only an agent that does
/// something has the bright ring.
pub(super) fn work_mark(t: Theme, p: Progress, live: Option<&Live>) -> AnyElement {
    match live {
        None => icon("clock-l.svg", 17., t.faint).into_any_element(),
        Some(l) => ring(t, 18., 2.4, p.part(), Some(alive_color(t, l.alive))).into_any_element(),
    }
}

/// How a running agent is, as a color.
pub(super) fn alive_color(t: Theme, a: Alive) -> Hsla {
    match a {
        Alive::Working => t.accent,
        Alive::Quiet => t.muted,
        Alive::Stuck => t.amber,
        Alive::Away => t.faint,
    }
}

/// A state in a list: its emoji, or a dot (Settings › Appearance).
pub(super) fn state_mark(t: Theme, m: StateMark, emoji_on: bool, size: f32) -> AnyElement {
    if emoji_on {
        return emoji(board::mark_emoji(m), size)
            .when(m == StateMark::Finished, |d| d.opacity(0.5))
            .into_any_element();
    }
    let d = div().size(zpx(8.)).mx(zpx(4.)).rounded_full().flex_none();
    match m {
        StateMark::Working | StateMark::InLine => d.bg(t.accent),
        StateMark::NeedsYou | StateMark::Stuck => d.bg(t.amber_line),
        StateMark::Stopped => d.bg(t.red),
        StateMark::New => d.bg(t.new),
        StateMark::Finished => d.border_1().border_color(t.faint),
    }
    .into_any_element()
}

/// An artefact's kind in a few letters.
pub(super) fn tag(t: Theme, text: &str, kind: FileKind, small: bool) -> Div {
    let hex =
        |light: u32, dark: u32| -> Hsla { gpui::rgb(if t.dark { dark } else { light }).into() };
    let color = match kind {
        FileKind::Document => t.accent,
        FileKind::Page => hex(0xc2410c, 0xf59e6b),
        FileKind::Table => hex(0x0b6477, 0x66d9e8),
        FileKind::Picture => hex(0x2b8a3e, 0x7bd88f),
        FileKind::Video => hex(0xa61e4d, 0xf783ac),
        FileKind::Other => t.muted,
    };
    div()
        .flex_none()
        .when(!small, |d| d.w(zpx(40.)).h(zpx(20.)))
        .when(small, |d| d.px(zpx(4.)).h(zpx(16.)))
        .flex()
        .items_center()
        .justify_center()
        .rounded(zpx(5.))
        .bg(color.opacity(if t.dark { 0.18 } else { 0.13 }))
        .text_color(color)
        .font_family(mono())
        .font_weight(FontWeight::BOLD)
        .text_size(fs(if small { 9. } else { 9.5 }))
        .child(text.to_string())
}

pub(super) fn tag_of(t: Theme, a: &ArtefactRow, small: bool) -> Div {
    tag(t, &a.tag, a.kind, small)
}

/// A rounded list: rows with thin lines between them.
pub(super) fn list(t: Theme, rows: Vec<AnyElement>) -> Div {
    let n = rows.len();
    div()
        .w_full()
        .flex()
        .flex_col()
        .rounded(zpx(12.))
        .border_1()
        .border_color(t.border)
        .bg(t.card)
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(move |(i, r)| {
            div()
                .w_full()
                .when(i > 0 && i < n, |d| d.border_t_1().border_color(t.border))
                .child(r)
        }))
}

/// A heading over a part of a page.
pub(super) fn heading(t: Theme, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(fs(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.muted)
        .child(text.into())
}

/// Words that say a list is empty.
pub(super) fn quiet(t: Theme, text: impl Into<SharedString>) -> Div {
    div()
        .py(zpx(12.))
        .px(zpx(4.))
        .text_size(fs(13.))
        .text_color(t.muted)
        .child(text.into())
}

/// Bold `text` that gives way with dots when there is no room.
pub(super) fn strong(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

impl Hoomate {
    pub(super) fn emoji_on(&self, cx: &gpui::App) -> bool {
        cx.global::<DeviceSettings>().emoji_states
    }

    pub(super) fn tip(
        el: Stateful<Div>,
        text: impl Into<String> + Clone + 'static,
    ) -> Stateful<Div> {
        el.tooltip(move |_, cx| {
            let text: String = text.clone().into();
            cx.new(|_| Tip(text)).into()
        })
    }

    pub(super) fn button(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        look: Look,
        key: Option<&'static str>,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let t = self.theme;
        let (bg, fg, border) = match look {
            Look::Main => (t.accent, t.on_accent, t.accent),
            Look::Plain => (t.bg, t.text, t.border),
            Look::Danger => (t.bg, t.red, t.border),
        };
        let cap = if look == Look::Main {
            t.on_accent
        } else {
            t.faint
        };
        div()
            .id(id.into())
            .h(zpx(30.))
            .px(zpx(11.))
            .flex()
            .flex_none()
            .items_center()
            .gap(zpx(6.))
            .rounded(zpx(7.))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_size(fs(12.5))
            .when(look == Look::Main, |d| {
                d.font_weight(FontWeight::SEMIBOLD)
                    .hover(|s| s.opacity(0.9))
            })
            .when(look != Look::Main, |d| d.hover(|s| s.bg(t.hover)))
            .cursor_pointer()
            .when_some(key, |d, k| d.child(key_cap(t, k, cap)))
            .child(label.into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                on(this, window, cx);
                cx.notify();
            }))
    }

    /// Accent words that do something, such as "Mark all as seen".
    pub(super) fn link(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let t = self.theme;
        div()
            .id(id.into())
            .flex_none()
            .text_size(fs(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.accent)
            .cursor_pointer()
            .hover(|s| s.opacity(0.75))
            .child(label.into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                on(this, window, cx);
                cx.notify();
            }))
    }

    /// A round button with an icon and words, such as "＋ Add".
    pub(super) fn small_button(
        &self,
        id: &'static str,
        name: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let t = self.theme;
        self.button(id, "", Look::Plain, None, cx, on)
            .h(zpx(26.))
            .px(zpx(9.))
            .gap(zpx(4.))
            .child(icon(name, 13., t.muted))
            .child(label)
    }

    /// The folded or open heading of a part: "Decided 12 Show".
    pub(super) fn fold_heading(
        &self,
        key: &'static str,
        title: &'static str,
        n: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = self.theme;
        let open = self.open.contains(key);
        div()
            .id(key)
            .w_full()
            .flex()
            .items_center()
            .gap(zpx(5.))
            .cursor_pointer()
            .child(heading(t, title))
            .child(
                div()
                    .text_size(fs(12.5))
                    .text_color(t.faint)
                    .child(n.to_string()),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(fs(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.accent)
                    .child(if open { "Hide" } else { "Show" }),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.flip(key);
                cx.notify();
            }))
    }

    /// Opens or closes something that folds.
    pub(super) fn flip(&mut self, key: &str) {
        if !self.open.remove(key) {
            self.open.insert(key.to_string());
        }
    }

    /// The rename field in the place of a name.
    pub(super) fn rename_box(&self, size: f32) -> Div {
        let t = self.theme;
        div()
            .flex_1()
            .min_w_0()
            .h(zpx(size + 11.))
            .px(zpx(6.))
            .flex()
            .items_center()
            .rounded(zpx(5.))
            .border_1()
            .border_color(t.accent)
            .bg(t.bg)
            .text_size(fs(size))
            .font_weight(FontWeight::NORMAL)
            .text_color(t.text)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.org.rename_field().clone())
    }

    pub(super) fn field_box(&self, field: &Entity<Field>) -> Div {
        let t = self.theme;
        div()
            .min_h(zpx(34.))
            .px(zpx(9.))
            .py(zpx(6.))
            .flex()
            .items_center()
            .rounded(zpx(7.))
            .border_1()
            .border_color(t.border)
            .bg(t.bg)
            .text_size(fs(13.5))
            .text_color(t.text)
            .child(field.clone())
    }

    /// A right click opens the thing's menu.
    pub(super) fn with_menu(
        &self,
        el: Stateful<Div>,
        node: Node,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        el.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.open_menu(node.clone(), e.position, cx);
            }),
        )
    }

    /// The ⋯ at the end of a row.
    pub(super) fn more_button(
        &self,
        id: impl Into<ElementId>,
        node: Node,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = self.theme;
        div()
            .id(id.into())
            .size(zpx(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(zpx(7.))
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(icon("more-l.svg", 18., t.muted))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.open_menu(node.clone(), e.position(), cx);
            }))
    }

    /// The pin on an answer, a result or a line of the context.
    pub(super) fn pin_button(
        &self,
        id: impl Into<ElementId>,
        node: Node,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = self.theme;
        let el = div()
            .id(id.into())
            .size(zpx(26.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(zpx(7.))
            .cursor_pointer()
            .when(on, |d| d.bg(t.selection))
            .hover(|s| s.bg(t.hover))
            .child(icon("pin.svg", 15., if on { t.accent } else { t.faint }))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some((channel_id, kind, id)) =
                    hoomate_core::reorganise::in_context(&this.ws, &node)
                {
                    this.ask_host(ClientMessage::Pin {
                        channel_id,
                        kind,
                        id,
                        on: !on,
                    });
                }
                cx.notify();
            }));
        Self::tip(
            el,
            if on {
                "Pinned. It stays when you start fresh"
            } else {
                "Pin, so it stays when you start fresh"
            },
        )
    }

    // ---- an artefact ------------------------------------------------------------------------

    /// One artefact: its tag, its name and where it is from. The same row on Home, in a chat, in
    /// a task and in Artefacts. `wide`: the line stands at the end instead of under the name.
    pub(super) fn artefact_row(
        &self,
        key: &str,
        a: &ArtefactRow,
        wide: bool,
        more: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let node = Node::Artefact(a.id.clone());
        let id = a.id.clone();
        let name = div()
            .flex()
            .items_center()
            .gap(zpx(7.))
            .min_w_0()
            .child(strong(a.name.clone()))
            .when(a.fresh, |d| d.child(dot(t.new)));
        let detail = div()
            .min_w_0()
            .truncate()
            .text_size(fs(12.5))
            .text_color(t.muted)
            .child(a.detail.clone());
        let words = if wide {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(zpx(12.))
                .child(name.flex_1())
                .child(detail.flex_none().max_w(gpui::relative(0.46)))
        } else {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(name)
                .child(detail)
        };
        let el = div()
            .id(SharedString::from(format!("art-{key}-{}", a.id)))
            .w_full()
            .px(zpx(12.))
            .py(zpx(8.))
            .flex()
            .items_center()
            .gap(zpx(11.))
            .text_size(fs(13.5))
            .text_color(t.text)
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(tag_of(t, a, false))
            .child(words)
            .map(|d| {
                if more {
                    d.child(self.more_button(
                        SharedString::from(format!("art-more-{key}-{}", a.id)),
                        node.clone(),
                        cx,
                    ))
                } else {
                    d.child(icon("chevron-right.svg", 12., t.faint))
                }
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.open_artefact(id.clone(), window, cx);
            }));
        self.with_menu(el, node, cx).into_any_element()
    }

    /// Artefacts under a message or a result.
    pub(super) fn artefact_list(
        &self,
        key: &str,
        rows: &[ArtefactRow],
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let rows: Vec<AnyElement> = rows
            .iter()
            .map(|a| self.artefact_row(key, a, false, false, cx))
            .collect();
        (!rows.is_empty()).then(|| list(self.theme, rows))
    }

    /// An artefact as a small button.
    pub(super) fn artefact_chip(
        &self,
        id: impl Into<ElementId>,
        a: &ArtefactRow,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = a.id.clone();
        self.chip(id, cx, move |this, window, cx| {
            this.open_artefact(open.clone(), window, cx)
        })
        .child(tag_of(self.theme, a, true))
        .child(div().min_w_0().truncate().child(label.into()))
    }

    pub(super) fn chip(
        &self,
        id: impl Into<ElementId>,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let t = self.theme;
        div()
            .id(id.into())
            .max_w(zpx(230.))
            .h(zpx(25.))
            .px(zpx(8.))
            .flex()
            .items_center()
            .gap(zpx(5.))
            .rounded(zpx(6.))
            .border_1()
            .border_color(t.border)
            .bg(t.bg)
            .text_size(fs(12.))
            .text_color(t.text)
            .cursor_pointer()
            .hover(|s| s.border_color(t.accent))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                on(this, window, cx);
                cx.notify();
            }))
    }

    // ---- what the agents do --------------------------------------------------------------------

    /// One line on a task at work: ring, title, step, and how far.
    pub(super) fn work_row(
        &self,
        key: &str,
        w: &WorkRow,
        with_channel: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let id = w.task_id.clone();
        self.line_row(
            SharedString::from(format!("work-{key}-{}", w.task_id)),
            work_mark(t, w.progress, w.live.as_ref()),
            &w.title,
            &w.step,
            with_channel.then_some(w.channel_emoji.as_str()),
            if w.in_line {
                "in line".into()
            } else {
                w.progress.short()
            },
            cx,
            move |this, _, cx| this.open_task(id.clone(), false, cx),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn line_row(
        &self,
        id: impl Into<ElementId>,
        mark: AnyElement,
        title: &str,
        line: &str,
        channel: Option<&str>,
        end: String,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let t = self.theme;
        div()
            .id(id.into())
            .w_full()
            .px(zpx(13.))
            .py(zpx(8.))
            .flex()
            .items_center()
            .gap(zpx(9.))
            .text_size(fs(13.5))
            .text_color(t.text)
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(mark)
            .child(
                strong(title.to_string())
                    .flex_shrink_1()
                    .max_w(gpui::relative(0.58)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(fs(12.5))
                    .text_color(t.muted)
                    .child(line.to_string()),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(zpx(6.))
                    .text_size(fs(12.))
                    .text_color(t.faint)
                    .when_some(channel, |d, e| d.child(emoji(e, 12.)))
                    .child(end),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                on(this, window, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    // ---- a decision --------------------------------------------------------------------------

    /// What waits on the person: the question with its answers, or a stop with its actions.
    /// `key` keeps the ids of the same turn apart in two places; `keys`: 1, 2 and 3 answer it.
    pub(super) fn turn_block(
        &self,
        key: &str,
        turn: &Turn,
        keys: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.theme;
        let cap = |i: usize| keys.then(|| ["1", "2", "3"].get(i).copied()).flatten();
        let id = |w: &str, i: usize| SharedString::from(format!("{w}-{key}-{}-{i}", turn.key));
        let mut out = div().flex().flex_col().child(
            div()
                .mt(zpx(4.))
                .text_size(fs(15.))
                .line_height(gpui::relative(1.4))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text)
                .child(turn.question.clone()),
        );
        if turn.stopped {
            let Some(task) = turn.task_id.clone() else {
                return out;
            };
            let (a, b, c) = (task.clone(), task.clone(), task);
            return out.child(
                div()
                    .mt(zpx(10.))
                    .flex()
                    .flex_wrap()
                    .gap(zpx(7.))
                    .child(self.button(
                        id("resume", 0),
                        "Resume",
                        Look::Main,
                        cap(0),
                        cx,
                        move |this, _, _| {
                            this.ask_host(ClientMessage::Resume { task_id: a.clone() })
                        },
                    ))
                    .child(self.button(
                        id("again", 1),
                        "Start again",
                        Look::Plain,
                        cap(1),
                        cx,
                        move |this, _, _| {
                            this.ask_host(ClientMessage::Restart { task_id: b.clone() })
                        },
                    ))
                    .child(self.button(
                        id("drop", 2),
                        "Drop it",
                        Look::Danger,
                        cap(2),
                        cx,
                        move |this, _, _| {
                            this.ask_host(ClientMessage::Close { task_id: c.clone() })
                        },
                    )),
            );
        }
        if !turn.detail.is_empty() {
            let fold = format!("detail:{key}:{}", turn.key);
            let shown = self.open.contains(&fold);
            out = out
                .child(div().flex().mt(zpx(4.)).child(self.link(
                    id("details", 0),
                    if shown {
                        "Hide details"
                    } else {
                        "Show details"
                    },
                    cx,
                    move |this, _, _| this.flip(&fold),
                )))
                .when(shown, |d| {
                    d.child(
                        div()
                            .mt(zpx(6.))
                            .px(zpx(10.))
                            .py(zpx(8.))
                            .rounded(zpx(8.))
                            .bg(t.surface)
                            .font_family(mono())
                            .text_size(fs(12.))
                            .text_color(t.text)
                            .children(turn.detail.lines().map(|l| div().child(l.to_string()))),
                    )
                });
        }
        let answer = |option: &str| {
            let (turn, option) = (turn.clone(), option.to_string());
            move |this: &mut Self, _: &mut gpui::Window, _: &mut Context<Self>| {
                this.answer(&turn, &option)
            }
        };
        if turn.approval {
            let buttons = turn.choices.iter().enumerate().map(|(i, c)| {
                let look = if c.danger {
                    Look::Danger
                } else if i == 0 {
                    Look::Main
                } else {
                    Look::Plain
                };
                self.button(
                    id("answer", i),
                    c.label.clone(),
                    look,
                    cap(i),
                    cx,
                    answer(&c.id),
                )
            });
            let buttons: Vec<_> = buttons.collect();
            return out.child(
                div()
                    .mt(zpx(10.))
                    .flex()
                    .flex_wrap()
                    .gap(zpx(7.))
                    .children(buttons),
            );
        }
        let rows: Vec<AnyElement> = turn
            .choices
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let on = answer(&c.id);
                div()
                    .id(id("option", i))
                    .w_full()
                    .px(zpx(11.))
                    .py(zpx(8.))
                    .flex()
                    .items_center()
                    .gap(zpx(8.))
                    .rounded(zpx(9.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.card)
                    .cursor_pointer()
                    .hover(|s| s.border_color(t.accent))
                    .text_size(fs(13.5))
                    .text_color(t.text)
                    .when_some(cap(i), |d, k| d.child(key_cap(t, k, t.faint)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(c.label.clone()),
                            )
                            .when(!c.detail.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(fs(12.5))
                                        .text_color(t.muted)
                                        .child(c.detail.clone()),
                                )
                            }),
                    )
                    .when(c.suggested, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(fs(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.accent)
                                .child("Suggested"),
                        )
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        on(this, window, cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        out.child(
            div()
                .mt(zpx(10.))
                .flex()
                .flex_col()
                .gap(zpx(6.))
                .children(rows),
        )
    }

    /// Sends the answer to a turn's question.
    pub(super) fn answer(&mut self, turn: &Turn, option: &str) {
        let Some(ask_id) = turn.ask_id.clone() else {
            return;
        };
        if option == hoomate_core::needs::OPEN_SETTINGS
            && let Some(place) = hoomate_protocol::place_of_need(&ask_id)
        {
            self.fix_need(
                &hoomate_core::needs::About::Folder(place.into()),
                hoomate_core::needs::Fix::Settings,
            );
            return;
        }
        let option_id = option.to_string();
        self.send(match &turn.task_id {
            Some(task_id) => ClientMessage::Answer {
                task_id: task_id.clone(),
                ask_id,
                option_id,
            },
            None => ClientMessage::AnswerChannel {
                channel_id: turn.channel_id.clone(),
                ask_id,
                option_id,
            },
        });
    }

    // ---- words -------------------------------------------------------------------------------

    /// An agent's words, drawn: paragraphs, lists, headings, code, bold and links.
    pub(super) fn rich_text(
        &self,
        key: &str,
        channel: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.theme;
        let mut out = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .text_size(fs(13.5))
            .line_height(gpui::relative(1.5))
            .text_color(t.text);
        for (i, line) in rich::lines(text).into_iter().enumerate() {
            let words = self.rich_line(
                SharedString::from(format!("rich-{key}-{i}")),
                channel,
                &line,
                cx,
            );
            let row = div()
                .min_w_0()
                .when(line.gap, |d| d.mt(zpx(7.)))
                .when(line.depth > 0, |d| d.pl(zpx(16. * line.depth as f32)));
            out = out.child(match line.kind {
                rich::LineKind::Text | rich::LineKind::Number => row.child(words),
                rich::LineKind::Heading => row.font_weight(FontWeight::SEMIBOLD).child(words),
                rich::LineKind::Bullet => row
                    .flex()
                    .gap(zpx(7.))
                    .child(div().flex_none().text_color(t.muted).child("•"))
                    .child(div().flex_1().min_w_0().child(words)),
                rich::LineKind::Code => row
                    .px(zpx(8.))
                    .bg(mix(t.surface, t.text, 0.05))
                    .font_family(mono())
                    .text_size(fs(12.))
                    .child(words),
            });
        }
        out
    }

    fn rich_line(
        &self,
        id: SharedString,
        channel: &str,
        line: &rich::RichLine,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let mut text = String::new();
        let mut looks: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        let mut links: Vec<(Range<usize>, String)> = Vec::new();
        for s in &line.spans {
            let at = text.len()..text.len() + s.text.len();
            text.push_str(&s.text);
            let mut look = HighlightStyle::default();
            if s.bold {
                look.font_weight = Some(FontWeight::SEMIBOLD);
            }
            if s.code {
                look.background_color = Some(mix(t.surface, t.text, 0.07));
            }
            if !s.link.is_empty() {
                look.color = Some(t.accent);
                look.underline = Some(UnderlineStyle {
                    thickness: gpui::px(1.),
                    color: Some(t.accent.opacity(0.4)),
                    wavy: false,
                });
                links.push((at.clone(), s.link.clone()));
            }
            if look != HighlightStyle::default() {
                looks.push((at, look));
            }
        }
        if text.is_empty() {
            text.push(' ');
        }
        let styled = StyledText::new(text).with_highlights(looks);
        if links.is_empty() {
            return styled.into_any_element();
        }
        let (ranges, targets): (Vec<_>, Vec<_>) = links.into_iter().unzip();
        let (this, channel) = (cx.entity(), channel.to_string());
        InteractiveText::new(id, styled)
            .on_click(ranges, move |i, window, cx| {
                let to = targets[i].clone();
                let channel = channel.clone();
                this.update(cx, |this, cx| this.follow(&channel, &to, window, cx));
            })
            .into_any_element()
    }

    /// A link in an agent's words: the web in the browser, a file in the viewer.
    pub(crate) fn follow(
        &mut self,
        channel: &str,
        to: &str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if to.starts_with("https://") || to.starts_with("http://") {
            cx.open_url(to);
        } else if !to.contains("://") && !to.starts_with('#') {
            let path = to.strip_prefix("file:").unwrap_or(to);
            let path = path.split('#').next().unwrap_or(path);
            match hoomate_core::artefacts::by_path(&self.ws, channel, path).map(|a| a.id.clone()) {
                Some(id) => self.open_artefact(id, window, cx),
                None => self.open_file(channel.to_string(), path.to_string(), window, cx),
            }
        }
        cx.notify();
    }

    /// A row's picture in Ask or find and in Now.
    pub(super) fn ask_icon(&self, i: &ask::Icon, accent: bool, cx: &gpui::App) -> AnyElement {
        let t = self.theme;
        let color = if accent { t.accent } else { t.muted };
        let name = match i {
            ask::Icon::Find => "find.svg",
            ask::Icon::Send => "send.svg",
            ask::Icon::Clock => "clock-l.svg",
            ask::Icon::Chat => "chat.svg",
            ask::Icon::Gear => "gear.svg",
            ask::Icon::Place(p) => super::place_icon(*p),
            ask::Icon::Emoji(e) => return emoji(e, 15.).into_any_element(),
            ask::Icon::Mark(m) => return state_mark(t, *m, self.emoji_on(cx), 14.),
            ask::Icon::Tag(g) => {
                return tag(
                    t,
                    g,
                    FileKind::of(&format!("x.{}", g.to_lowercase())),
                    false,
                )
                .w(zpx(34.))
                .into_any_element();
            }
        };
        icon(name, 18., color).into_any_element()
    }
}

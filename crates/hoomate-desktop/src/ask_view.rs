//! Ask or find (⌘K): one box over the window that asks, schedules or goes somewhere. And Now:
//! what the agents do, what waits and what was open last, over the foot of the sidebar. The rows
//! come from `hoomate_core::{ask, board}`.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, MouseButton, ScrollHandle, Window,
    div, prelude::*,
};
use hoomate_core::ask::{self, Around, AskRow, Go};
use hoomate_core::board;
use hoomate_core::places::PlaceId;
use hoomate_core::when;
use hoomate_core::words::{OFFLINE, channel_name};
use hoomate_protocol::{AskMode, ClientMessage};

use super::parts::{amber, fs, icon, key_cap, list, strong};
use super::{Hoomate, View, key};
use crate::device::zpx;
use crate::field::FieldEvent;

gpui::actions!(ask, [AskUp, AskDown]);

/// Up and Down move through the rows while the words are typed.
pub fn bindings() -> Vec<gpui::KeyBinding> {
    let ask = Some("Ask");
    vec![
        gpui::KeyBinding::new("up", AskUp, ask),
        gpui::KeyBinding::new("down", AskDown, ask),
        gpui::KeyBinding::new("ctrl-p", AskUp, ask),
        gpui::KeyBinding::new("tab", AskDown, ask),
    ]
}

#[derive(Default)]
pub(super) struct AskState {
    pub open: bool,
    /// The row Return takes.
    at: usize,
    /// The person's own pick of where the words go: a channel, or a new chat (empty).
    picked: Option<String>,
    /// The channels to pick from are shown.
    picking: bool,
    scroll: ScrollHandle,
}

const WIDTH: f32 = 600.;
/// How many running tasks Now lists.
const NOW_WORK: usize = 5;
const NOW_RECENT: usize = 6;

impl Hoomate {
    pub(super) fn ask_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.ask.open;
        self.close_layers();
        if was {
            window.focus(&self.focus, cx);
        } else {
            self.ask = AskState {
                open: true,
                ..AskState::default()
            };
            self.ask_field.update(cx, |f, cx| f.set_text("", cx));
            let f = gpui::Focusable::focus_handle(self.ask_field.read(cx), cx);
            window.focus(&f, cx);
        }
        cx.notify();
    }

    fn ask_rows(&self, cx: &gpui::App) -> Vec<AskRow> {
        let around = Around {
            from: match &self.view {
                View::Channel(c) => Some(c.clone()),
                View::Place(_) => None,
            },
            picked: self.ask.picked.clone(),
            recent: self.recent.clone(),
        };
        let words = self.ask_field.read(cx).text();
        ask::rows(&self.ws, words, &around, self.now(), &self.zone)
    }

    pub(super) fn ask_event(
        &mut self,
        e: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match e {
            FieldEvent::Changed => {
                self.ask.at = 0;
                self.ask.scroll.scroll_to_item(0);
            }
            FieldEvent::Cancel => {
                self.ask.open = false;
                window.focus(&self.focus, cx);
            }
            FieldEvent::Done => self.ask_run(self.ask.at, window, cx),
        }
        cx.notify();
    }

    fn ask_move(&mut self, down: bool, cx: &mut Context<Self>) {
        let n = self.ask_rows(cx).len();
        self.ask.at = if down {
            (self.ask.at + 1).min(n.saturating_sub(1))
        } else {
            self.ask.at.saturating_sub(1)
        };
        self.ask.scroll.scroll_to_item(self.ask.at);
        cx.notify();
    }

    fn ask_run(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.ask_rows(cx).into_iter().nth(i) else {
            return;
        };
        match row.go {
            Go::Fill(words) => {
                self.ask_field.update(cx, |f, cx| f.set_text(&words, cx));
                self.ask.at = 0;
            }
            Go::Send { channel_id, rule } => {
                if self.offline() {
                    self.org.say(OFFLINE);
                    return;
                }
                let words = self.ask_field.read(cx).text().trim().to_string();
                self.ask.open = false;
                window.focus(&self.focus, cx);
                match (channel_id, rule) {
                    (Some(c), Some(rule)) => {
                        let what = when::scan(&words, self.now(), &self.zone)
                            .map(|f| f.rest)
                            .filter(|r| !r.is_empty())
                            .unwrap_or(words);
                        self.schedule(None, c.clone(), what, rule, true);
                        self.show_channel(c);
                    }
                    (Some(c), None) => {
                        self.send(ClientMessage::Ask {
                            channel_id: c.clone(),
                            text: words,
                            task_id: None,
                            mode: AskMode::Auto,
                            attachments: Vec::new(),
                        });
                        self.show_channel(c);
                        self.feed_scroll.scroll_to_bottom();
                    }
                    (None, _) => {
                        let id = self.start_chat(words, Vec::new());
                        self.show_channel(id);
                    }
                }
            }
            go => {
                self.ask.open = false;
                window.focus(&self.focus, cx);
                self.go_to(go, window, cx);
            }
        }
        cx.notify();
    }

    /// Goes where a row leads.
    fn go_to(&mut self, go: Go, window: &mut Window, cx: &mut Context<Self>) {
        match go {
            Go::Place(p) => self.show_place(p),
            Go::Channel(c) => self.show_channel(c),
            Go::Task(t) => self.open_task(t, false, cx),
            Go::Artefact(a) => self.open_artefact(a, window, cx),
            Go::Settings => crate::settings::open(cx),
            Go::Fill(_) | Go::Send { .. } => {}
        }
    }

    pub(super) fn render_ask(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let typed = !self.ask_field.read(cx).text().trim().is_empty();
        let rows = self.ask_rows(cx);
        let at = self.ask.at.min(rows.len().saturating_sub(1));
        let mut drawn: Vec<AnyElement> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            drawn.push(self.ask_row(i, r, i == at, typed, cx));
        }
        let room = (window.viewport_size().height - zpx(96. + 110. + 24.)).min(zpx(440.));
        div()
            .id("ask-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .justify_center()
            .items_start()
            .pt(zpx(96.))
            .bg(gpui::black().opacity(if t.dark { 0.45 } else { 0.18 }))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.ask.open = false;
                    window.focus(&this.focus, cx);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .key_context("Ask")
                    .on_action(cx.listener(|this, _: &AskUp, _, cx| this.ask_move(false, cx)))
                    .on_action(cx.listener(|this, _: &AskDown, _, cx| this.ask_move(true, cx)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .w(zpx(WIDTH))
                    .max_w(gpui::relative(0.92))
                    .flex()
                    .flex_col()
                    .rounded(zpx(16.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.bg)
                    .shadow_lg()
                    .overflow_hidden()
                    .child(
                        div()
                            .h(zpx(50.))
                            .px(zpx(16.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(zpx(10.))
                            .border_b_1()
                            .border_color(t.border)
                            .text_size(fs(16.))
                            .child(icon("find.svg", 19., t.muted))
                            .child(self.ask_field.clone()),
                    )
                    .child(
                        div()
                            .id("ask-list")
                            .max_h(room)
                            .overflow_y_scroll()
                            .track_scroll(&self.ask.scroll)
                            .p(zpx(7.))
                            .children(drawn),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(zpx(16.))
                            .py(zpx(8.))
                            .border_t_1()
                            .border_color(t.border)
                            .text_size(fs(12.))
                            .text_color(t.faint)
                            .child("Return sends or opens. ↑ ↓ choose. Esc closes."),
                    ),
            )
            .into_any_element()
    }

    fn ask_row(
        &self,
        i: usize,
        r: &AskRow,
        on: bool,
        typed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let sends = matches!(r.go, Go::Send { .. });
        let cap = match &r.go {
            Go::Place(p) if !typed => Some(key(&format!("⌘{}", p.number()))),
            Go::Settings => Some(key("⌘,")),
            _ => None,
        };
        let row = div()
            .id(("ask-row", i))
            .w_full()
            .px(zpx(10.))
            .py(zpx(6.))
            .flex()
            .items_center()
            .gap(zpx(11.))
            .rounded(zpx(9.))
            .text_size(fs(13.5))
            .cursor_pointer()
            .when(on, |d| d.bg(t.selection))
            .when(!on, |d| d.hover(|s| s.bg(t.hover)))
            .child(
                div()
                    .w(zpx(34.))
                    .flex()
                    .flex_none()
                    .justify_center()
                    .child(self.ask_icon(&r.icon, sends, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(strong(r.title.clone()))
                    .when(!r.detail.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(fs(12.5))
                                .text_color(t.muted)
                                .child(r.detail.clone()),
                        )
                    }),
            )
            .when(sends, |d| {
                d.child(self.link("ask-where", "Change channel", cx, |this, _, _| {
                    this.ask.picking = !this.ask.picking
                }))
            })
            .when_some(cap, |d, k| d.child(key_cap(t, k, t.faint)))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.ask_run(i, window, cx);
            }));
        let (scheduled, to) = match &r.go {
            Go::Send { channel_id, rule } => (rule.is_some(), channel_id.clone()),
            _ => (false, None),
        };
        div()
            .when(!r.head.is_empty(), |d| {
                d.child(
                    div()
                        .px(zpx(10.))
                        .pt(zpx(9.))
                        .pb(zpx(4.))
                        .text_size(fs(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.faint)
                        .child(r.head.clone()),
                )
            })
            .child(row)
            .when(sends && self.ask.picking, |d| {
                d.child(self.ask_targets(scheduled, to.as_deref(), cx))
            })
            .into_any_element()
    }

    /// Where the words can go: a new chat (not for a schedule), or a channel.
    fn ask_targets(
        &self,
        scheduled: bool,
        to: Option<&str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let mut places: Vec<(String, String)> = Vec::new();
        if !scheduled {
            places.push((String::new(), "💬 New chat".into()));
        }
        places.extend(
            self.ws
                .work_channels()
                .into_iter()
                .map(|c| (c.id.clone(), channel_name(c))),
        );
        div()
            .pl(zpx(55.))
            .pr(zpx(10.))
            .pt(zpx(6.))
            .pb(zpx(10.))
            .flex()
            .flex_wrap()
            .gap(zpx(6.))
            .children(places.into_iter().enumerate().map(|(i, (id, label))| {
                let on = to.unwrap_or_default() == id;
                div()
                    .id(("ask-to", i))
                    .h(zpx(28.))
                    .px(zpx(11.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .border_1()
                    .text_size(fs(12.5))
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.border_color(t.selection)
                                .bg(t.selection)
                                .text_color(t.accent)
                                .font_weight(FontWeight::SEMIBOLD)
                        } else {
                            d.border_color(t.border).bg(t.card).text_color(t.muted)
                        }
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.ask.picked = Some(id.clone());
                        this.ask.picking = false;
                        cx.notify();
                    }))
            }))
    }

    // ---- Now --------------------------------------------------------------------------------

    pub(super) fn toggle_now(&mut self) {
        let was = self.now_open;
        self.close_layers();
        self.now_open = !was;
    }

    pub(super) fn render_now(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let working = board::working(&self.ws, None, self.now());
        let waits = self.ws.needs_you();
        let mut rows: Vec<AnyElement> = working
            .iter()
            .take(NOW_WORK)
            .map(|w| self.work_row("now", w, true, cx))
            .collect();
        if working.len() > NOW_WORK {
            rows.push(
                div()
                    .px(zpx(13.))
                    .py(zpx(8.))
                    .text_size(fs(12.5))
                    .text_color(t.muted)
                    .child(format!("{} more", working.len() - NOW_WORK))
                    .into_any_element(),
            );
        }
        if waits > 0 {
            let names: Vec<String> = board::turns(&self.ws, self.now())
                .into_iter()
                .map(|x| x.title)
                .collect();
            rows.push(self.line_row(
                "now-waits",
                amber(t, waits).into_any_element(),
                if waits == 1 {
                    "Waits for you"
                } else {
                    "Wait for you"
                },
                &names.join(", "),
                None,
                "Open".into(),
                cx,
                |this, _, _| this.show_place(PlaceId::Home),
            ));
        }
        rows.extend(self.next_row("now", cx));
        let recent: Vec<AnyElement> = ask::recent(&self.ws, &self.recent)
            .into_iter()
            .take(NOW_RECENT)
            .enumerate()
            .map(|(i, r)| {
                let go = r.go.clone();
                div()
                    .id(("recent", i))
                    .w(gpui::relative(0.49))
                    .px(zpx(10.))
                    .py(zpx(7.))
                    .flex()
                    .items_center()
                    .gap(zpx(8.))
                    .rounded(zpx(10.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.card)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .text_size(fs(13.))
                    .child(self.ask_icon(&r.icon, false, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(strong(r.title.clone()))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(fs(12.))
                                    .text_color(t.muted)
                                    .child(r.detail.clone()),
                            ),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.go_to(go.clone(), window, cx);
                        this.now_open = false;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let panel = div()
            .id("now-panel")
            .absolute()
            .left(zpx(10.))
            .bottom(zpx(if self.show_sidebar { 106. } else { 12. }))
            .w(zpx(440.))
            .max_w(gpui::relative(0.9))
            .p(zpx(14.))
            .rounded(zpx(14.))
            .border_1()
            .border_color(t.border)
            .bg(t.bg)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .mx(zpx(2.))
                    .mb(zpx(9.))
                    .flex()
                    .items_baseline()
                    .gap(zpx(8.))
                    .child(
                        div()
                            .text_size(fs(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Now"),
                    )
                    .child(
                        div()
                            .text_size(fs(12.5))
                            .text_color(t.muted)
                            .child(board::now_line(&self.ws)),
                    ),
            )
            .when(!rows.is_empty(), |d| d.child(list(t, rows)))
            .when(!recent.is_empty(), |d| {
                d.child(
                    super::parts::heading(t, "Recent")
                        .mt(zpx(14.))
                        .mb(zpx(7.))
                        .mx(zpx(2.)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_between()
                        .gap_y(zpx(7.))
                        .children(recent),
                )
            });
        // A click anywhere else closes it.
        div()
            .id("now-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.now_open = false;
                    cx.notify();
                }),
            )
            .child(panel)
            .into_any_element()
    }
}

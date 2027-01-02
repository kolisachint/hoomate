//! The middle of the window: its header, a place or a channel's or chat's feed, and the box at
//! the bottom. The feed's lines come from `hoomate_core::feed`: words on both sides, one card
//! per task that changes in place, and a quiet line where the agent's memory changed.

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, MouseButton, SharedString,
    Stateful, div, prelude::*,
};
use hoomate_core::board::StateMark;
use hoomate_core::choices::WHO_DECIDES;
use hoomate_core::feed::{self, Line, LineKind, SentFile, TaskCard};
use hoomate_core::health;
use hoomate_core::needs;
use hoomate_core::places::PlaceId;
use hoomate_core::reorganise::Node;
use hoomate_core::{Workspace, artefacts, context, sidebar, when};
use hoomate_protocol::{AskMode, ClientMessage};

use super::parts::{Look, emoji, fs, icon, key_cap, state_mark, strong};
use super::{Alone, Composer, Hoomate, Pane, Side, View, key, own_host};
use crate::chrome;
use crate::device::{DeviceSettings, zpx};
use crate::theme::mix;

/// The width of a page and of a feed, and of the Artefacts place.
const COLUMN: f32 = 760.;
const WIDE: f32 = 1040.;

fn mode_label(m: AskMode) -> &'static str {
    WHO_DECIDES
        .iter()
        .find(|(x, _)| *x == m)
        .map_or(WHO_DECIDES[0].1, |(_, l)| *l)
}

impl Hoomate {
    /// The hints in the boxes follow what is open.
    pub(super) fn set_hints(&mut self, cx: &mut Context<Self>) {
        let hint = if self.reply_to.is_some() {
            "Reply to the task".to_string()
        } else {
            match &self.view {
                View::Channel(c) => match self.ws.channel(c) {
                    Some(c) if !c.chat => format!("Message {}", c.name),
                    Some(_) => "Message".into(),
                    None => "Message".into(),
                },
                View::Place(_) => "Ask anything".into(),
            }
        };
        self.composer
            .update(cx, |f, cx| f.set_placeholder(hint, cx));
        let hint = match (&self.viewer, &self.side) {
            (Some(_), _) => "Ask about this, or for a change".to_string(),
            (None, Some(Side::Task(t))) => feed::task_page(&self.ws, t, self.now(), &self.zone)
                .map_or_else(String::new, |p| p.hint),
            _ => String::new(),
        };
        self.reply.update(cx, |f, cx| f.set_placeholder(hint, cx));
    }

    /// The first thing the system still has to allow and that stops something.
    fn need_line(&self, cx: &mut Context<Self>) -> Option<Div> {
        let t = self.theme;
        if self.offline() {
            return None;
        }
        let list = needs::desktop(&self.ws, &self.machine);
        let skipped = cx.global::<DeviceSettings>().skipped.clone();
        let (need, words) = needs::warning(&list, &skipped)?;
        let (about, skip) = (need.about.clone(), need.about.clone());
        Some(
            div()
                .flex_none()
                .px(zpx(16.))
                .py(zpx(6.))
                .flex()
                .items_center()
                .gap(zpx(10.))
                .bg(t.surface)
                .text_size(fs(12.))
                .text_color(t.amber)
                .child(div().flex_1().min_w_0().child(words.to_string()))
                .when_some(need.fix, |d, fix| {
                    d.child(self.button(
                        "need-fix",
                        fix.label(),
                        Look::Plain,
                        None,
                        cx,
                        move |this, _, _| this.fix_need(&about, fix),
                    ))
                })
                .child(self.button("need-skip", "Not now", Look::Plain, None, cx, {
                    move |this, _, cx| this.skip_need(&skip, cx)
                })),
        )
    }

    pub(super) fn render_main(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let main = div()
            .flex_1()
            .min_w(zpx(360.))
            .h_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .child(self.main_band(cx))
            .when(self.offline(), |d| {
                let trouble = self.trouble();
                d.child(
                    div()
                        .flex_none()
                        .px(zpx(16.))
                        .py(zpx(6.))
                        .flex()
                        .items_center()
                        .gap(zpx(12.))
                        .bg(t.surface)
                        .text_size(fs(12.))
                        .text_color(t.muted)
                        .child(div().min_w_0().child(trouble.words))
                        .when(trouble.again, |d| {
                            d.child(self.button(
                                "start-host",
                                "Try again",
                                Look::Plain,
                                None,
                                cx,
                                |_, _, _| own_host::start(),
                            ))
                        }),
                )
            })
            .when_some(self.need_line(cx), |d, line| d.child(line))
            .when_some(health::hoocode_trouble(&self.ws), |d, why| {
                d.child(
                    div()
                        .flex_none()
                        .px(zpx(16.))
                        .py(zpx(6.))
                        .bg(t.surface)
                        .text_size(fs(12.))
                        .text_color(t.amber)
                        .child(why),
                )
            });
        match &self.view {
            View::Place(p) => {
                let page = self.render_place(*p, cx);
                let wide = *p == PlaceId::Artefacts;
                main.child(
                    self.scrolled(
                        "page",
                        &self.place_scroll,
                        div()
                            .px(zpx(24.))
                            .pt(zpx(22.))
                            .pb(zpx(18.))
                            .child(page.mx_auto().max_w(zpx(if wide { WIDE } else { COLUMN }))),
                        cx,
                    ),
                )
                .child(if *p == PlaceId::Chat {
                    self.main_box_view(cx).into_any_element()
                } else {
                    self.ask_bar(cx).into_any_element()
                })
            }
            View::Channel(c) => {
                let lines = self.feed_lines(c, cx);
                main.child(
                    self.scrolled(
                        "feed",
                        &self.feed_scroll,
                        div()
                            .min_h_full()
                            .px(zpx(18.))
                            .pt(zpx(16.))
                            .pb(zpx(10.))
                            .flex()
                            .flex_col()
                            .justify_end()
                            .child(
                                div()
                                    .w_full()
                                    .max_w(zpx(COLUMN))
                                    .mx_auto()
                                    .flex()
                                    .flex_col()
                                    .gap(zpx(7.))
                                    .children(lines),
                            ),
                        cx,
                    ),
                )
                .child(self.main_box_view(cx))
            }
        }
    }

    /// A part that scrolls, with its thumb. A click in it gives the keys back to the window.
    pub(super) fn scrolled(
        &self,
        id: &'static str,
        handle: &gpui::ScrollHandle,
        body: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(
                div()
                    .id(id)
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(handle)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)),
                    )
                    .child(body),
            )
            .child(chrome::scroll_thumb(id, handle.clone(), self.theme))
    }

    // ---- the header -------------------------------------------------------------------------

    fn main_band(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let channel = match &self.view {
            View::Channel(c) => self.ws.channel(c),
            View::Place(_) => None,
        };
        let can_go_back = self.history.can_go_back();
        let title = div().flex().items_center().gap(zpx(6.)).min_w_0();
        let title = match (&self.view, channel) {
            (View::Place(p), _) => title.child(strong(p.name()).font_weight(FontWeight::SEMIBOLD)),
            (_, Some(c)) => {
                let node = Node::Channel(c.id.clone());
                let line = if c.chat {
                    String::new()
                } else {
                    sidebar::channel_line(&self.ws, &c.id)
                };
                title
                    .when(!c.chat, |d| {
                        d.child(emoji(Workspace::channel_emoji(c), 15.))
                    })
                    .child(if self.renames_in_header(&node) {
                        self.rename_box(13.5).w(zpx(220.))
                    } else {
                        strong(c.name.clone())
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex_shrink_0()
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .ml(zpx(4.))
                            .text_size(fs(12.5))
                            .text_color(t.muted)
                            .child(line),
                    )
            }
            (_, None) => title.child(strong("New chat").font_weight(FontWeight::SEMIBOLD)),
        };
        self.band("main-band", Pane::Main)
            .children(self.sidebar_button(Pane::Main, cx))
            .child(
                chrome::icon_button(
                    "go-back",
                    "back.svg",
                    false,
                    format!("Back  {}", key("⌘[")),
                    t,
                )
                .when(!can_go_back, |d| d.opacity(0.35))
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.go(false, window, cx)),
                ),
            )
            .child(title.flex_1())
            .children(self.zoom_pill(cx))
            .when(self.view == View::Place(PlaceId::Artefacts), |d| {
                d.child(
                    self.small_button("add-files", "plus.svg", "Add", cx, |this, _, cx| {
                        this.add_files(cx)
                    }),
                )
            })
            .when(self.view == View::Place(PlaceId::Scheduled), |d| {
                d.child(self.small_button(
                    "new-schedule",
                    "plus.svg",
                    "New",
                    cx,
                    |this, window, cx| this.new_schedule(String::new(), None, None, window, cx),
                ))
            })
            .when_some(channel, |d, c| {
                let files = artefacts::list(&self.ws, Some(&c.id)).len();
                let known = c.context.items.len();
                d.child(self.count_button(
                    "channel-artefacts",
                    "artefacts.svg",
                    files,
                    "Artefacts made here".into(),
                    Side::Artefacts,
                    cx,
                ))
                .child(self.count_button(
                    "channel-context",
                    "context.svg",
                    known,
                    format!("Context: {}", context::line(&c.context)),
                    Side::Context,
                    cx,
                ))
            })
            .child(
                chrome::icon_button("options", "more-l.svg", false, "Options", t).on_click(
                    cx.listener(|this, e: &ClickEvent, _, cx| {
                        this.open_options(e.position(), cx);
                    }),
                ),
            )
            .child(self.alone_button(Alone::Main, cx))
            .when(channel.is_none(), |d| {
                d.child(
                    chrome::icon_button(
                        "settings",
                        "gear.svg",
                        false,
                        format!("Settings  {}", key("⌘,")),
                        t,
                    )
                    .on_click(|_, _, cx| crate::settings::open(cx)),
                )
            })
    }

    /// An icon with a number that opens a pane on the right.
    fn count_button(
        &self,
        id: &'static str,
        name: &'static str,
        n: usize,
        tip: String,
        side: Side,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = self.theme;
        let on = self.side.as_ref() == Some(&side) && self.viewer.is_none();
        let color = if on { t.accent } else { t.muted };
        let el = div()
            .id(id)
            .h(zpx(28.))
            .px(zpx(7.))
            .flex()
            .flex_none()
            .items_center()
            .gap(zpx(4.))
            .rounded(zpx(6.))
            .cursor_pointer()
            .when(on, |d| d.bg(t.selection))
            .hover(|s| s.bg(t.hover))
            .text_size(fs(12.))
            .text_color(color)
            .child(icon(name, 17., color))
            .when(n > 0, |d| d.child(n.to_string()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.toggle_side(side.clone());
                cx.notify();
            }));
        Self::tip(el, tip)
    }

    // ---- the feed ---------------------------------------------------------------------------

    fn feed_lines(&self, channel: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let lines = feed::lines(&self.ws, channel, self.now(), &self.zone);
        if lines.is_empty() {
            let text = if self.ws.channel(channel).is_none() {
                "Starting…"
            } else {
                feed::empty(self.ws.is_chat(channel))
            };
            return vec![super::parts::quiet(self.theme, text).into_any_element()];
        }
        lines
            .iter()
            .map(|l| self.feed_line(channel, l, cx))
            .collect()
    }

    /// The person's words, on the right.
    pub(super) fn your_words(&self, text: &str, to: &str) -> Div {
        let t = self.theme;
        div()
            .max_w(gpui::relative(0.76))
            .px(zpx(11.))
            .py(zpx(7.))
            .rounded(zpx(14.))
            .rounded_br(zpx(4.))
            .bg(mix(t.bg, t.accent, 0.13))
            .text_size(fs(13.5))
            .line_height(gpui::relative(1.5))
            .when(!to.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(fs(11.5))
                        .text_color(t.muted)
                        .child(to.to_string()),
                )
            })
            .children(text.lines().map(|l| {
                div().child(if l.is_empty() {
                    " ".to_string()
                } else {
                    l.to_string()
                })
            }))
    }

    /// An agent's words, on the left.
    pub(super) fn agent_words(
        &self,
        key: &str,
        channel: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.theme;
        div()
            .max_w_full()
            .min_w_0()
            .px(zpx(11.))
            .py(zpx(7.))
            .rounded(zpx(14.))
            .rounded_bl(zpx(4.))
            .bg(t.surface)
            .child(self.rich_text(key, channel, text, cx))
    }

    pub(super) fn time_line(&self, text: &str) -> Div {
        div()
            .self_center()
            .mt(zpx(8.))
            .mb(zpx(2.))
            .text_size(fs(11.5))
            .text_color(self.theme.faint)
            .child(text.to_string())
    }

    /// The files that went with the person's words.
    fn sent_files(
        &self,
        key: &str,
        channel: &str,
        files: &[SentFile],
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if files.is_empty() {
            return None;
        }
        let chips: Vec<AnyElement> = files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let (channel, path) = (channel.to_string(), f.path.clone());
                self.chip(
                    SharedString::from(format!("sent-{key}-{i}")),
                    cx,
                    move |this, window, cx| {
                        this.open_file(channel.clone(), path.clone(), window, cx)
                    },
                )
                .child(emoji(if f.picture { "🖼️" } else { "📎" }, 12.))
                .child(div().min_w_0().truncate().child(f.name.clone()))
                .into_any_element()
            })
            .collect();
        Some(
            div()
                .mt(zpx(2.))
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(zpx(6.))
                .children(chips),
        )
    }

    fn feed_line(&self, channel: &str, line: &Line, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let key = line.id.as_str();
        let id = |w: &str| SharedString::from(format!("{w}-{key}"));
        match &line.kind {
            LineKind::Time { text } => self.time_line(text).into_any_element(),
            LineKind::You { text, to, files } => div()
                .mt(zpx(2.))
                .flex()
                .flex_col()
                .items_end()
                .gap(zpx(4.))
                .when(!text.is_empty() || !to.is_empty(), |d| {
                    d.child(self.your_words(text, to))
                })
                .children(self.sent_files(key, channel, files, cx))
                .into_any_element(),
            LineKind::Say {
                text,
                question_id,
                pinned,
                artefacts,
                turn,
            } => {
                let node = Node::Talk {
                    channel: channel.to_string(),
                    id: question_id.clone(),
                };
                let hover = id("say-hover");
                let pin = (!question_id.is_empty()).then(|| {
                    div()
                        .flex_none()
                        .when(!*pinned, |d| {
                            d.opacity(0.).group_hover(hover.clone(), |s| s.opacity(1.))
                        })
                        .child(self.pin_button(id("pin"), node.clone(), *pinned, cx))
                });
                let block = div()
                    .id(id("say"))
                    .group(hover)
                    .max_w(gpui::relative(0.86))
                    .min_w_0()
                    .mt(zpx(2.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(zpx(6.))
                    .when(!text.is_empty(), |d| {
                        d.child(
                            div()
                                .max_w_full()
                                .flex()
                                .items_end()
                                .gap(zpx(4.))
                                .child(self.agent_words(key, channel, text, cx).flex_shrink_1())
                                .children(pin),
                        )
                    })
                    .children(
                        self.artefact_list(key, artefacts, cx)
                            .map(|l| l.min_w(zpx(340.))),
                    )
                    .when_some(turn.as_ref(), |d, turn| {
                        d.child(
                            self.card(true)
                                .w(zpx(520.))
                                .max_w_full()
                                .child(self.turn_block("feed", turn, false, cx)),
                        )
                    });
                let block = if question_id.is_empty() {
                    block
                } else {
                    self.with_menu(block, node, cx)
                };
                div().flex().child(block).into_any_element()
            }
            LineKind::Thinking { moving, words } => div()
                .flex()
                .items_center()
                .gap(zpx(9.))
                .child(
                    div()
                        .px(zpx(13.))
                        .py(zpx(9.))
                        .rounded(zpx(14.))
                        .rounded_bl(zpx(4.))
                        .bg(t.surface)
                        .flex()
                        .gap(zpx(4.))
                        .children([0.35, 0.6, 0.85].map(|a| {
                            let a = if *moving { a } else { 0.3 };
                            div().size(zpx(5.)).rounded_full().bg(t.muted.opacity(a))
                        })),
                )
                .when(!words.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(fs(12.))
                            .text_color(t.muted)
                            .child(words.clone()),
                    )
                })
                .into_any_element(),
            LineKind::Task { card } => self.task_card(channel, card, cx),
            LineKind::Schedule {
                schedule_id,
                title,
                detail,
            } => self.schedule_card(key, schedule_id, title, detail, cx),
            LineKind::Offer {
                text,
                channel_id,
                channel_name,
                settled,
            } => {
                let (chat, message) = (channel.to_string(), line.id.clone());
                let (chat2, message2, to) = (chat.clone(), message.clone(), channel_id.clone());
                let open = settled.is_empty() && !channel_id.is_empty();
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(zpx(4.))
                    .child(
                        self.agent_words(key, channel, text, cx)
                            .max_w(gpui::relative(0.86))
                            .when(open, |d| {
                                d.child(
                                    div()
                                        .mt(zpx(9.))
                                        .mb(zpx(3.))
                                        .flex()
                                        .flex_wrap()
                                        .gap(zpx(7.))
                                        .child(self.button(
                                            id("offer"),
                                            format!("Do it in {channel_name}"),
                                            Look::Main,
                                            None,
                                            cx,
                                            move |this, _, _| {
                                                this.take_offer(&chat2, &message2, &to)
                                            },
                                        ))
                                        .child(self.button(
                                            id("offer-other"),
                                            "Another channel",
                                            Look::Plain,
                                            None,
                                            cx,
                                            move |this, _, _| {
                                                this.pick_offer(chat.clone(), message.clone())
                                            },
                                        )),
                                )
                            }),
                    )
                    .when(!settled.is_empty(), |d| {
                        d.child(
                            div()
                                .pl(zpx(4.))
                                .text_size(fs(12.))
                                .text_color(t.faint)
                                .child(settled.clone()),
                        )
                    })
                    .into_any_element()
            }
            LineKind::Fresh {
                text,
                checkpoint_id,
                see,
            } => {
                let (c, p) = (channel.to_string(), checkpoint_id.clone());
                div()
                    .mt(zpx(12.))
                    .mb(zpx(8.))
                    .pt(zpx(11.))
                    .border_t_1()
                    .border_color(t.border)
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(zpx(8.))
                    .text_size(fs(12.5))
                    .text_color(t.muted)
                    .child(text.clone())
                    .when(!checkpoint_id.is_empty(), |d| {
                        d.child(self.link(id("go-back"), "Go back", cx, move |this, _, _| {
                            this.ask_host(ClientMessage::GoBack {
                                channel_id: c.clone(),
                                checkpoint_id: p.clone(),
                            })
                        }))
                    })
                    .when(*see, |d| {
                        d.child(self.link(id("see"), "See", cx, |this, _, _| {
                            if this.side != Some(Side::Context) {
                                this.toggle_side(Side::Context);
                            }
                        }))
                    })
                    .into_any_element()
            }
            LineKind::Quiet { text, task_id } => {
                let task = task_id.clone();
                div()
                    .id(id("quiet"))
                    .self_center()
                    .max_w(gpui::relative(0.9))
                    .text_size(fs(12.))
                    .text_color(t.faint)
                    .child(text.clone())
                    .when(!task_id.is_empty(), |d| {
                        d.cursor_pointer()
                            .hover(|s| s.text_color(t.text))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.open_task(task.clone(), false, cx);
                            }))
                    })
                    .into_any_element()
            }
        }
    }

    pub(super) fn take_offer(&mut self, chat: &str, message: &str, channel: &str) {
        self.ask_host(ClientMessage::TakeOffer {
            chat_id: chat.into(),
            message_id: message.into(),
            channel_id: channel.into(),
        });
        self.show_channel(channel.into());
    }

    /// The box around a card. `waits`: its edge says that it waits on the person.
    pub(super) fn card(&self, waits: bool) -> Div {
        let t = self.theme;
        div()
            .px(zpx(14.))
            .pt(zpx(9.))
            .pb(zpx(13.))
            .rounded(zpx(14.))
            .border_1()
            .border_color(if waits {
                mix(t.border, t.amber_line, 0.55)
            } else {
                t.border
            })
            .bg(t.card)
    }

    /// One task in the feed. It changes in place: at work, a question, stopped, or its result.
    fn task_card(&self, channel: &str, c: &TaskCard, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let id = |w: &str| SharedString::from(format!("{w}-{}", c.task_id));
        let node = Node::Task(c.task_id.clone());
        let on = self.viewer.is_none() && self.side == Some(Side::Task(c.task_id.clone()));
        let task = c.task_id.clone();
        let open = move |this: &mut Self, cx: &mut Context<Self>| {
            this.open_task(task.clone(), false, cx);
        };
        let reply = {
            let task = c.task_id.clone();
            let el = div()
                .id(id("reply-to"))
                .size(zpx(26.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(zpx(7.))
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .child(icon("reply.svg", 15., t.faint))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.reply_to = Some(task.clone());
                    this.focus_composer(window, cx);
                    cx.notify();
                }));
            Self::tip(el, "Reply to this task")
        };
        if let Some(turn) = &c.turn {
            let word = if turn.stopped { "Stopped" } else { "Needs you" };
            let name = if c.title.is_empty() {
                word.to_string()
            } else {
                c.title.clone()
            };
            let el = self
                .card(!turn.stopped)
                .id(id("task-card"))
                .w(zpx(520.))
                .max_w_full()
                .when(on, |d| d.border_color(t.accent))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(zpx(5.))
                        .text_size(fs(12.5))
                        .text_color(t.muted)
                        .child(state_mark(t, c.mark, self.emoji_on(cx), 12.5))
                        .child(
                            div()
                                .id(id("task-name"))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .cursor_pointer()
                                .hover(|s| s.text_color(t.text))
                                .child(name)
                                .on_click(
                                    cx.listener(move |this, _: &ClickEvent, _, cx| open(this, cx)),
                                ),
                        )
                        .child(reply),
                )
                .child(self.turn_block("feed", turn, false, cx));
            return div()
                .mt(zpx(3.))
                .flex()
                .child(self.with_menu(el, node, cx))
                .into_any_element();
        }
        if matches!(
            c.mark,
            StateMark::Working | StateMark::Stuck | StateMark::InLine
        ) {
            let el = div()
                .id(id("task-card"))
                .mt(zpx(3.))
                .w(zpx(440.))
                .max_w_full()
                .px(zpx(13.))
                .py(zpx(10.))
                .flex()
                .items_center()
                .gap(zpx(10.))
                .rounded(zpx(14.))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .bg(t.card)
                .text_size(fs(13.5))
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .child(self.task_ring(c.progress, c.live.as_ref()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(!c.title.is_empty(), |d| {
                            d.child(strong(c.title.clone()).font_weight(FontWeight::SEMIBOLD))
                        })
                        .child(
                            div()
                                .truncate()
                                .when(!c.title.is_empty(), |d| d.text_color(t.muted))
                                .child(c.line.clone()),
                        ),
                )
                .when(c.mark == StateMark::Working, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_size(fs(12.))
                            .text_color(t.faint)
                            .child(c.progress.short()),
                    )
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| open(this, cx)));
            return div()
                .flex()
                .child(self.with_menu(el, node, cx))
                .into_any_element();
        }
        // Done: its result, with what it made.
        let hover = id("task-hover");
        let el = div()
            .id(id("task-card"))
            .group(hover.clone())
            .mt(zpx(3.))
            .max_w(gpui::relative(0.86))
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .gap(zpx(6.))
            .child(
                div()
                    .max_w_full()
                    .flex()
                    .items_end()
                    .gap(zpx(2.))
                    .child(
                        div()
                            .id(id("task-result"))
                            .flex_shrink_1()
                            .min_w_0()
                            .px(zpx(12.))
                            .py(zpx(8.))
                            .rounded(zpx(14.))
                            .rounded_bl(zpx(4.))
                            .border_1()
                            .border_color(if on { t.accent } else { t.surface })
                            .bg(t.surface)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .when(!c.title.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(fs(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(c.title.clone()),
                                )
                            })
                            .child(self.rich_text(&c.task_id, channel, &c.line, cx))
                            .on_click(
                                cx.listener(move |this, _: &ClickEvent, _, cx| open(this, cx)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .when(!c.pinned, |d| {
                                d.opacity(0.).group_hover(hover, |s| s.opacity(1.))
                            })
                            .child(self.pin_button(id("task-pin"), node.clone(), c.pinned, cx))
                            .child(reply),
                    ),
            )
            .children(
                self.artefact_list(&c.task_id, &c.artefacts, cx)
                    .map(|l| l.w(zpx(460.)).max_w_full()),
            );
        div()
            .flex()
            .child(self.with_menu(el, node, cx))
            .into_any_element()
    }

    // ---- the box ----------------------------------------------------------------------------

    /// On the places the box opens Ask or find.
    fn ask_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div()
            .flex_none()
            .px(zpx(16.))
            .pt(zpx(8.))
            .pb(zpx(14.))
            .child(
                div()
                    .id("ask-bar")
                    .w_full()
                    .max_w(zpx(COLUMN))
                    .mx_auto()
                    .h(zpx(42.))
                    .px(zpx(14.))
                    .flex()
                    .items_center()
                    .gap(zpx(9.))
                    .rounded_full()
                    .border_1()
                    .border_color(t.border)
                    .bg(t.card)
                    .text_size(fs(14.))
                    .text_color(t.muted)
                    .cursor_pointer()
                    .hover(|s| s.border_color(t.accent))
                    .child(icon("find.svg", 18., t.muted))
                    .child(div().flex_1().child("Ask, find or schedule"))
                    .child(key_cap(t, key("⌘K"), t.faint))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.ask_open(window, cx)),
                    ),
            )
    }

    /// A round button in the box.
    fn box_button(&self, id: &'static str, name: &'static str, on: bool) -> Stateful<Div> {
        let t = self.theme;
        div()
            .id(id)
            .size(zpx(30.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(icon(name, 17., if on { t.accent } else { t.muted }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    fn send_button(
        &self,
        id: &'static str,
        name: &'static str,
        tip: &'static str,
    ) -> Stateful<Div> {
        let t = self.theme;
        let el = div()
            .id(id)
            .size(zpx(30.))
            .ml(zpx(2.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(t.accent)
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .when(self.offline(), |d| d.opacity(0.45))
            .child(icon(name, 15., t.on_accent))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        Self::tip(el, if self.offline() { "Offline" } else { tip })
    }

    /// The rounded frame of a box, with its field between the buttons.
    fn box_frame(&self, field: &gpui::Entity<crate::field::Field>, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let focus = field.clone();
        div()
            .w_full()
            .px(zpx(5.))
            .py(zpx(5.))
            .flex()
            .items_end()
            .gap(zpx(2.))
            .rounded(zpx(21.))
            .border_1()
            .border_color(t.border)
            .bg(t.card)
            .text_size(fs(14.))
            .line_height(zpx(20.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _, window, cx| {
                    let f = gpui::Focusable::focus_handle(&focus, cx);
                    window.focus(&f, cx);
                }),
            )
    }

    fn field_in_box(&self, field: &gpui::Entity<crate::field::Field>) -> Div {
        div()
            .flex_1()
            .min_w_0()
            .min_h(zpx(30.))
            .max_h(zpx(160.))
            .overflow_hidden()
            .px(zpx(4.))
            .py(zpx(5.))
            .child(field.clone())
    }

    /// Something chosen for the next words, over the box: a click on × takes it back.
    fn choice_chip(
        &self,
        id: &'static str,
        accent: bool,
        cx: &mut Context<Self>,
        undo: impl Fn(&mut Self) + 'static,
        body: impl IntoElement,
    ) -> Div {
        let t = self.theme;
        div()
            .h(zpx(28.))
            .pl(zpx(11.))
            .pr(zpx(6.))
            .flex()
            .flex_none()
            .items_center()
            .gap(zpx(6.))
            .rounded_full()
            .border_1()
            .text_size(fs(12.))
            .map(|d| {
                if accent {
                    d.border_color(t.selection)
                        .bg(t.selection)
                        .text_color(t.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                } else {
                    d.border_color(t.border).bg(t.bg)
                }
            })
            .child(body)
            .child(
                div()
                    .id(id)
                    .size(zpx(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(icon("close.svg", 13., t.muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        undo(this);
                        cx.notify();
                    })),
            )
    }

    /// The box of a channel or a chat, and of a new chat.
    fn main_box_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let chat = self.box_is_chat();
        let time = self.box_time(cx);
        let to = self
            .reply_to
            .as_ref()
            .and_then(|r| self.ws.task(r))
            .map(|t| t.title.clone());
        let mut over: Vec<AnyElement> = Vec::new();
        if let Some(to) = &to {
            over.push(
                self.choice_chip(
                    "reply-clear",
                    false,
                    cx,
                    |this| this.reply_to = None,
                    div()
                        .flex()
                        .min_w_0()
                        .gap(zpx(4.))
                        .child(div().text_color(t.muted).child("To:"))
                        .child(strong(to.clone())),
                )
                .into_any_element(),
            );
        }
        if let Some(rule) = time {
            let words = when::rule_label(rule, self.now(), &self.zone);
            over.push(
                self.choice_chip(
                    "send-now",
                    true,
                    cx,
                    |this| {
                        this.when.insert(this.composer_of.clone(), super::When::Now);
                    },
                    div()
                        .id("time-chosen")
                        .flex()
                        .items_center()
                        .gap(zpx(6.))
                        .cursor_pointer()
                        .child(icon("clock-l.svg", 14., t.accent))
                        .child(words)
                        .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                            this.open_when_menu(e.position(), cx);
                        })),
                )
                .into_any_element(),
            );
        } else if !chat && to.is_none() && self.mode != AskMode::Auto {
            over.push(
                self.choice_chip(
                    "mode-clear",
                    false,
                    cx,
                    |this| this.mode = AskMode::Auto,
                    mode_label(self.mode),
                )
                .into_any_element(),
            );
        }
        let plus = self
            .box_button("plus", "plus.svg", false)
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                if chat {
                    this.pick_files(Composer::Channel, cx);
                } else {
                    this.open_plus_menu(e.position(), cx);
                }
            }));
        let plus = Self::tip(
            plus,
            if chat {
                "Attach a file"
            } else {
                "Attach, or choose who decides"
            },
        );
        let clock = (!chat && to.is_none()).then(|| {
            Self::tip(
                self.box_button("schedule-it", "clock-l.svg", time.is_some())
                    .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                        this.open_when_menu(e.position(), cx);
                    })),
                "Schedule",
            )
        });
        let (send_icon, send_tip) = if time.is_some() {
            ("check-l.svg", "Schedule it")
        } else {
            ("send.svg", "Send")
        };
        div()
            .flex_none()
            .px(zpx(16.))
            .pt(zpx(8.))
            .pb(zpx(14.))
            .child(
                div()
                    .w_full()
                    .max_w(zpx(COLUMN))
                    .mx_auto()
                    .flex()
                    .flex_col()
                    .gap(zpx(7.))
                    .when(!over.is_empty(), |d| {
                        d.child(
                            div()
                                .mx(zpx(4.))
                                .flex()
                                .flex_wrap()
                                .gap(zpx(6.))
                                .children(over),
                        )
                    })
                    .children(self.picked_row(Composer::Channel, cx))
                    .child(
                        self.drop_files(
                            self.box_frame(&self.composer, cx)
                                .child(plus)
                                .child(self.field_in_box(&self.composer))
                                .children(clock)
                                .child(self.send_button("send", send_icon, send_tip).on_click(
                                    cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.send_ask(window, cx)
                                    }),
                                )),
                            Composer::Channel,
                            cx,
                        ),
                    ),
            )
    }

    /// The box under a task or an artefact.
    pub(super) fn side_box_view(&self, wide: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let files = self.viewer.is_none();
        let frame = self
            .box_frame(&self.reply, cx)
            .child(div().w(zpx(8.)).flex_none())
            .child(self.field_in_box(&self.reply))
            .child(
                self.send_button("send-reply", "send.svg", "Send")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_reply(cx))),
            );
        div()
            .flex_none()
            .px(zpx(16.))
            .pt(zpx(8.))
            .pb(zpx(14.))
            .child(
                div()
                    .w_full()
                    .when(wide, |d| d.max_w(zpx(COLUMN)).mx_auto())
                    .flex()
                    .flex_col()
                    .gap(zpx(7.))
                    .when(files, |d| d.children(self.picked_row(Composer::Task, cx)))
                    .child(if files {
                        self.drop_files(frame, Composer::Task, cx)
                    } else {
                        frame
                    }),
            )
    }

    /// What was said about the open artefact, over its box.
    pub(super) fn artefact_talk(&self, id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.theme;
        let channel = self.ws.artefact(id)?.channel_id.clone();
        let lines = feed::artefact_talk(&self.ws, id);
        if lines.is_empty() {
            return None;
        }
        let rows: Vec<AnyElement> = lines
            .iter()
            .map(|l| self.feed_line(&channel, l, cx))
            .collect();
        Some(
            div()
                .id("artefact-talk")
                .flex_none()
                .max_h(zpx(200.))
                .overflow_y_scroll()
                .px(zpx(16.))
                .pt(zpx(10.))
                .border_t_1()
                .border_color(t.border)
                .child(
                    div()
                        .w_full()
                        .max_w(zpx(COLUMN))
                        .mx_auto()
                        .flex()
                        .flex_col()
                        .gap(zpx(5.))
                        .children(rows),
                )
                .into_any_element(),
        )
    }
}

//! The five places: Home (what waits on the person, what is new, what runs), Chat (the chats),
//! Channels, Artefacts and Scheduled. The rows and their words come from
//! `hoomate_core::{board, sidebar, artefacts}`.

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, MouseButton, SharedString, div,
    prelude::*,
};
use hoomate_core::artefacts::{self, FileKind};
use hoomate_core::board::{self, StateMark, Turn};
use hoomate_core::live::Live;
use hoomate_core::places::PlaceId;
use hoomate_core::reorganise::Node;
use hoomate_core::sidebar;
use hoomate_protocol::ClientMessage;

use super::Hoomate;
use super::parts::{
    Look, amber, dot, emoji, fs, heading, icon, list, quiet, state_mark, strong, tag, work_mark,
};
use crate::device::{DeviceSettings, zpx};
use crate::theme::mix;

/// With this many decisions or more, only the first few show.
const MANY_TURNS: usize = 7;
const SOME_TURNS: usize = 5;
/// The most running tasks Home lists; Now lists them all.
const SOME_WORK: usize = 4;
const SOME_CHATS: usize = 7;
const SOME_DECIDED: usize = 20;

/// A part of a page, with room over it.
pub(super) fn part(first: bool) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(zpx(8.))
        .when(!first, |d| d.mt(zpx(24.)))
}

impl Hoomate {
    pub(super) fn render_place(&self, p: PlaceId, cx: &mut Context<Self>) -> Div {
        match p {
            PlaceId::Home => self.home_page(cx),
            PlaceId::Chat => self.chat_page(cx),
            PlaceId::Channels => self.channels_page(cx),
            PlaceId::Artefacts => self.artefacts_page(None, cx),
            PlaceId::Scheduled => self.scheduled_page(cx),
        }
    }

    fn hello(&self, title: impl Into<SharedString>, line: String) -> Div {
        let t = self.theme;
        div()
            .mt(zpx(4.))
            .mb(zpx(22.))
            .child(
                div()
                    .text_size(fs(27.))
                    .line_height(gpui::relative(1.2))
                    .font_weight(FontWeight::BOLD)
                    .child(title.into()),
            )
            .when(!line.is_empty(), |d| {
                d.child(
                    div()
                        .mt(zpx(5.))
                        .text_size(fs(14.))
                        .text_color(t.muted)
                        .child(line),
                )
            })
    }

    // ---- Home -------------------------------------------------------------------------------

    fn home_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let (ws, now) = (&self.ws, self.now());
        let turns = board::turns(ws, now);
        let open = self.open_card(&turns);
        let fresh = board::fresh(ws, now);
        let working = board::working(ws, None, now);
        let next = board::next_schedule(ws);
        let mut page = div()
            .flex()
            .flex_col()
            .child(self.hello(board::greeting(self.zone.hour(now)), board::home_line(ws)));
        let morning = cx.global::<DeviceSettings>().notify.morning_hour();
        if let Some(line) = board::morning_line(ws, morning, now, &self.zone) {
            page = page.child(
                div()
                    .mt(zpx(-12.))
                    .mb(zpx(20.))
                    .text_size(fs(13.5))
                    .text_color(t.muted)
                    .child(line),
            );
        }
        let mut first = true;
        if !turns.is_empty() {
            let all = turns.len() < MANY_TURNS || self.open.contains("turns");
            let shown: Vec<&Turn> = turns
                .iter()
                .enumerate()
                .filter(|(i, x)| all || *i < SOME_TURNS || Some(&x.key) == open.as_ref())
                .map(|(_, x)| x)
                .collect();
            let more = turns.len() - shown.len();
            let cards: Vec<AnyElement> = shown
                .into_iter()
                .map(|x| self.turn_card(x, Some(&x.key) == open.as_ref(), cx))
                .collect();
            page = page.child(
                part(first)
                    .child(heading(t, "Your turn"))
                    .children(cards)
                    .when(more > 0, |d| {
                        d.child(div().flex().child(self.link(
                            "more-turns",
                            format!("Show {more} more"),
                            cx,
                            |this, _, _| this.flip("turns"),
                        )))
                    }),
            );
            first = false;
        }
        if !fresh.is_empty() {
            let rows: Vec<AnyElement> = fresh
                .iter()
                .map(|f| match &f.artefact {
                    Some(a) => self.artefact_row("new", a, false, false, cx),
                    None => self.result_row(f, cx),
                })
                .collect();
            page = page.child(
                part(first)
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .justify_between()
                            .child(heading(t, "New for you"))
                            .child(self.link("seen-all", "Mark all as seen", cx, |this, _, _| {
                                let task_ids =
                                    board::fresh_tasks(&this.ws).map(|t| t.id.clone()).collect();
                                this.send(ClientMessage::Seen { task_ids });
                            })),
                    )
                    .child(list(t, rows)),
            );
            first = false;
        }
        if !working.is_empty() || next.is_some() {
            let mut rows: Vec<AnyElement> = working
                .iter()
                .take(SOME_WORK)
                .map(|w| self.work_row("home", w, true, cx))
                .collect();
            if working.len() > SOME_WORK {
                rows.push(self.plain_row(format!("{} more", working.len() - SOME_WORK)));
            }
            rows.extend(self.next_row("home", cx));
            page = page.child(
                part(first)
                    .child(heading(
                        t,
                        if working.is_empty() {
                            "Scheduled"
                        } else {
                            "Working now"
                        },
                    ))
                    .child(list(t, rows)),
            );
            first = false;
        }
        let decided = board::decided(ws, None, now);
        if !decided.is_empty() {
            let shown = self.open.contains("decided");
            page = page.child(
                part(first)
                    .child(self.fold_heading("decided", "Decided", decided.len(), cx))
                    .when(shown, |d| {
                        let rows: Vec<AnyElement> = decided
                            .iter()
                            .take(SOME_DECIDED)
                            .enumerate()
                            .map(|(i, x)| self.decision_row("home", i, x, true, cx))
                            .collect();
                        d.child(
                            div()
                                .px(zpx(14.))
                                .py(zpx(8.))
                                .rounded(zpx(12.))
                                .border_1()
                                .border_color(t.border)
                                .bg(t.card)
                                .children(rows),
                        )
                    }),
            );
        }
        page
    }

    fn plain_row(&self, text: impl Into<SharedString>) -> AnyElement {
        div()
            .px(zpx(13.))
            .py(zpx(8.))
            .text_size(fs(12.5))
            .text_color(self.theme.muted)
            .child(text.into())
            .into_any_element()
    }

    /// One thing that waits: open, with its answers, or one line that opens.
    fn turn_card(&self, turn: &Turn, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let edge = mix(t.border, t.amber_line, 0.55);
        if !on {
            let key = turn.key.clone();
            let mark = if turn.stopped {
                StateMark::Stopped
            } else {
                StateMark::NeedsYou
            };
            return div()
                .id(SharedString::from(format!("card-{}", turn.key)))
                .w_full()
                .px(zpx(14.))
                .py(zpx(10.))
                .flex()
                .items_center()
                .gap(zpx(8.))
                .rounded(zpx(12.))
                .border_1()
                .border_color(t.border)
                .bg(t.card)
                .text_size(fs(13.5))
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .child(state_mark(t, mark, self.emoji_on(cx), 13.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(strong(turn.question.clone()))
                        // Which task asks: "OK to change notes.md?" alone doesn't say.
                        .child(
                            div()
                                .truncate()
                                .text_size(fs(12.5))
                                .text_color(t.muted)
                                .child(turn.title.clone()),
                        ),
                )
                .child(emoji(&turn.channel_emoji, 13.))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.card = Some(key.clone());
                    cx.notify();
                }))
                .into_any_element();
        }
        let (task, channel) = (turn.task_id.clone(), turn.channel_id.clone());
        // The keys answer this card while nothing else is open.
        let keys = self.side.is_none() && self.viewer.is_none();
        div()
            .w_full()
            .px(zpx(14.))
            .pt(zpx(11.))
            .pb(zpx(13.))
            .rounded(zpx(12.))
            .border_1()
            .border_color(edge)
            .bg(t.card)
            .child(
                div()
                    .id(SharedString::from(format!("card-of-{}", turn.key)))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(zpx(6.))
                    .text_size(fs(12.5))
                    .text_color(t.muted)
                    .cursor_pointer()
                    .hover(|s| s.text_color(t.text))
                    .child(emoji(&turn.channel_emoji, 12.5))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(turn.title.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(t.faint)
                            .child(turn.age.clone()),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        match &task {
                            Some(task) => this.open_task(task.clone(), false, cx),
                            None => this.show_channel(channel.clone()),
                        }
                        cx.notify();
                    })),
            )
            .child(self.turn_block("home", turn, keys, cx))
            .into_any_element()
    }

    /// A new result that made no artefact: its words.
    fn result_row(&self, f: &board::Fresh, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let id = f.task_id.clone();
        div()
            .id(SharedString::from(format!("result-{}", f.task_id)))
            .w_full()
            .px(zpx(12.))
            .py(zpx(8.))
            .flex()
            .items_center()
            .gap(zpx(11.))
            .text_size(fs(13.5))
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(tag(t, "DONE", FileKind::Other, false))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(zpx(7.))
                            .child(strong(f.text.clone()))
                            .child(dot(t.new)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(fs(12.5))
                            .text_color(t.muted)
                            .child(f.detail.clone()),
                    ),
            )
            .child(icon("chevron-right.svg", 12., t.faint))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.open_task(id.clone(), false, cx);
            }))
            .into_any_element()
    }

    /// The schedule that runs next, as the last line under what works now.
    pub(super) fn next_row(&self, key: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = board::next_schedule(&self.ws)?;
        let row = board::schedule_row(&self.ws, s, self.now(), &self.zone);
        Some(self.line_row(
            SharedString::from(format!("next-{key}")),
            icon("clock-l.svg", 17., self.theme.faint).into_any_element(),
            &row.title,
            "",
            Some(&row.channel_emoji),
            row.next,
            cx,
            |this, _, _| this.show_place(PlaceId::Scheduled),
        ))
    }

    /// "✓ Approved: Change plan.md", with its task on Home.
    pub(super) fn decision_row(
        &self,
        key: &str,
        i: usize,
        x: &board::Decision,
        with_task: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let no = x.answer.starts_with("Declined");
        let task = x.task_id.clone();
        let (task_open, channel) = (task.clone(), x.channel_id.clone());
        div()
            .w_full()
            .py(zpx(3.))
            .flex()
            .gap(zpx(8.))
            .text_size(fs(13.))
            .child(
                div()
                    .flex_none()
                    .w(zpx(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if no { t.red } else { t.green })
                    .child(if no { "✕" } else { "✓" }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x(zpx(5.))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(x.answer.clone()),
                            )
                            .child(div().text_color(t.muted).child(x.question.clone())),
                    )
                    .when(with_task && task.is_some(), |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("decided-{key}-{i}")))
                                .flex()
                                .items_center()
                                .gap(zpx(3.))
                                .text_size(fs(11.5))
                                .text_color(t.muted)
                                .cursor_pointer()
                                .hover(|s| s.text_color(t.accent))
                                .child(emoji(&x.channel_emoji, 11.))
                                .child(div().min_w_0().truncate().child(x.task_title.clone()))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    match &task_open {
                                        Some(t) => this.open_task(t.clone(), false, cx),
                                        None => this.show_channel(channel.clone()),
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(fs(11.5))
                    .text_color(t.faint)
                    .child(x.age.clone()),
            )
            .into_any_element()
    }

    // ---- Chat -------------------------------------------------------------------------------

    fn chat_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let now = self.now();
        let chats = sidebar::chats(&self.ws, false, now);
        let old = sidebar::chats(&self.ws, true, now);
        let all = chats.len() <= SOME_CHATS || self.open.contains("chats");
        let shown = if all { chats.len() } else { SOME_CHATS };
        let rows: Vec<AnyElement> = chats
            .iter()
            .take(shown)
            .map(|c| self.chat_row(c, cx))
            .collect();
        let mut page = div()
            .flex()
            .flex_col()
            .child(if rows.is_empty() {
                quiet(t, "No chats yet.")
            } else {
                list(t, rows)
            })
            .when(!all, |d| {
                d.child(div().mt(zpx(9.)).flex().child(self.link(
                    "all-chats",
                    format!("Show all {}", chats.len()),
                    cx,
                    |this, _, _| this.flip("chats"),
                )))
            });
        if !old.is_empty() {
            let open = self.open.contains("old-chats");
            page = page.child(
                part(false)
                    .child(self.fold_heading("old-chats", "Archived", old.len(), cx))
                    .when(open, |d| {
                        let rows: Vec<AnyElement> =
                            old.iter().map(|c| self.old_chat_row(c, cx)).collect();
                        d.child(list(t, rows)).when_some(
                            sidebar::archive_note(&self.ws),
                            |d, note| {
                                d.child(div().text_size(fs(12.5)).text_color(t.muted).child(note))
                            },
                        )
                    }),
            );
        }
        page
    }

    fn two_lines(&self, name: AnyElement, detail: &str) -> Div {
        let t = self.theme;
        let row = div().flex_1().min_w_0().child(name);
        if detail.is_empty() {
            return row;
        }
        row.child(
            div()
                .truncate()
                .text_size(fs(12.5))
                .text_color(t.muted)
                .child(detail.to_string()),
        )
    }

    fn chat_row(&self, c: &sidebar::ChatRow, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let node = Node::Channel(c.id.clone());
        let id = c.id.clone();
        let name = if self.renames_on_page(&node) {
            self.rename_box(14.).into_any_element()
        } else {
            strong(c.name.clone()).into_any_element()
        };
        let el = div()
            .id(SharedString::from(format!("chat-{}", c.id)))
            .w_full()
            .pl(zpx(14.))
            .pr(zpx(10.))
            .py(zpx(8.))
            .flex()
            .items_center()
            .gap(zpx(10.))
            .text_size(fs(14.))
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(self.two_lines(name, &c.detail))
            .child(
                div()
                    .flex_none()
                    .text_size(fs(12.))
                    .text_color(t.faint)
                    .child(c.age.clone()),
            )
            .child(self.more_button(
                SharedString::from(format!("chat-more-{}", c.id)),
                node.clone(),
                cx,
            ))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.show_channel(id.clone());
                cx.notify();
            }));
        self.with_menu(el, node, cx).into_any_element()
    }

    fn old_chat_row(&self, c: &sidebar::ChatRow, cx: &mut Context<Self>) -> AnyElement {
        let id = c.id.clone();
        div()
            .w_full()
            .pl(zpx(14.))
            .pr(zpx(12.))
            .py(zpx(8.))
            .flex()
            .items_center()
            .gap(zpx(10.))
            .text_size(fs(14.))
            .child(self.two_lines(
                strong(c.name.clone()).into_any_element(),
                &match c.age.as_str() {
                    "now" => "Last used just now".to_string(),
                    age => format!("Last used {age} ago"),
                },
            ))
            .child(self.button(
                SharedString::from(format!("restore-{}", c.id)),
                "Restore",
                Look::Plain,
                None,
                cx,
                move |this, _, _| {
                    if let Some(mut c) = this.ws.channel(&id).cloned() {
                        c.archived = false;
                        this.ask_host(ClientMessage::EditChannel {
                            channel: Box::new(c),
                        });
                    }
                },
            ))
            .into_any_element()
    }

    // ---- Channels ---------------------------------------------------------------------------

    fn channels_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let mut page = div().flex().flex_col();
        for (i, g) in sidebar::groups(&self.ws).into_iter().enumerate() {
            let fold = sidebar::NodeId::Group(g.id.clone());
            let shut = self.tree.folded.contains(&fold) && !g.id.is_empty();
            let mut section = part(i == 0).when(i > 0, |d| d.mt(zpx(18.)));
            if !g.name.is_empty() {
                let node = Node::Group(g.id.clone());
                let name = if self.renames_on_page(&node) {
                    self.rename_box(13.)
                } else {
                    div().min_w_0().truncate().child(g.name.clone())
                };
                let head = div()
                    .id(SharedString::from(format!("group-{}", g.id)))
                    .px(zpx(4.))
                    .flex()
                    .items_center()
                    .gap(zpx(6.))
                    .text_size(fs(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.muted)
                    .cursor_pointer()
                    .child(icon(
                        if shut {
                            "chevron-right.svg"
                        } else {
                            "chevron.svg"
                        },
                        12.,
                        t.muted,
                    ))
                    .child(emoji(&g.emoji, 13.))
                    .child(name)
                    .when(shut && g.waits > 0, |d| d.child(amber(t, g.waits as usize)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        sidebar::toggle_fold(&mut this.tree, &fold);
                        cx.notify();
                    }));
                section = section.child(self.with_menu(head, node, cx));
            }
            if !shut {
                let rows: Vec<AnyElement> = if g.channels.is_empty() {
                    vec![self.plain_row("No channels yet")]
                } else {
                    g.channels.iter().map(|c| self.channel_row(c, cx)).collect()
                };
                section = section.child(list(t, rows));
            }
            page = page.child(section);
        }
        page.child(
            div()
                .mt(zpx(16.))
                .flex()
                .gap(zpx(10.))
                .child(self.button(
                    "new-channel",
                    "New channel",
                    Look::Plain,
                    None,
                    cx,
                    |this, window, cx| this.open_new(true, None, window, cx),
                ))
                .child(self.button(
                    "new-group",
                    "New group",
                    Look::Plain,
                    None,
                    cx,
                    |this, window, cx| this.open_new(false, None, window, cx),
                )),
        )
    }

    fn channel_row(&self, c: &sidebar::ChannelRow, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let node = Node::Channel(c.id.clone());
        let id = c.id.clone();
        let name = if self.renames_on_page(&node) {
            self.rename_box(14.).into_any_element()
        } else {
            strong(c.name.clone()).into_any_element()
        };
        let el = div()
            .id(SharedString::from(format!("channel-{}", c.id)))
            .w_full()
            .min_h(zpx(48.))
            .px(zpx(14.))
            .py(zpx(7.))
            .flex()
            .items_center()
            .gap(zpx(11.))
            .text_size(fs(14.))
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(emoji(&c.emoji, 18.))
            .child(self.two_lines(name, &c.detail))
            .when(c.waits > 0, |d| d.child(amber(t, c.waits as usize)))
            .child(icon("chevron-right.svg", 12., t.faint))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.show_channel(id.clone());
                cx.notify();
            }));
        self.with_menu(el, node, cx).into_any_element()
    }

    // ---- Artefacts --------------------------------------------------------------------------

    /// A filter over the list.
    fn filter(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self) + 'static,
    ) -> AnyElement {
        let t = self.theme;
        div()
            .id(id.into())
            .h(zpx(28.))
            .px(zpx(11.))
            .flex()
            .flex_none()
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
                    d.border_color(t.border)
                        .bg(t.card)
                        .text_color(t.muted)
                        .hover(|s| s.text_color(t.text))
                }
            })
            .child(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                act(this);
                cx.notify();
            }))
            .into_any_element()
    }

    /// The Artefacts place (`channel`: none), or one channel's artefacts.
    pub(super) fn artefacts_page(&self, channel: Option<&str>, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let kinds = artefacts::kinds(&self.ws, channel);
        let kind = self.kind.filter(|k| kinds.contains(k));
        let by_channel = channel.is_none() && self.by_channel;
        let mut page = div().w_full().flex().flex_col();
        if kinds.len() > 1 {
            let mut filters = vec![self.filter("kind-all", "All", kind.is_none(), cx, |this| {
                this.kind = None;
            })];
            for k in kinds {
                filters.push(self.filter(
                    k.plural(),
                    k.plural(),
                    kind == Some(k),
                    cx,
                    move |this| this.kind = Some(k),
                ));
            }
            page = page.child(
                div()
                    .mb(zpx(16.))
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap(zpx(8.))
                    .child(div().flex().flex_wrap().gap(zpx(6.)).children(filters))
                    .when(channel.is_none(), |d| {
                        d.child(
                            self.filter("by-channel", "By channel", by_channel, cx, |this| {
                                this.by_channel = !this.by_channel
                            }),
                        )
                    }),
            );
        }
        let groups = artefacts::groups(&self.ws, channel, kind, by_channel, self.now(), &self.zone);
        if groups.is_empty() {
            page = page.child(quiet(t, artefacts::empty(channel.is_some())));
        }
        for (i, g) in groups.iter().enumerate() {
            let rows: Vec<AnyElement> = g
                .rows
                .iter()
                .map(|a| self.artefact_row("list", a, channel.is_none(), true, cx))
                .collect();
            let head = match g.channel_id.clone() {
                Some(id) => heading(t, g.title.clone())
                    .id(("artefacts-of", i))
                    .cursor_pointer()
                    .hover(|s| s.text_color(t.accent))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.show_channel(id.clone());
                        cx.notify();
                    }))
                    .into_any_element(),
                None => heading(t, g.title.clone()).into_any_element(),
            };
            page = page.child(part(i == 0).child(head).child(list(t, rows)));
        }
        let removed = artefacts::removed(&self.ws, channel);
        if !removed.is_empty() {
            let open = self.open.contains("removed");
            page = page.child(
                part(false)
                    .child(self.fold_heading("removed", "Removed", removed.len(), cx))
                    .when(open, |d| {
                        let rows = removed
                            .iter()
                            .map(|a| {
                                let row = artefacts::row(&self.ws, a, self.now(), false);
                                let id = a.id.clone();
                                div()
                                    .w_full()
                                    .px(zpx(12.))
                                    .py(zpx(6.))
                                    .flex()
                                    .items_center()
                                    .gap(zpx(11.))
                                    .text_size(fs(13.5))
                                    .child(super::parts::tag_of(t, &row, false))
                                    .child(strong(row.name.clone()).flex_1())
                                    .child(self.button(
                                        SharedString::from(format!("put-back-{}", a.id)),
                                        "Put back",
                                        Look::Plain,
                                        None,
                                        cx,
                                        move |this, _, _| {
                                            this.ask_host(ClientMessage::RestoreArtefact {
                                                artefact_id: id.clone(),
                                            })
                                        },
                                    ))
                                    .into_any_element()
                            })
                            .collect();
                        d.child(list(t, rows))
                    }),
            );
        }
        page
    }

    // ---- Scheduled --------------------------------------------------------------------------

    fn scheduled_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let groups = board::schedule_groups(&self.ws, self.now(), &self.zone);
        if groups.is_empty() {
            return quiet(t, board::NO_SCHEDULES);
        }
        let mut page = div().flex().flex_col();
        for (i, g) in groups.iter().enumerate() {
            let rows: Vec<AnyElement> = g.rows.iter().map(|s| self.schedule_row(s, cx)).collect();
            page = page.child(
                part(i == 0)
                    .child(heading(t, g.title.clone()))
                    .child(list(t, rows)),
            );
        }
        page
    }

    fn schedule_row(&self, s: &board::ScheduleRow, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let id = |w: &str| SharedString::from(format!("{w}-{}", s.id));
        let edit = s.id.clone();
        div()
            .w_full()
            .pr(zpx(14.))
            .flex()
            .items_center()
            .gap(zpx(10.))
            .text_size(fs(13.5))
            .child(
                div()
                    .id(id("schedule"))
                    .flex_1()
                    .min_w_0()
                    .pl(zpx(14.))
                    .py(zpx(10.))
                    .flex()
                    .items_center()
                    .gap(zpx(14.))
                    .cursor_pointer()
                    .when(!s.on, |d| d.opacity(0.6))
                    .hover(|d| d.text_color(t.accent))
                    .child(
                        div()
                            .w(zpx(70.))
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(s.time.clone()),
                    )
                    .child(self.two_lines(strong(s.title.clone()).into_any_element(), &s.detail))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.edit_schedule(&edit, window, cx);
                    })),
            )
            .when_some(s.last_artefact.as_ref(), |d, a| {
                d.child(self.artefact_chip(id("last"), a, "Last result", cx))
            })
            .when_some(
                s.running_task.clone().filter(|_| s.last_artefact.is_none()),
                |d, task| {
                    d.child(
                        self.chip(id("running"), cx, move |this, _, cx| {
                            this.open_task(task.clone(), false, cx)
                        })
                        .child("Running now"),
                    )
                },
            )
            .child(self.switch(&s.id, s.on, cx))
            .into_any_element()
    }

    fn switch(&self, schedule: &str, on: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let id = schedule.to_string();
        div()
            .id(SharedString::from(format!("switch-{schedule}")))
            .w(zpx(36.))
            .h(zpx(21.))
            .p(zpx(2.))
            .flex()
            .flex_none()
            .when(on, |d| d.justify_end())
            .rounded_full()
            .bg(if on {
                t.accent
            } else {
                mix(t.border, t.muted, 0.3)
            })
            .cursor_pointer()
            .child(div().size(zpx(17.)).rounded_full().bg(gpui::white()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.ask_host(ClientMessage::TurnSchedule {
                    schedule_id: id.clone(),
                    on: !on,
                });
                cx.notify();
            }))
    }

    /// A schedule's card in a feed.
    pub(super) fn schedule_card(
        &self,
        key: &str,
        schedule_id: &str,
        title: &str,
        detail: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let id = schedule_id.to_string();
        let there = !schedule_id.is_empty();
        div()
            .id(SharedString::from(format!("schedule-card-{key}")))
            .w_full()
            .max_w(zpx(440.))
            .px(zpx(13.))
            .py(zpx(9.))
            .flex()
            .items_center()
            .gap(zpx(10.))
            .rounded(zpx(14.))
            .border_1()
            .border_color(t.border)
            .bg(t.card)
            .text_size(fs(13.5))
            .child(icon("clock-l.svg", 17., t.accent))
            .child(self.two_lines(strong(title.to_string()).into_any_element(), detail))
            .when(there, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(
                        div()
                            .flex_none()
                            .text_size(fs(12.))
                            .text_color(t.faint)
                            .child("Edit"),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.edit_schedule(&id, window, cx);
                    }))
            })
            .into_any_element()
    }

    /// The ring or clock of a task at work, for its card and its page.
    pub(super) fn task_ring(&self, p: board::Progress, live: Option<&Live>) -> AnyElement {
        work_mark(self.theme, p, live)
    }
}

//! The middle pane: a channel, 🏠 Home or 🙋 Needs you. A header with the emoji, the name and the
//! description; the feed with the agent's lines, your messages, task rows and task items (🙋 an
//! ask with its buttons, ✅ a result with its documents and Close, ⏸️ a stop with Resume and
//! Restart), which settle in place to one line once acted on; then the Active tray and the
//! composer with its override menu (Let the agent decide, Just answer, Start a task).
//!
//! Home and Needs you show the very same item messages as their channels (`hoomate_core::feed`),
//! so an item settles everywhere at once.

use crate::device::zpx;
use gpui::{
    AnyElement, ClickEvent, Context, Focusable, FontWeight, IntoElement, SharedString, div,
    prelude::*,
};
use hoomate_core::feed::{self, AskOwner, Entry};
use hoomate_core::sidebar::{state_emoji, state_label};
use hoomate_core::{Workspace, shown, words};
use hoomate_protocol::{
    Ask, AskKind, AskMode, Author, ClientMessage, Document, ItemKind, Message, OptionStyle, Task,
};

use super::{Composer, Hoomate, Pane, View, mono, now_ms, tilde};
use crate::chrome::{self, BAND, Tip};

/// The composer's three overrides, in the menu's order.
const MODES: [(AskMode, &str); 3] = [
    (AskMode::Auto, "Let the agent decide"),
    (AskMode::Answer, "Just answer"),
    (AskMode::Task, "Start a task"),
];

pub(super) fn mode_label(m: AskMode) -> &'static str {
    MODES
        .iter()
        .find(|(x, _)| *x == m)
        .map(|(_, l)| *l)
        .unwrap_or("Let the agent decide")
}

impl Hoomate {
    /// The name, emoji and one-line description of what the middle pane shows.
    fn view_meta(&self) -> (String, String, String) {
        match &self.view {
            View::NeedsYou => (
                "🙋".into(),
                "Needs you".into(),
                "Every open ask, from all channels".into(),
            ),
            View::Files => (
                "📎".into(),
                "Files".into(),
                "What you sent and what the agents made".into(),
            ),
            View::Home => (
                "🏠".into(),
                "Home".into(),
                self.ws
                    .home()
                    .map(|c| c.description.clone())
                    .unwrap_or_default(),
            ),
            View::Channel(c) => self
                .ws
                .channel(c)
                .map(|c| {
                    (
                        Workspace::channel_emoji(c).to_string(),
                        c.name.clone(),
                        c.description.clone(),
                    )
                })
                .unwrap_or_default(),
        }
    }

    /// "Message Garden plan…", or the reply hint when the next ask goes to a task.
    pub(super) fn composer_hint(&self) -> String {
        let (_, name, _) = self.view_meta();
        words::composer_hint(&name, self.reply_to.is_some())
    }

    pub(super) fn render_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let (emoji, name, desc) = self.view_meta();
        let channel = match &self.view {
            View::Channel(c) => self.ws.channel(c).cloned(),
            _ => None,
        };
        let entries = self.entries();
        let home = self.ws.home().map(|c| c.id.clone());
        // Whose items carry their channel's name: all of them in Needs you, the others in Home.
        let show_channel = |e: &Entry| match self.view {
            View::NeedsYou => true,
            View::Home => Some(e.channel) != home.as_deref(),
            View::Channel(_) | View::Files => false,
        };
        let open_ask =
            feed::open_ask(&self.ws, self.task.as_deref(), &entries).map(|(_, a)| a.id.clone());
        let mut list: Vec<AnyElement> = Vec::new();
        let every_step = shown::every_step(&self.ws);
        let mut i = 0;
        while i < entries.len() {
            let e = &entries[i];
            // With every step, a run of tool activity folds to "▸ Activity · N steps". With final
            // answers only, the few plain lines left stand alone.
            if e.message.author == Author::Activity && every_step {
                let start = i;
                while i < entries.len()
                    && entries[i].message.author == Author::Activity
                    && entries[i].channel == e.channel
                {
                    i += 1;
                }
                let lines: Vec<&Message> = entries[start..i].iter().map(|e| e.message).collect();
                list.push(self.feed_activity(start, &lines, cx));
                continue;
            }
            let shown = show_channel(e);
            if let Some(el) = self.render_entry(i, e, shown, open_ask.as_deref(), cx) {
                list.push(el);
            }
            i += 1;
        }
        if self.view == View::Files {
            list = self.files_list(cx);
        }
        if list.is_empty() {
            list.push(
                div()
                    .py(zpx(24.))
                    .text_sm()
                    .text_color(t.muted)
                    .child(if self.view == View::Files {
                        words::empty_files()
                    } else {
                        words::empty_feed(self.view == View::NeedsYou)
                    })
                    .into_any_element(),
            );
        }
        if self.view == View::Home
            && let Some(line) = self.morning_line(home.as_deref(), cx)
        {
            list.insert(0, line);
        }
        let feed_box = div()
            .id("feed")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.feed_scroll)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(zpx(14.))
                    .px(zpx(24.))
                    .py(zpx(16.))
                    .children(list),
            );
        // With the sidebar hidden, the feed is where the keys go.
        let feed_box = if self.show_sidebar {
            feed_box
        } else {
            self.keyboard_home(feed_box, cx)
        };
        let settings_for = channel.as_ref().map(|c| c.id.clone());
        let composing = !matches!(self.view, View::NeedsYou | View::Files);
        div()
            .flex_1()
            .min_w(zpx(360.))
            .h_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            // The header: the window's handle, with the pane toggles at its ends.
            .child(
                div()
                    .id("channel-band")
                    .h(zpx(BAND + 8.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(zpx(8.))
                    .pl(self.band_left(Pane::Channel, 16.))
                    .pr(self.band_right(Pane::Channel, 12.))
                    .border_b_1()
                    .border_color(t.border)
                    .map(chrome::drag_window)
                    .when(!self.show_sidebar, |d| d.child(self.sidebar_toggle(cx)))
                    .child(self.go_buttons(cx))
                    .child(div().flex_none().text_lg().child(emoji))
                    .child(
                        div()
                            .flex_none()
                            .text_color(t.text)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(t.muted)
                            .child(desc),
                    )
                    .when_some(settings_for, |d, id| {
                        d.child(
                            chrome::icon_button(
                                "channel-info",
                                "info.svg",
                                false,
                                "Channel settings",
                                t,
                            )
                            .on_click(cx.listener(
                                move |_, _: &ClickEvent, _, cx| {
                                    crate::settings::open_channel(cx, id.clone());
                                },
                            )),
                        )
                    })
                    .when(self.right_pane == Pane::Channel, |d| {
                        d.child(self.task_toggle(cx))
                    }),
            )
            .when(
                !matches!(self.status, hoomate_client::Status::Connected { .. }),
                |d| {
                    d.child(
                        div()
                            .px(zpx(24.))
                            .py(zpx(6.))
                            .bg(t.panel)
                            .text_xs()
                            .text_color(t.muted)
                            .child("Offline. What you type stays here until the laptop is back."),
                    )
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(feed_box)
                    .child(chrome::scroll_thumb(
                        "feed-thumb",
                        self.feed_scroll.clone(),
                        t,
                    )),
            )
            .when(composing, |d| {
                d.children(self.render_tray(cx))
                    .child(self.render_composer(cx))
            })
    }

    /// The morning line at the top of Home, from the hour chosen in Settings › Notifications
    /// until noon: "Good morning. 2 need you, 1 working, 0 stopped, 3 done."
    fn morning_line(&self, home: Option<&str>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.theme;
        let notify = &cx.global::<crate::device::DeviceSettings>().notify;
        let hour = (crate::notify::local_minute() / 60) as u8;
        if !feed::morning_line_shows(notify.morning_hour(), hour) {
            return None;
        }
        let at = notify
            .morning
            .map(hoomate_protocol::clock)
            .unwrap_or_default();
        Some(
            div()
                .flex()
                .gap(zpx(10.))
                .child(self.avatar(home.unwrap_or_default()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(zpx(4.))
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(zpx(6.))
                                .text_xs()
                                .text_color(t.muted)
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.text)
                                        .child("Home agent"),
                                )
                                .child(at),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(t.text)
                                .child(feed::morning_line(&self.ws)),
                        ),
                )
                .into_any_element(),
        )
    }

    /// A run of tool activity in the feed: "▸ Activity · 3 steps", which unfolds to its lines.
    fn feed_activity(&self, i: usize, lines: &[&Message], cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let key = lines.first().map(|m| m.id.clone()).unwrap_or_default();
        let open = self.unfolded.contains(&key);
        div()
            .pl(zpx(12.))
            .flex()
            .flex_col()
            .gap(zpx(2.))
            .child(
                div()
                    .id(("feed-activity", i))
                    .text_xs()
                    .text_color(t.muted)
                    .cursor_pointer()
                    .hover(|s| s.text_color(t.text))
                    .child(format!(
                        "{} Activity · {}",
                        if open { "▾" } else { "▸" },
                        feed::activity_summary(lines.len())
                    ))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if !this.unfolded.remove(&key) {
                            this.unfolded.insert(key.clone());
                        }
                        cx.notify();
                    })),
            )
            .when(open, |d| {
                d.children(lines.iter().map(|m| {
                    div()
                        .pl(zpx(14.))
                        .text_xs()
                        .text_color(t.muted)
                        .child(words::activity_line(&shown::text(&self.ws, m)))
                }))
            })
            .into_any_element()
    }

    /// The head of an agent's item: "in 🌱 Garden plan" in Home and Needs you, then anything else,
    /// then how long ago. No name or avatar: the agent's words sit on the left, yours on the right.
    fn agent_head(&self, e: &Entry, show_channel: bool, extra: Option<AnyElement>) -> gpui::Div {
        let t = self.theme;
        let label = words::place_label(&self.ws, e.channel);
        // One line however narrow the channel: the task's title gives way, the time stays.
        div()
            .flex()
            .items_baseline()
            .gap(zpx(6.))
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_xs()
            .text_color(t.muted)
            .when(show_channel, |d| d.child(div().flex_none().child(label)))
            .children(extra)
            .child(
                div()
                    .flex_none()
                    .child(hoomate_core::time::ago(e.message.at, now_ms())),
            )
    }

    /// An agent's words in a bubble on the left: five lines at most, list items as bullets
    /// (`hoomate_core::bubble`). "More" opens the whole reply in Inkuno's reader.
    pub(super) fn agent_bubble(
        &self,
        id: (&'static str, usize),
        channel: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let t = self.theme;
        let short = hoomate_core::bubble::short_reply(text);
        let lines = short.lines.into_iter().map(|l| {
            div()
                .flex()
                .gap(zpx(6.))
                .when(l.bullet, |d| {
                    d.child(div().flex_none().text_color(t.muted).child("•"))
                })
                .child(div().flex_1().min_w_0().child(l.text))
        });
        let (channel, full) = (channel.to_string(), text.to_string());
        div()
            .max_w(gpui::relative(0.8))
            .px(zpx(12.))
            .py(zpx(8.))
            .rounded(zpx(12.))
            .bg(t.panel)
            .flex()
            .flex_col()
            .gap(zpx(2.))
            .text_sm()
            .text_color(t.text)
            .children(lines)
            .when(short.more, |d| {
                d.child(
                    div()
                        .id(id)
                        .mt(zpx(2.))
                        .text_xs()
                        .text_color(t.accent)
                        .cursor_pointer()
                        .hover(|s| s.text_color(t.text))
                        .child("More ›")
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.show_full_reply(channel.clone(), full.clone(), window, cx);
                        })),
                )
            })
    }

    /// The small time under a bubble: "5m", "Yesterday".
    pub(super) fn bubble_time(&self, at: i64) -> gpui::Div {
        div()
            .px(zpx(4.))
            .text_xs()
            .text_color(self.theme.muted)
            .child(hoomate_core::time::ago(at, now_ms()))
    }

    /// The Files list: every file sent (input) and made (output), newest first, each with its
    /// icon on the left and where it came from. A click opens it in the viewer.
    fn files_list(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme;
        let open = self.document.as_ref().map(|v| v.read(cx).doc.clone());
        hoomate_core::files::list(&self.ws)
            .into_iter()
            .enumerate()
            .map(|(i, f)| {
                let shown = open.as_ref().is_some_and(|o| o.is(&f.channel_id, &f.path));
                let (channel, task, path) =
                    (f.channel_id.clone(), f.task_id.clone(), f.path.clone());
                div()
                    .id(("file-row", i))
                    .px(zpx(10.))
                    .py(zpx(8.))
                    .flex()
                    .items_center()
                    .gap(zpx(10.))
                    .rounded(zpx(8.))
                    .border_1()
                    .border_color(if shown { t.accent } else { t.border })
                    .bg(t.surface)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(div().flex_none().text_lg().child(f.kind.icon()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text)
                                    .child(f.name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(t.muted)
                                    .child(format!(
                                        "{} · {} · {}",
                                        f.way.label(),
                                        f.kind.label(),
                                        f.origin
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(t.muted)
                            .child(hoomate_core::time::ago(f.at, now_ms())),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_document(channel.clone(), task.clone(), path.clone(), window, cx);
                    }))
                    .into_any_element()
            })
            .collect()
    }

    fn avatar(&self, channel: &str) -> gpui::Div {
        let t = self.theme;
        let emoji = self
            .ws
            .channel(channel)
            .map(|c| Workspace::channel_emoji(c).to_string())
            .unwrap_or_else(|| "🤖".into());
        div()
            .size(zpx(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(zpx(8.))
            .bg(t.panel)
            .text_sm()
            .child(emoji)
    }

    fn render_entry(
        &self,
        i: usize,
        e: &Entry,
        show_channel: bool,
        keys_for: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let t = self.theme;
        let m = e.message;
        match m.author {
            // With every step the caller folds these into "▸ Activity · N steps"; alone, one
            // quiet line, as on the iPhone.
            Author::Activity => Some(
                div()
                    .pl(zpx(12.))
                    .text_xs()
                    .text_color(t.muted)
                    .child(shown::text(&self.ws, m).into_owned())
                    .into_any_element(),
            ),
            Author::You => {
                let to = m.task_id.as_ref().and_then(|id| self.ws.task(id));
                let files = self.sent_files(i, e.channel, m.task_id.as_deref(), &m.attachments, cx);
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(zpx(3.))
                        .child(
                            div()
                                .max_w(gpui::relative(0.8))
                                .px(zpx(12.))
                                .py(zpx(8.))
                                .rounded(zpx(12.))
                                .bg(t.selection)
                                .flex()
                                .flex_col()
                                .gap(zpx(2.))
                                .when_some(to, |d, to| {
                                    d.child(div().text_xs().text_color(t.muted).child(format!(
                                        "↳ to {} {}",
                                        state_emoji(to.state),
                                        to.title
                                    )))
                                })
                                .when(!m.text.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_sm()
                                            .text_color(t.text)
                                            .child(shown::text(&self.ws, m).into_owned()),
                                    )
                                })
                                .children(files),
                        )
                        .child(self.bubble_time(m.at))
                        .into_any_element(),
                )
            }
            Author::Coordinator | Author::Worker => match &e.item {
                // An ask, a result or a stop: a card on the left, as wide as it needs.
                Some(_) => Some(
                    div()
                        .max_w(gpui::relative(0.9))
                        .child(self.render_item(i, e, show_channel, keys_for, cx)?)
                        .into_any_element(),
                ),
                None => {
                    let row = e.task.map(|task| self.task_row(i, task, cx));
                    let label = show_channel.then(|| words::place_label(&self.ws, e.channel));
                    let docs =
                        self.document_chips(i, e.channel, m.task_id.as_deref(), &m.documents, cx);
                    Some(
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(zpx(4.))
                            .when_some(label, |d, l| {
                                d.child(div().text_xs().text_color(t.muted).child(l))
                            })
                            .child(self.agent_bubble(
                                ("feed-more", i),
                                e.channel,
                                &shown::text(&self.ws, m),
                                cx,
                            ))
                            .children(docs)
                            .children(row)
                            .child(self.bubble_time(m.at))
                            .into_any_element(),
                    )
                }
            },
        }
    }

    /// A task as a row: its state emoji, title, what it is on, and its steps done.
    fn task_row(&self, i: usize, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let steps = words::steps_short(task);
        let id = task.id.clone();
        let open = self.task.as_ref() == Some(&task.id);
        div()
            .id(("task-row", i))
            .mt(zpx(4.))
            .px(zpx(10.))
            .h(zpx(34.))
            .flex()
            .items_center()
            .gap(zpx(8.))
            .rounded(zpx(8.))
            .border_1()
            .border_color(if open { t.accent } else { t.border })
            .bg(t.surface)
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(
                div()
                    .flex_none()
                    .opacity(if task.closed { 0.5 } else { 1. })
                    .child(state_emoji(task.state)),
            )
            .child(
                div().flex_1().min_w_0().truncate().text_sm().child(
                    div()
                        .flex()
                        .gap(zpx(4.))
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.text)
                                .child(task.title.clone()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(t.muted)
                                .child(format!("· {}", words::task_line(task))),
                        ),
                ),
            )
            .when_some(steps, |d, steps| {
                d.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(t.muted)
                        .child(format!("{steps} ›")),
                )
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.open_task(id.clone(), false);
                cx.notify();
            }))
            .into_any_element()
    }

    /// A task item: its head ("· Needs you · Pick seed kits"), its box with the ask, the result
    /// or the stop, the settled line once acted on, and ↩ Reply and Details ›.
    fn render_item(
        &self,
        i: usize,
        e: &Entry,
        show_channel: bool,
        keys_for: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let t = self.theme;
        let item = e.item.as_ref()?;
        let m = e.message;
        let word = words::item_word(
            item.kind,
            item.settled.is_some(),
            cx.global::<crate::device::DeviceSettings>().emoji_states,
        );
        let title = e.task.map(|t| t.title.clone());
        let head_extra = div()
            .flex()
            .gap(zpx(6.))
            .min_w_0()
            .overflow_hidden()
            // The dot parts it from "in 🌱 Garden plan"; with no place before it, none.
            .when(show_channel, |d| d.child("·"))
            .child(word)
            .when_some(title, |d, title| {
                let id = e.task.map(|t| t.id.clone()).unwrap_or_default();
                d.child("·").child(
                    div()
                        .id(("item-title", i))
                        .min_w_0()
                        .truncate()
                        .text_color(t.text)
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .child(title)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open_task(id.clone(), false);
                            cx.notify();
                        })),
                )
            })
            .into_any_element();
        let mut boxed = div()
            .mt(zpx(6.))
            .px(zpx(12.))
            .py(zpx(10.))
            .rounded(zpx(9.))
            .flex()
            .flex_col()
            .gap(zpx(8.))
            .text_sm()
            .text_color(t.text);
        match item.kind {
            ItemKind::Ask => {
                boxed = boxed.bg(t.amber_soft);
                let owner = match &m.task_id {
                    Some(id) => AskOwner::Task(id.clone()),
                    None => AskOwner::Channel(e.channel.to_string()),
                };
                match item.ask {
                    Some(ask) => {
                        let keys = keys_for == Some(ask.id.as_str());
                        boxed = boxed.child(self.ask_block(i, &owner, ask, keys, cx));
                    }
                    None => boxed = boxed.child(div().child(shown::text(&self.ws, m).into_owned())),
                }
            }
            ItemKind::Result => {
                boxed = boxed
                    .bg(t.panel)
                    .child(
                        div()
                            .line_clamp(2)
                            .child(shown::text(&self.ws, m).into_owned()),
                    )
                    .children(self.document_chips(
                        i,
                        e.channel,
                        e.task.map(|t| t.id.as_str()),
                        item.documents,
                        cx,
                    ));
                if item.live
                    && let Some(task) = e.task
                {
                    let id = task.id.clone();
                    boxed = boxed.child(div().flex().gap(zpx(8.)).child(self.button(
                        SharedString::from(format!("close-{i}")),
                        "✅ Close task",
                        OptionStyle::Default,
                        cx,
                        move |this, _, _| {
                            this.send(ClientMessage::Close {
                                task_id: id.clone(),
                            })
                        },
                    )));
                }
            }
            ItemKind::Stop => {
                boxed = boxed
                    .bg(t.panel)
                    .child(div().child(shown::text(&self.ws, m).into_owned()));
                if item.live
                    && let Some(task) = e.task
                {
                    boxed =
                        boxed.child(self.stop_buttons(&format!("item-{i}"), task, "Restart", cx));
                }
            }
        }
        let settled = item.settled.clone();
        // Once acted on, the item is one line: its head and what came of it.
        let folded = settled.is_some();
        let task = e.task;
        let reply_id = task.filter(|t| !t.closed).map(|t| t.id.clone());
        let details_id = task.map(|t| t.id.clone());
        Some(
            div()
                .flex()
                .flex_col()
                .child(self.agent_head(e, show_channel, Some(head_extra)))
                .when(!folded, |d| d.child(boxed))
                .when_some(settled, |d, s| {
                    d.child(div().mt(zpx(4.)).text_xs().text_color(t.muted).child(s))
                })
                .child(
                    div()
                        .mt(zpx(6.))
                        .flex()
                        .gap(zpx(14.))
                        .when_some(reply_id.filter(|_| !folded), |d, id| {
                            d.child(self.link(
                                SharedString::from(format!("reply-{i}")),
                                "↩ Reply",
                                cx,
                                move |this, window, cx| {
                                    this.reply_to = Some(id.clone());
                                    let f = this.composer.focus_handle(cx);
                                    window.focus(&f, cx);
                                },
                            ))
                        })
                        .when_some(details_id, |d, id| {
                            d.child(self.link(
                                SharedString::from(format!("details-{i}")),
                                "Details ›",
                                cx,
                                move |this, _, _| this.open_task(id.clone(), false),
                            ))
                        }),
                )
                .into_any_element(),
        )
    }

    /// 📄 chips for a result's documents. A click opens one in the viewer, read through the host,
    /// so it works on any computer; the chip of the open document has the accent border.
    pub(super) fn document_chips(
        &self,
        i: usize,
        channel: &str,
        task: Option<&str>,
        documents: &[Document],
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        if documents.is_empty() {
            return None;
        }
        let t = self.theme;
        let folder = self
            .ws
            .channel(channel)
            .map(|c| c.folder.clone())
            .unwrap_or_default();
        let mut chips = div().flex().flex_wrap().gap(zpx(6.));
        let open = self.document.as_ref().map(|v| v.read(cx).doc.clone());
        for (j, doc) in documents.iter().enumerate() {
            let shown = open.as_ref().is_some_and(|o| o.is(channel, &doc.path));
            let (channel, task, rel) = (
                channel.to_string(),
                task.map(str::to_string),
                doc.path.clone(),
            );
            let path = std::path::Path::new(&folder).join(&doc.path);
            let tip = tilde(&path.to_string_lossy());
            let name = if doc.title.is_empty() {
                path.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| doc.path.clone())
            } else {
                doc.title.clone()
            };
            chips = chips.child(
                div()
                    .id(SharedString::from(format!("doc-{i}-{j}")))
                    .px(zpx(8.))
                    .h(zpx(24.))
                    .flex()
                    .items_center()
                    .gap(zpx(4.))
                    .rounded(zpx(6.))
                    .border_1()
                    .border_color(if shown { t.accent } else { t.border })
                    .bg(t.bg)
                    .text_xs()
                    .text_color(t.text)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .tooltip(move |_, cx| {
                        let s = tip.clone();
                        cx.new(|_| Tip(s)).into()
                    })
                    .child("📄")
                    .child(name)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_document(channel.clone(), task.clone(), rel.clone(), window, cx);
                    })),
            );
        }
        Some(chips)
    }

    /// An ask with its buttons: 🔐 an approval (the host's Approve, Approve for this task,
    /// Decline) or ❓ a question whose options are rows, numbered for the keys 1 2 3, with the
    /// suggested one marked.
    pub(super) fn ask_block(
        &self,
        i: usize,
        owner: &AskOwner,
        ask: &Ask,
        keys: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let t = self.theme;
        let icon = if ask.kind == AskKind::Approval {
            "🔐"
        } else {
            "❓"
        };
        let mut d = div().flex().flex_col().gap(zpx(8.)).child(
            div()
                .flex()
                .gap(zpx(6.))
                .child(div().flex_none().child(icon))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(ask.question.clone()),
                ),
        );
        // The raw command or files stay behind "Show details ›", closed by default.
        if !ask.detail.is_empty() {
            let open = self.details_open.contains(&ask.id);
            let aid = ask.id.clone();
            d = d.child(div().flex().child(self.link(
                SharedString::from(format!("ask-detail-{i}-{}", ask.id)),
                if open {
                    "Hide details"
                } else {
                    "Show details ›"
                },
                cx,
                move |this, _, _| {
                    if !this.details_open.remove(&aid) {
                        this.details_open.insert(aid.clone());
                    }
                },
            )));
            if open {
                d = d.child(
                    div()
                        .p(zpx(8.))
                        .rounded(zpx(6.))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.bg)
                        .text_xs()
                        .font_family(mono())
                        .text_color(t.text)
                        .child(ask.detail.clone()),
                );
            }
        }
        if ask.kind == AskKind::Approval {
            let mut row = div().flex().flex_wrap().gap(zpx(8.));
            for (n, o) in ask.options.iter().enumerate() {
                let (owner, aid, oid) = (owner.clone(), ask.id.clone(), o.id.clone());
                let label = if keys && n < 3 {
                    format!("{}  {}", n + 1, o.label)
                } else {
                    o.label.clone()
                };
                row = row.child(self.button(
                    SharedString::from(format!("opt-{i}-{}", o.id)),
                    label,
                    o.style,
                    cx,
                    move |this, _, _| this.answer(&owner, &aid, &oid),
                ));
            }
            d = d.child(row);
        } else {
            let mut rows = div().flex().flex_col().gap(zpx(6.));
            for (n, o) in ask.options.iter().enumerate() {
                let (owner, aid, oid) = (owner.clone(), ask.id.clone(), o.id.clone());
                let suggested = o.style == OptionStyle::Primary;
                rows = rows.child(
                    div()
                        .id(SharedString::from(format!("opt-{i}-{}", o.id)))
                        .px(zpx(10.))
                        .py(zpx(7.))
                        .flex()
                        .items_center()
                        .gap(zpx(8.))
                        .rounded(zpx(8.))
                        .border_1()
                        .border_color(if suggested { t.accent } else { t.border })
                        .bg(t.bg)
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .when(keys && n < 3, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .w(zpx(18.))
                                    .h(zpx(18.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(zpx(4.))
                                    .border_1()
                                    .border_color(t.border)
                                    .text_xs()
                                    .text_color(t.muted)
                                    .child((n + 1).to_string()),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if o.style == OptionStyle::Danger {
                                    t.red
                                } else {
                                    t.text
                                })
                                .child(o.label.clone()),
                        )
                        .when(suggested, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .px(zpx(6.))
                                    .rounded_full()
                                    .bg(t.accent.opacity(0.15))
                                    .text_xs()
                                    .text_color(t.accent)
                                    .child("Suggested"),
                            )
                        })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.answer(&owner, &aid, &oid);
                            cx.notify();
                        })),
                );
            }
            d = d.child(rows);
        }
        d
    }

    /// Resume and Restart for a stopped task.
    pub(super) fn stop_buttons(
        &self,
        key: &str,
        task: &Task,
        restart_label: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (a, b) = (task.id.clone(), task.id.clone());
        div()
            .flex()
            .gap(zpx(8.))
            .child(self.button(
                SharedString::from(format!("resume-{key}")),
                "Resume",
                OptionStyle::Primary,
                cx,
                move |this, _, _| this.send(ClientMessage::Resume { task_id: a.clone() }),
            ))
            .child(self.button(
                SharedString::from(format!("restart-{key}")),
                restart_label,
                OptionStyle::Default,
                cx,
                move |this, _, _| this.send(ClientMessage::Restart { task_id: b.clone() }),
            ))
    }

    /// The Active tray: the channel's live tasks as chips, above the composer.
    fn render_tray(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let t = self.theme;
        let channel = self.composer_channel()?;
        let tasks = feed::active(&self.ws, &channel);
        if tasks.is_empty() {
            return None;
        }
        let mut row = div()
            .id("tray")
            .px(zpx(24.))
            .pt(zpx(8.))
            .flex()
            .items_center()
            .gap(zpx(6.))
            .overflow_x_scroll()
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.muted)
                    .child("Active"),
            );
        for (i, task) in tasks.iter().enumerate() {
            let id = task.id.clone();
            let label = state_label(task);
            row = row.child(
                div()
                    .id(("tray-chip", i))
                    .flex_none()
                    .max_w(zpx(220.))
                    .h(zpx(26.))
                    .px(zpx(8.))
                    .flex()
                    .items_center()
                    .gap(zpx(5.))
                    .rounded_full()
                    .border_1()
                    .border_color(if self.task.as_ref() == Some(&task.id) {
                        t.accent
                    } else {
                        t.border
                    })
                    .bg(t.surface)
                    .text_xs()
                    .text_color(t.text)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .tooltip(move |_, cx| {
                        let s = label.to_string();
                        cx.new(|_| Tip(s)).into()
                    })
                    .child(state_emoji(task.state))
                    .child(div().min_w_0().truncate().child(task.title.clone()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open_task(id.clone(), false);
                        cx.notify();
                    })),
            );
        }
        Some(row)
    }

    /// The composer: "↩ Replying to …" when an item's Reply was pressed, the field, the override
    /// menu (hidden while replying), and Send.
    fn render_composer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let offline = self.client_offline();
        let reply_to = self
            .reply_to
            .as_ref()
            .and_then(|id| self.ws.task(id))
            .cloned();
        let replying = reply_to.is_some();
        let menu = self.mode_menu && !replying;
        div().px(zpx(24.)).pb(zpx(12.)).pt(zpx(8.)).child(
            self.drop_files(div(), Composer::Channel, cx)
                .relative()
                .flex()
                .flex_col()
                .gap(zpx(6.))
                .px(zpx(12.))
                .py(zpx(8.))
                .rounded(zpx(10.))
                .border_1()
                .border_color(t.border)
                .bg(t.surface)
                .text_sm()
                .text_color(t.text)
                .when_some(reply_to, |d, task| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(zpx(6.))
                            .text_xs()
                            .text_color(t.muted)
                            .child("↩ Replying to")
                            .child(state_emoji(task.state))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text)
                                    .child(task.title.clone()),
                            )
                            .child(
                                div()
                                    .id("reply-clear")
                                    .px(zpx(4.))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(t.text))
                                    .child("✕")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.reply_to = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                })
                .children(self.picked_row(Composer::Channel, cx))
                .child(self.composer.clone())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(zpx(8.))
                        .child(self.attach_button(Composer::Channel, cx))
                        .when(!replying, |d| {
                            d.child(
                                div()
                                    .id("mode")
                                    .h(zpx(26.))
                                    .px(zpx(8.))
                                    .flex()
                                    .items_center()
                                    .gap(zpx(4.))
                                    .rounded(zpx(6.))
                                    .text_xs()
                                    .text_color(if self.mode == AskMode::Auto {
                                        t.muted
                                    } else {
                                        t.accent
                                    })
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.hover))
                                    .child(mode_label(self.mode))
                                    .child("▾")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.mode_menu = !this.mode_menu;
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(div().flex_1())
                        .child(div().text_xs().text_color(t.muted).child("Enter to send"))
                        .child(self.button(
                            "send",
                            if offline { "Offline" } else { "Send" },
                            OptionStyle::Primary,
                            cx,
                            |this, _, cx| this.send_ask(cx),
                        )),
                )
                .when(menu, |d| d.child(self.mode_menu_box(cx))),
        )
    }

    /// The override menu, above the composer's bar.
    fn mode_menu_box(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let mut menu = div()
            .absolute()
            .bottom(zpx(44.))
            .left(zpx(8.))
            .w(zpx(220.))
            .py(zpx(4.))
            .flex()
            .flex_col()
            .rounded(zpx(8.))
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .shadow_lg();
        for (i, (mode, label)) in MODES.iter().enumerate() {
            let mode = *mode;
            let on = mode == self.mode;
            menu = menu.child(
                div()
                    .id(("mode-row", i))
                    .mx(zpx(4.))
                    .px(zpx(8.))
                    .h(zpx(30.))
                    .flex()
                    .items_center()
                    .gap(zpx(8.))
                    .rounded(zpx(6.))
                    .text_sm()
                    .text_color(t.text)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(div().w(zpx(12.)).text_color(t.accent).child(if on {
                        "✓"
                    } else {
                        ""
                    }))
                    .child(*label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.mode = mode;
                        this.mode_menu = false;
                        let f = this.composer.focus_handle(cx);
                        window.focus(&f, cx);
                        cx.notify();
                    })),
            );
        }
        menu
    }
}

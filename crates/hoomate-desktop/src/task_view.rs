//! The right pane: one task, looked at closely. The band (state, title, Stop, Close task), where
//! the task stands (its ask, its stop, or its result), the checklist with hoocode's marks
//! (✓ ◉ ○ ⊗), the conversation with the worker with tool activity folded, and a reply field
//! that goes to this task's agent. No commands or session lines here: ⋯ › Copy session line
//! copies it.

use gpui::{AnyElement, ClickEvent, Context, FontWeight, IntoElement, div, prelude::*, px};
use std::borrow::Cow;

use hoomate_core::feed::{self, AskOwner, Block};
use hoomate_core::shown;
use hoomate_core::sidebar::state_emoji;
use hoomate_protocol::{
    AskKind, Author, ClientMessage, Document, Message, OptionStyle, Place, Task, TaskState,
};

use super::{Composer, Hoomate, Pane, mono, now_ms};
use crate::chrome::{self, BAND, Tip};

/// What the reply field says, by where the task stands.
pub(super) fn reply_hint(task: &Task) -> &'static str {
    match (&task.ask, task.state) {
        (Some(a), TaskState::NeedsYou) if a.kind == AskKind::Input => "Answer in your own words…",
        (_, TaskState::Done) => "Ask for a change (reopens the work)…",
        _ => "Message the worker directly…",
    }
}

/// An uppercase label over a part of the task view ("PROGRESS · 2 OF 5").
fn section_label(text: impl Into<gpui::SharedString>, t: crate::theme::Theme) -> gpui::Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.muted)
        .child(text.into())
}

impl Hoomate {
    /// The colour of the task's state word: amber waits on you, accent works, red failed.
    fn state_color(&self, task: &Task) -> gpui::Hsla {
        let t = self.theme;
        match task.state {
            _ if task.closed => t.muted,
            TaskState::NeedsYou => t.amber,
            TaskState::Working => t.accent,
            TaskState::Stopped if task.failure.is_some() => t.red,
            TaskState::Stopped => t.muted,
            TaskState::Done => t.green,
        }
    }

    /// The task's last result item in its channel's feed: its words and its documents.
    fn result_of<'a>(&'a self, task: &Task) -> Option<(Cow<'a, str>, &'a [Document])> {
        feed::task_result(&self.ws, task).map(|(m, docs)| (shown::text(&self.ws, m), docs))
    }

    /// The card at the top of the task: 🙋 its ask, ⏸️ its stop, or ✅ its result.
    fn state_card(&self, task: &Task, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.theme;
        let card = |bg| {
            div()
                .px(px(12.))
                .py(px(10.))
                .rounded(px(9.))
                .bg(bg)
                .flex()
                .flex_col()
                .gap(px(8.))
                .text_sm()
                .text_color(t.text)
        };
        let head = |s: &'static str| {
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.muted)
                .child(s)
        };
        match task.state {
            TaskState::NeedsYou => {
                let ask = task.ask.as_ref()?;
                let owner = AskOwner::Task(task.id.clone());
                Some(
                    card(t.amber_soft)
                        .child(head("🙋 Needs you"))
                        .child(self.ask_block(9_000, &owner, ask, true, cx))
                        .into_any_element(),
                )
            }
            TaskState::Stopped => {
                let reason = match &task.failure {
                    Some(f) => format!("Failed: {f}"),
                    None => "You stopped this task. Resume picks up where it left off.".into(),
                };
                Some(
                    card(t.panel)
                        .child(head("⏸️ Stopped"))
                        .child(div().child(reason))
                        .child(self.stop_buttons("task", task, "Restart in a new session", cx))
                        .into_any_element(),
                )
            }
            TaskState::Done => {
                let text = feed::result_words(&self.ws, task);
                let docs = self
                    .result_of(task)
                    .map(|(_, d)| d.to_vec())
                    .unwrap_or_default();
                let id = task.id.clone();
                let closed = task.closed;
                Some(
                    card(t.panel)
                        .child(head(if closed {
                            "✅ Closed"
                        } else {
                            "✅ Done · ready to review"
                        }))
                        .when(!text.is_empty(), |d| d.child(div().child(text)))
                        .children(self.document_chips(
                            9_000,
                            &task.channel_id,
                            Some(&task.id),
                            &docs,
                            cx,
                        ))
                        .child(div().flex().gap(px(8.)).child(if closed {
                            self.button(
                                "task-reopen",
                                "Reopen",
                                OptionStyle::Default,
                                cx,
                                move |this, _, _| {
                                    this.send(ClientMessage::Reopen {
                                        task_id: id.clone(),
                                    })
                                },
                            )
                        } else {
                            self.button(
                                "task-close-card",
                                "✅ Close task",
                                OptionStyle::Primary,
                                cx,
                                move |this, _, _| {
                                    this.send(ClientMessage::Close {
                                        task_id: id.clone(),
                                    })
                                },
                            )
                        }))
                        .into_any_element(),
                )
            }
            TaskState::Working => None,
        }
    }

    /// "Progress · 2 of 5" and the steps with their marks.
    fn checklist_block(&self, task: &Task) -> Option<AnyElement> {
        if task.steps.is_empty() {
            return None;
        }
        let t = self.theme;
        let steps = feed::checklist(task);
        let mut list = div().flex().flex_col().gap(px(4.));
        for (mark, text) in steps {
            let color = match mark {
                feed::Mark::Done => t.green,
                feed::Mark::Doing => t.accent,
                feed::Mark::Stopped => t.red,
                feed::Mark::ToDo => t.muted,
            };
            list = list.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .text_sm()
                    .child(
                        div()
                            .flex_none()
                            .w(px(14.))
                            .text_color(color)
                            .child(mark.glyph()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(if mark == feed::Mark::Done {
                                t.muted
                            } else {
                                t.text
                            })
                            .child(text.to_string()),
                    ),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(section_label(feed::progress_label(task).to_uppercase(), t))
                .child(list)
                .into_any_element(),
        )
    }

    /// One message of the conversation with the worker.
    fn thread_message(
        &self,
        i: usize,
        task: &Task,
        m: &Message,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        // A plain-word activity line ("You approved."): one quiet line, as on the iPhone.
        if m.author == Author::Activity {
            return div()
                .text_xs()
                .text_color(t.muted)
                .child(m.text.clone())
                .into_any_element();
        }
        let files = self.sent_files(i, &task.channel_id, Some(&task.id), &m.attachments, cx);
        let who = match m.author {
            Author::You => "You",
            Author::Worker => "Worker",
            Author::Coordinator => "Channel agent",
            Author::Activity => "",
        };
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .text_xs()
                    .text_color(t.muted)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(who),
                    )
                    .child(hoomate_core::time::ago(m.at, now_ms())),
            )
            .child(
                div()
                    .when(m.author == Author::You, |d| {
                        d.px(px(10.)).py(px(6.)).rounded(px(8.)).bg(t.selection)
                    })
                    .text_sm()
                    .text_color(t.text)
                    .when(!m.text.is_empty(), |d| {
                        d.child(shown::text(&self.ws, m).into_owned())
                    }),
            )
            .children(files)
            .into_any_element()
    }

    /// "▸ Activity · 3 steps", which unfolds to its lines.
    fn activity_block(
        &self,
        i: usize,
        id: &str,
        lines: &[&Message],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let open = self.unfolded.contains(id);
        let key = id.to_string();
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .id(("activity", i))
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
                        .pl(px(14.))
                        .text_xs()
                        .font_family(mono())
                        .text_color(t.muted)
                        .child(m.text.clone())
                }))
            })
            .into_any_element()
    }

    pub(super) fn render_task(&self, task: &Task, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let messages: Vec<Message> = self.ws.messages(&Place::Task(task.id.clone())).to_vec();
        let mut convo = div().flex().flex_col().gap(px(12.));
        for (i, b) in feed::thread(
            &messages,
            shown::every_step(&self.ws),
            shown::working(&self.ws, &Place::Task(task.id.clone())),
        )
        .iter()
        .enumerate()
        {
            convo = convo.child(match b {
                Block::Message(m) => self.thread_message(i, task, m, cx),
                Block::Activity { id, lines } => self.activity_block(i, id, lines, cx),
            });
        }
        let head = feed::task_head(&self.ws, task, now_ms());
        let state_color = self.state_color(task);
        // While the task is open, the documents its newest result made so far.
        let docs: Vec<Document> = if task.state == TaskState::Done {
            Vec::new()
        } else {
            self.result_of(task)
                .map(|(_, d)| d.to_vec())
                .unwrap_or_default()
        };
        let (stop_id, close_id, menu_id) = (task.id.clone(), task.id.clone(), task.id.clone());
        let stoppable = matches!(task.state, TaskState::Working | TaskState::NeedsYou);
        let wide = !self.show_channel;
        div()
            .when(wide, |d| d.flex_1())
            .when(!wide, |d| d.w(px(self.pane_w)).flex_none())
            .h_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .border_l_1()
            .border_color(t.border)
            // The band: state, title, Stop, Close task, and the pane toggle.
            .child(
                div()
                    .id("task-band")
                    .h(px(BAND + 8.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(self.band_left(Pane::Task, 16.))
                    .pr(self.band_right(Pane::Task, 12.))
                    .border_b_1()
                    .border_color(t.border)
                    .map(chrome::drag_window)
                    .when(self.left_pane == Pane::Task, |d| {
                        d.child(self.sidebar_toggle(cx))
                    })
                    // With the channel hidden, Back and Forward move here from its header.
                    .when(!self.show_channel, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .flex()
                                .child(self.go_button(false, cx))
                                .child(self.go_button(true, cx)),
                        )
                    })
                    .child(div().flex_none().child(state_emoji(task.state)))
                    .child(
                        div()
                            .id("task-title")
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .truncate()
                            .tooltip({
                                let title = task.title.clone();
                                move |_, cx| cx.new(|_| Tip(title.clone())).into()
                            })
                            .child(task.title.clone()),
                    )
                    .when(stoppable, |d| {
                        d.child(self.button(
                            "task-stop",
                            "Stop",
                            OptionStyle::Danger,
                            cx,
                            move |this, _, _| {
                                this.send(ClientMessage::Stop {
                                    task_id: stop_id.clone(),
                                })
                            },
                        ))
                    })
                    .when(!task.closed, |d| {
                        d.child(self.button(
                            "task-close",
                            "Close task",
                            OptionStyle::Default,
                            cx,
                            move |this, _, _| {
                                this.send(ClientMessage::Close {
                                    task_id: close_id.clone(),
                                })
                            },
                        ))
                    })
                    .child(
                        chrome::icon_button("task-more", "more.svg", false, "More", t).on_click(
                            cx.listener(move |this, e: &ClickEvent, _, cx| {
                                this.open_menu(
                                    hoomate_core::reorganise::Node::Task(menu_id.clone()),
                                    e.position(),
                                    cx,
                                )
                            }),
                        ),
                    )
                    .child(self.task_close_pane(cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .id("thread")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.thread_scroll)
                            .child(
                                div()
                                    .px(px(20.))
                                    .py(px(14.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(16.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .text_xs()
                                            .text_color(t.muted)
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(state_color)
                                                    .child(format!(
                                                        "{} {}",
                                                        state_emoji(task.state),
                                                        head.state
                                                    )),
                                            )
                                            .child(head.rest),
                                    )
                                    .child(
                                        div()
                                            .px(px(10.))
                                            .py(px(6.))
                                            .rounded(px(6.))
                                            .bg(t.panel)
                                            .text_xs()
                                            .text_color(t.muted)
                                            .child(head.back),
                                    )
                                    .children(self.state_card(task, cx))
                                    .when(!docs.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(8.))
                                                .child(section_label("DOCUMENTS SO FAR", t))
                                                .children(self.document_chips(
                                                    9_100,
                                                    &task.channel_id,
                                                    Some(&task.id),
                                                    &docs,
                                                    cx,
                                                )),
                                        )
                                    })
                                    .children(self.checklist_block(task))
                                    .when(!messages.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(10.))
                                                .child(section_label(
                                                    "CONVERSATION WITH THE WORKER",
                                                    t,
                                                ))
                                                .child(convo),
                                        )
                                    }),
                            ),
                    )
                    .child(chrome::scroll_thumb(
                        "thread-thumb",
                        self.thread_scroll.clone(),
                        t,
                    )),
            )
            // The reply goes to this task's agent.
            .child(
                div().px(px(16.)).pt(px(8.)).pb(px(12.)).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.surface)
                        .text_sm()
                        .text_color(t.text)
                        .children(self.picked_row(Composer::Task, cx))
                        .child(self.reply.clone())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(self.attach_button(Composer::Task, cx))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(t.muted)
                                        .child("Goes to this task's agent"),
                                )
                                .child(self.button(
                                    "reply",
                                    "Send",
                                    OptionStyle::Primary,
                                    cx,
                                    |this, _, cx| this.send_reply(cx),
                                )),
                        ),
                ),
            )
    }
}

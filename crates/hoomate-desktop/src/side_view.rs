//! The pane on the right: a task, a channel's artefacts, or what its agent remembers; and an
//! open artefact, which takes the whole space with Back first.

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, SharedString, Stateful, div,
    prelude::*, px,
};
use hoomate_core::artefacts::{self, FileKind};
use hoomate_core::board::StateMark;
use hoomate_core::context::{self, ContextRow};
use hoomate_core::document::{DocState, is_markdown};
use hoomate_core::feed::{self, LineKind, Mark, StepRow, TaskPage};
use hoomate_core::live::{Alive, Live};
use hoomate_core::reorganise::Node;
use hoomate_core::words::channel_name;
use hoomate_protocol::{ClientMessage, ContextKind};

use super::parts::{
    Look, alive_color, fs, heading, icon, list, quiet, state_mark, strong, tag, tag_of,
};
use super::place_view::part;
use super::{Alone, Full, Hoomate, Pane, Side, View, Viewer, key};
use crate::chrome;
use crate::device::zpx;
use crate::document::Zoom;
use crate::theme::mix;

/// The width of a task that has the window to itself.
const COLUMN: f32 = 760.;

impl Hoomate {
    /// The right pane, `full` when it has the whole space.
    pub(super) fn render_side(&self, full: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let pane = div()
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(t.bg)
            .map(|d| {
                if full {
                    d.flex_1()
                } else {
                    d.w(px(self.pane_w))
                        .flex_none()
                        .border_l_1()
                        .border_color(t.border)
                }
            });
        if let Some(v) = &self.viewer {
            return self.artefact_view(pane, v, cx).into_any_element();
        }
        match &self.side {
            Some(Side::Task(id)) => {
                let Some(p) = feed::task_page(&self.ws, id, self.now(), &self.zone) else {
                    return pane.into_any_element();
                };
                let body = self.task_body(&p, cx).mx_auto().max_w(zpx(COLUMN));
                pane.child(self.task_band(&p, cx))
                    .child(self.scrolled("task", &self.side_scroll, div().child(body), cx))
                    .child(self.side_box_view(full, cx))
                    .into_any_element()
            }
            Some(side) => {
                let View::Channel(channel) = &self.view else {
                    return pane.into_any_element();
                };
                let arts = *side == Side::Artefacts;
                let body = if arts {
                    self.channel_artefacts(channel, cx)
                } else {
                    self.context_page(channel, cx)
                };
                let (name, title) = if arts {
                    ("artefacts.svg", "Artefacts")
                } else {
                    ("context.svg", "Context")
                };
                let band = self
                    .band("side-band", Pane::Side)
                    .children(self.sidebar_button(Pane::Side, cx))
                    .child(icon(name, 16., t.muted))
                    .child(
                        div()
                            .flex_1()
                            .pl(zpx(3.))
                            .text_size(fs(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .when(arts, |d| {
                        d.child(self.small_button(
                            "add-here",
                            "plus.svg",
                            "Add",
                            cx,
                            |this, _, cx| this.add_files(cx),
                        ))
                    })
                    .child(self.alone_button(Alone::Side, cx))
                    .child(self.close_button(cx));
                pane.child(band)
                    .child(
                        self.scrolled(
                            "side",
                            &self.side_scroll,
                            div()
                                .px(zpx(16.))
                                .py(zpx(14.))
                                .child(body.w_full().mx_auto().max_w(zpx(COLUMN))),
                            cx,
                        ),
                    )
                    .into_any_element()
            }
            None => pane.into_any_element(),
        }
    }

    fn close_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        chrome::icon_button(
            "close-pane",
            "close.svg",
            false,
            format!("Close  {}", key("⌘W")),
            self.theme,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_pane(window, cx)))
    }

    /// "‹ 🌱 Garden": up one step.
    fn up_chip(
        &self,
        id: &'static str,
        label: String,
        tip: String,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut gpui::Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let t = self.theme;
        let el = div()
            .id(id)
            .min_w_0()
            .h(zpx(28.))
            .pl(zpx(4.))
            .pr(zpx(9.))
            .flex()
            .items_center()
            .gap(zpx(3.))
            .rounded(zpx(7.))
            .text_size(fs(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.muted)
            .cursor_pointer()
            .hover(|s| s.bg(t.hover).text_color(t.text))
            .child(icon("back.svg", 14., t.muted))
            .child(div().min_w_0().truncate().child(label))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                on(this, window, cx);
                cx.notify();
            }));
        Self::tip(el, tip)
    }

    fn options_button(&self, node: Node, cx: &mut Context<Self>) -> Stateful<Div> {
        chrome::icon_button("side-options", "more-l.svg", false, "Options", self.theme).on_click(
            cx.listener(move |this, e: &ClickEvent, _, cx| {
                this.open_menu(node.clone(), e.position(), cx);
            }),
        )
    }

    // ---- a task -----------------------------------------------------------------------------

    fn task_band(&self, p: &TaskPage, cx: &mut Context<Self>) -> impl IntoElement {
        let channel = p.channel_id.clone();
        self.band("task-band", Pane::Side)
            .children(self.sidebar_button(Pane::Side, cx))
            .child(self.up_chip(
                "up-to-channel",
                p.channel.clone(),
                "Up one level".into(),
                cx,
                move |this, _, _| {
                    this.side = None;
                    this.alone = None;
                    this.show_channel(channel.clone());
                },
            ))
            .child(div().flex_1())
            .child(self.options_button(Node::Task(p.task_id.clone()), cx))
            .child(self.alone_button(Alone::Side, cx))
            .child(self.close_button(cx))
    }

    fn task_body(&self, p: &TaskPage, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let node = Node::Task(p.task_id.clone());
        let schedule = p.schedule_id.clone();
        let title = if self.renames_in_pane(&node) {
            self.rename_box(18.).into_any_element()
        } else {
            let el = div()
                .id("task-title")
                .text_size(fs(19.))
                .line_height(gpui::relative(1.3))
                .font_weight(FontWeight::BOLD)
                .child(p.title.clone())
                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                    if e.click_count() == 2 {
                        this.start_rename(node.clone(), window, cx);
                    }
                }));
            Self::tip(el, "Double click to rename").into_any_element()
        };
        let mut body = div()
            .w_full()
            .px(zpx(18.))
            .pt(zpx(14.))
            .pb(zpx(12.))
            .flex()
            .flex_col()
            .child(title)
            .child(
                div()
                    .mt(zpx(6.))
                    .flex()
                    .items_center()
                    .gap(zpx(5.))
                    .text_size(fs(12.5))
                    .child(state_mark(t, p.mark, self.emoji_on(cx), 12.5))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(match p.mark {
                                StateMark::NeedsYou | StateMark::Stuck => t.amber,
                                StateMark::Stopped => t.red,
                                StateMark::Working => p
                                    .live
                                    .as_ref()
                                    .map_or(t.accent, |l| alive_color(t, l.alive)),
                                StateMark::InLine => t.accent,
                                _ => t.muted,
                            })
                            .child(p.word.clone()),
                    )
                    .when(!p.schedule.is_empty(), |d| {
                        d.child(self.link(
                            "task-schedule",
                            format!("· {}", p.schedule),
                            cx,
                            move |this, window, cx| this.edit_schedule(&schedule, window, cx),
                        ))
                    }),
            )
            .child(self.task_now(p, cx));
        let made = self.artefact_list("task", &p.artefacts, cx);
        if let Some(made) = made {
            body = body.child(div().mt(zpx(12.)).child(made));
        }
        if !p.steps.is_empty() || !p.earlier.is_empty() {
            body = body.child(self.steps(p, cx));
        }
        if !p.decisions.is_empty() {
            let rows: Vec<AnyElement> = p
                .decisions
                .iter()
                .enumerate()
                .map(|(i, x)| self.decision_row("task", i, x, false, cx))
                .collect();
            body = body.child(
                div()
                    .mt(zpx(16.))
                    .child(heading(t, "Decisions").mb(zpx(6.)))
                    .children(rows),
            );
        }
        if !p.messages.is_empty() {
            let rows: Vec<AnyElement> = p
                .messages
                .iter()
                .map(|l| match &l.kind {
                    LineKind::Time { text } => self.time_line(text).into_any_element(),
                    LineKind::You { text, files, .. } => {
                        let words = files
                            .iter()
                            .map(|f| format!("📎 {}", f.name))
                            .chain((!text.is_empty()).then(|| text.clone()))
                            .collect::<Vec<_>>()
                            .join("\n");
                        div()
                            .flex()
                            .justify_end()
                            .child(self.your_words(&words, "").max_w(gpui::relative(0.88)))
                            .into_any_element()
                    }
                    LineKind::Say { text, .. } => div()
                        .flex()
                        .child(
                            self.agent_words(&l.id, &p.channel_id, text, cx)
                                .max_w(gpui::relative(0.88)),
                        )
                        .into_any_element(),
                    LineKind::Quiet { text, .. } => div()
                        .self_center()
                        .text_size(fs(12.))
                        .text_color(t.faint)
                        .child(text.clone())
                        .into_any_element(),
                    _ => div().into_any_element(),
                })
                .collect();
            body = body.child(
                div()
                    .mt(zpx(16.))
                    .flex()
                    .flex_col()
                    .gap(zpx(5.))
                    .child(heading(t, "Messages"))
                    .children(rows),
            );
        }
        body
    }

    /// How the agent is: what it does or why it is quiet, how long it runs, and what the person can
    /// do about one that says nothing.
    fn live_lines(&self, p: &TaskPage, l: &Live, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let (check, retry) = (p.task_id.clone(), p.task_id.clone());
        div()
            .mt(zpx(9.))
            .flex()
            .flex_col()
            .gap(zpx(2.))
            .text_size(fs(12.5))
            .text_color(t.muted)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(zpx(8.))
                    .child(
                        div()
                            .when(l.alive == Alive::Stuck, |d| d.text_color(t.amber))
                            // The line under the title says "May be stuck" already.
                            .child(l.words.clone()),
                    )
                    .child(div().text_color(t.faint).child(l.time.clone())),
            )
            .when(l.ask, |d| {
                d.child(
                    div()
                        .mt(zpx(8.))
                        .flex()
                        .gap(zpx(8.))
                        .child(self.button(
                            "check",
                            "Check",
                            Look::Plain,
                            None,
                            cx,
                            move |this, _, _| {
                                this.ask_host(ClientMessage::Check {
                                    task_id: check.clone(),
                                })
                            },
                        ))
                        .child(self.button(
                            "retry",
                            "Retry this step",
                            Look::Plain,
                            None,
                            cx,
                            move |this, _, _| {
                                this.ask_host(ClientMessage::Resume {
                                    task_id: retry.clone(),
                                })
                            },
                        )),
                )
            })
    }

    /// What matters now: the question, the stop, the result, or the step it is on.
    fn task_now(&self, p: &TaskPage, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let id = p.task_id.clone();
        if let Some(turn) = &p.turn {
            return self
                .card(!turn.stopped)
                .mt(zpx(12.))
                .child(self.turn_block("task", turn, true, cx))
                .into_any_element();
        }
        if p.dropped {
            return self
                .card(false)
                .mt(zpx(12.))
                .child(
                    div()
                        .mt(zpx(4.))
                        .text_size(fs(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("You dropped this."),
                )
                .child(div().mt(zpx(10.)).flex().child(self.button(
                    "pick-up",
                    "Pick it up again",
                    Look::Main,
                    None,
                    cx,
                    move |this, _, _| {
                        this.ask_host(ClientMessage::Resume {
                            task_id: id.clone(),
                        })
                    },
                )))
                .into_any_element();
        }
        if !matches!(
            p.mark,
            StateMark::Working | StateMark::Stuck | StateMark::InLine
        ) {
            return div()
                .mt(zpx(12.))
                .child(self.rich_text("result", &p.channel_id, &p.line, cx))
                .into_any_element();
        }
        let fold = format!("activity:{}", p.task_id);
        let open = self.open.contains(&fold);
        self.card(false)
            .mt(zpx(12.))
            .pt(zpx(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(zpx(10.))
                    .child(self.task_ring(p.progress, p.live.as_ref()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(fs(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(p.line.clone()),
                    )
                    .child(self.button(
                        "stop",
                        "Stop",
                        Look::Danger,
                        None,
                        cx,
                        move |this, _, _| {
                            this.ask_host(ClientMessage::Stop {
                                task_id: id.clone(),
                            })
                        },
                    )),
            )
            .when_some(
                p.live
                    .as_ref()
                    .filter(|l| l.ask || !l.words.is_empty() || !l.time.is_empty()),
                |d, l| d.child(self.live_lines(p, l, cx)),
            )
            .when(!p.activity.is_empty(), |d| {
                d.when(open, |d| {
                    d.child(
                        div()
                            .mt(zpx(9.))
                            .flex()
                            .flex_col()
                            .gap(zpx(2.))
                            .text_size(fs(12.5))
                            .text_color(t.muted)
                            .children(p.activity.iter().map(|a| div().child(a.clone()))),
                    )
                })
                .child(div().mt(zpx(9.)).flex().child(self.link(
                    "activity",
                    if open {
                        "Hide activity"
                    } else {
                        "Show activity"
                    },
                    cx,
                    move |this, _, _| this.flip(&fold),
                )))
            })
            .into_any_element()
    }

    fn step_row(&self, s: &StepRow) -> Div {
        let t = self.theme;
        div()
            .py(zpx(3.))
            .flex()
            .gap(zpx(8.))
            .text_size(fs(13.))
            .child(
                div()
                    .w(zpx(14.))
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .text_color(match s.mark {
                        Mark::Done => t.green,
                        Mark::Doing => t.accent,
                        Mark::ToDo => t.faint,
                        Mark::Stopped => t.red,
                    })
                    .child(s.mark.glyph()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(s.mark == Mark::ToDo, |d| d.text_color(t.muted))
                    .child(s.text.clone()),
            )
    }

    /// "Steps ▬▬▬── 2 of 5  Show".
    fn steps(&self, p: &TaskPage, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let fold = format!("steps:{}", p.task_id);
        let open = self.open.contains(&fold);
        let head = div()
            .id("steps")
            .flex()
            .items_center()
            .gap(zpx(8.))
            .cursor_pointer()
            .child(heading(t, "Steps"))
            .child(
                div()
                    .w(zpx(90.))
                    .h(zpx(4.))
                    .rounded_full()
                    .bg(t.border)
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(p.progress.part()))
                            .rounded_full()
                            .bg(t.accent),
                    ),
            )
            .child(
                div()
                    .text_size(fs(12.))
                    .text_color(t.faint)
                    .child(format!("{} of {}", p.progress.done, p.progress.total)),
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
                this.flip(&fold);
                cx.notify();
            }));
        div().mt(zpx(16.)).child(head).when(open, |d| {
            d.child(
                div()
                    .mt(zpx(8.))
                    .children(p.steps.iter().map(|s| self.step_row(s))),
            )
            .children(p.earlier.iter().enumerate().map(|(i, plan)| {
                div()
                    .mt(zpx(10.))
                    .child(
                        div()
                            .mb(zpx(3.))
                            .text_size(fs(12.))
                            .text_color(t.faint)
                            .child(if p.earlier.len() == 1 {
                                "Earlier plan".to_string()
                            } else {
                                format!("Earlier plan {}", i + 1)
                            }),
                    )
                    .children(plan.iter().map(|s| self.step_row(s).opacity(0.75)))
            }))
        })
    }

    // ---- a channel's artefacts --------------------------------------------------------------

    fn channel_artefacts(&self, channel: &str, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let to = channel.to_string();
        let accent = t.accent;
        self.artefacts_page(Some(channel), cx).child(
            div()
                .id("drop-here")
                .mt(zpx(12.))
                .px(zpx(12.))
                .py(zpx(14.))
                .rounded(zpx(10.))
                .border_1()
                .border_dashed()
                .border_color(mix(t.border, t.muted, 0.25))
                .text_center()
                .text_size(fs(12.5))
                .text_color(t.muted)
                .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.border_color(accent))
                .on_drop(
                    cx.listener(move |this, paths: &gpui::ExternalPaths, _, cx| {
                        this.add_paths(to.clone(), paths.paths().to_vec());
                        cx.notify();
                    }),
                )
                .child("Drop files here to add them"),
        )
    }

    // ---- context ----------------------------------------------------------------------------

    fn context_page(&self, channel: &str, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let p = context::page(&self.ws, channel, self.now(), &self.zone);
        let (fresh, save) = (channel.to_string(), channel.to_string());
        let nothing = p.pinned.is_empty() && p.talk.is_empty();
        let part_of =
            |title: &'static str, n: usize| {
                part(false).child(div().flex().gap(zpx(5.)).child(heading(t, title)).when(
                    n > 0,
                    |d| {
                        d.child(
                            div()
                                .text_size(fs(12.5))
                                .text_color(t.faint)
                                .child(n.to_string()),
                        )
                    },
                ))
            };
        let instructions = channel.to_string();
        let mut page = div()
            .flex()
            .flex_col()
            .child(
                div()
                    .text_size(fs(13.))
                    .line_height(gpui::relative(1.5))
                    .text_color(t.muted)
                    .child(p.about.clone()),
            )
            .child(
                div()
                    .mt(zpx(10.))
                    .flex()
                    .gap(zpx(7.))
                    .child(
                        self.button(
                            "start-fresh",
                            "Start fresh",
                            Look::Main,
                            None,
                            cx,
                            move |this, _, _| {
                                this.ask_host(ClientMessage::StartFresh {
                                    channel_id: fresh.clone(),
                                })
                            },
                        )
                        .when(p.talk.is_empty(), |d| d.opacity(0.5)),
                    )
                    .child(
                        self.button(
                            "save-checkpoint",
                            "Save a checkpoint",
                            Look::Plain,
                            None,
                            cx,
                            move |this, _, _| {
                                this.ask_host(ClientMessage::SaveCheckpoint {
                                    channel_id: save.clone(),
                                    name: String::new(),
                                })
                            },
                        )
                        .when(nothing, |d| d.opacity(0.5)),
                    ),
            )
            .child(part_of("Always", 0).child(list(
                t,
                vec![
                        div()
                            .id("instructions")
                            .w_full()
                            .px(zpx(12.))
                            .py(zpx(8.))
                            .flex()
                            .items_center()
                            .gap(zpx(9.))
                            .text_size(fs(13.5))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .child(icon("gear.svg", 17., t.faint))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(strong("Instructions"))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(fs(12.5))
                                            .text_color(t.muted)
                                            .child("What the agent is told every time"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(fs(12.5))
                                    .text_color(t.accent)
                                    .child("Edit"),
                            )
                            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                crate::settings::open_channel(cx, instructions.clone());
                            }))
                            .into_any_element(),
                    ],
            )));
        let pins = p.pinned.len();
        page = page.child(part_of("Pinned", pins).child(if p.pinned.is_empty() {
            quiet(t, p.pin_hint.clone()).py(zpx(2.))
        } else {
            let rows = p
                .pinned
                .iter()
                .map(|r| self.context_row(channel, r, cx))
                .collect();
            list(t, rows)
        }));
        if !p.talk.is_empty() {
            let rows = p
                .talk
                .iter()
                .map(|r| self.context_row(channel, r, cx))
                .collect();
            page = page.child(part_of("This conversation", p.talk.len()).child(list(t, rows)));
        }
        if !p.checkpoints.is_empty() {
            let rows = p
                .checkpoints
                .iter()
                .map(|c| {
                    let node = Node::Checkpoint {
                        channel: channel.to_string(),
                        id: c.id.clone(),
                    };
                    let (ch, id) = (channel.to_string(), c.id.clone());
                    let el = div()
                        .id(SharedString::from(format!("checkpoint-{}", c.id)))
                        .w_full()
                        .pl(zpx(12.))
                        .pr(zpx(8.))
                        .py(zpx(7.))
                        .flex()
                        .items_center()
                        .gap(zpx(9.))
                        .text_size(fs(13.5))
                        .child(icon("context.svg", 17., t.faint))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(strong(c.name.clone()))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(fs(12.5))
                                        .text_color(t.muted)
                                        .child(c.detail.clone()),
                                ),
                        )
                        .child(self.button(
                            SharedString::from(format!("back-to-{}", c.id)),
                            "Go back",
                            Look::Plain,
                            None,
                            cx,
                            move |this, _, _| {
                                this.ask_host(ClientMessage::GoBack {
                                    channel_id: ch.clone(),
                                    checkpoint_id: id.clone(),
                                })
                            },
                        ))
                        .child(self.more_button(
                            SharedString::from(format!("checkpoint-more-{}", c.id)),
                            node.clone(),
                            cx,
                        ));
                    self.with_menu(el, node, cx).into_any_element()
                })
                .collect();
            page = page.child(part_of("Checkpoints", p.checkpoints.len()).child(list(t, rows)));
        }
        page
    }

    fn context_row(&self, channel: &str, r: &ContextRow, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let id = |w: &str| SharedString::from(format!("{w}-{}", r.id));
        let node = match r.kind {
            ContextKind::Task => Node::Task(r.id.clone()),
            ContextKind::Artefact => Node::Artefact(r.id.clone()),
            ContextKind::Talk => Node::Talk {
                channel: channel.to_string(),
                id: r.id.clone(),
            },
        };
        let (kind, thing) = (r.kind, r.id.clone());
        let (channel_id, forget_kind, forget) = (channel.to_string(), r.kind, r.id.clone());
        let mark = match (r.mark, r.tag.is_empty()) {
            (Some(m), _) => state_mark(t, m, self.emoji_on(cx), 14.),
            (None, false) => tag(
                t,
                &r.tag,
                FileKind::of(&format!("x.{}", r.tag.to_lowercase())),
                false,
            )
            .into_any_element(),
            (None, true) => icon("chat.svg", 17., t.faint).into_any_element(),
        };
        div()
            .id(id("context"))
            .w_full()
            .pl(zpx(12.))
            .pr(zpx(8.))
            .py(zpx(7.))
            .flex()
            .items_center()
            .gap(zpx(9.))
            .text_size(fs(13.5))
            .when(r.opens, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, window, cx| match kind {
                            ContextKind::Task => this.open_task(thing.clone(), false, cx),
                            ContextKind::Artefact => this.open_artefact(thing.clone(), window, cx),
                            ContextKind::Talk => {}
                        }),
                    )
            })
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(strong(r.title.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_size(fs(12.5))
                            .text_color(t.muted)
                            .child(r.detail.clone()),
                    ),
            )
            .child(self.pin_button(id("context-pin"), node, r.pinned, cx))
            .child(Self::tip(
                div()
                    .id(id("forget"))
                    .size(zpx(26.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(zpx(7.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(icon("close.svg", 15., t.faint))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.ask_host(ClientMessage::Remember {
                            channel_id: channel_id.clone(),
                            kind: forget_kind,
                            id: forget.clone(),
                            on: false,
                        });
                        cx.notify();
                    })),
                "Remove from context",
            ))
            .into_any_element()
    }

    // ---- an artefact ------------------------------------------------------------------------

    /// The bar: Back, its kind, name and version, where it is from, then its tools.
    fn artefact_view(&self, pane: Div, v: &Viewer, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let found = match &v.what {
            Full::Artefact(id) => self.ws.artefact(id),
            Full::File { .. } => None,
        };
        let (doc_ready, picture, outline) = {
            let d = v.view.read(cx);
            (
                matches!(d.doc.state, DocState::Ready { .. }),
                matches!(d.doc.state, DocState::Picture { .. }),
                d.outline,
            )
        };
        let node = found.map(|a| Node::Artefact(a.id.clone()));
        let name = hoomate_core::document::file_name(&v.path);
        let row = found.map(|a| artefacts::row(&self.ws, a, self.now(), false));
        let kind = FileKind::of(&v.path);
        let name_el = match &node {
            Some(n) if self.renames_in_pane(n) => {
                self.rename_box(14.).w(zpx(260.)).into_any_element()
            }
            Some(n) => {
                let n = n.clone();
                let el = div()
                    .id("artefact-name")
                    .min_w_0()
                    .truncate()
                    .text_size(fs(14.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name)
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        if e.click_count() == 2 {
                            this.start_rename(n.clone(), window, cx);
                        }
                    }));
                Self::tip(el, "Double click to rename").into_any_element()
            }
            None => strong(name).into_any_element(),
        };
        // Where it is from: its task while that is there, else its channel.
        let source = found.and_then(|a| {
            let task = a
                .task_id
                .as_deref()
                .and_then(|t| self.ws.task(t))
                .filter(|t| self.ws.is_live(&t.channel_id));
            match task {
                Some(task) => {
                    let id = task.id.clone();
                    Some(self.link(
                        "artefact-source",
                        task.title.clone(),
                        cx,
                        move |this, _, cx| this.open_task(id.clone(), false, cx),
                    ))
                }
                None => {
                    let c = self
                        .ws
                        .channel(&a.channel_id)
                        .filter(|c| self.ws.is_live(&c.id))?;
                    let id = c.id.clone();
                    Some(
                        self.link("artefact-source", channel_name(c), cx, move |this, _, _| {
                            this.show_channel(id.clone())
                        }),
                    )
                }
            }
        });
        let picture_button = |id: &'static str, label: String, tip: &'static str, step: Zoom| {
            let view = v.view.clone();
            let el = div()
                .id(id)
                .h(zpx(28.))
                .min_w(zpx(28.))
                .px(zpx(6.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(zpx(6.))
                .text_size(fs(12.5))
                .text_color(t.muted)
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .child(label)
                .on_click(move |_, _, cx| view.update(cx, |v, cx| v.zoom(step, cx)));
            Self::tip(el, tip)
        };
        let outline_view = v.view.clone();
        let id = match &v.what {
            Full::Artefact(id) => Some(id.clone()),
            Full::File { .. } => None,
        };
        let band = self
            .band("artefact-band", Pane::Side)
            .children(self.sidebar_button(Pane::Side, cx))
            .child(
                self.up_chip(
                    "artefact-back",
                    "Back".into(),
                    "Back  Esc".into(),
                    cx,
                    |this, window, cx| this.close_pane(window, cx),
                )
                .flex_none()
                .text_color(t.accent),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(zpx(6.))
                    .flex()
                    .items_center()
                    .gap(zpx(8.))
                    .child(match &row {
                        Some(r) => tag_of(t, r, false),
                        None => tag(t, &artefacts::tag(&v.path), kind, false),
                    })
                    .child(name_el)
                    .when_some(row.as_ref(), |d, r| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(fs(12.))
                                .text_color(t.faint)
                                .child(r.detail.clone()),
                        )
                    })
                    .children(source.map(|s| {
                        s.flex_shrink_1()
                            .min_w_0()
                            .max_w(zpx(260.))
                            .truncate()
                            .ml(zpx(6.))
                    })),
            )
            .map(|d| {
                if picture {
                    d.child(picture_button(
                        "picture-out",
                        "−".into(),
                        "Smaller",
                        Zoom::Out,
                    ))
                    .child(picture_button(
                        "picture-fit",
                        "Fit".to_string(),
                        "Fit",
                        Zoom::Fit,
                    ))
                    .child(picture_button(
                        "picture-in",
                        "+".into(),
                        "Larger",
                        Zoom::In,
                    ))
                } else {
                    d.children(self.zoom_pill(cx))
                }
            })
            .when(doc_ready && is_markdown(&v.path), |d| {
                d.child(
                    chrome::icon_button("outline", "c-outline.svg", outline, "Outline", t)
                        .on_click(move |_, _, cx| {
                            outline_view.update(cx, |v, cx| v.toggle_outline(cx));
                        }),
                )
            })
            .when_some(id.clone(), |d, id| {
                let share = id.clone();
                d.child(
                    chrome::icon_button("artefact-save", "save.svg", false, "Save a copy", t)
                        .on_click(cx.listener(move |this, _, _, cx| this.save_copy(&id, cx))),
                )
                .when(cfg!(target_os = "macos"), |d| {
                    d.child(
                        chrome::icon_button("artefact-share", "share.svg", false, "Share", t)
                            .on_click(cx.listener(move |this, _, _, cx| this.share(&share, cx))),
                    )
                })
            })
            .when_some(node, |d, n| d.child(self.options_button(n, cx)))
            .child(self.alone_button(Alone::Side, cx));
        pane.child(band)
            .child(v.view.clone())
            .when_some(id, |d, id| {
                d.children(self.artefact_talk(&id, cx))
                    .child(self.side_box_view(true, cx))
            })
    }
}

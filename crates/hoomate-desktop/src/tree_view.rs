//! The sidebar: Ask or find and Hide at the top, the five places, the channels with their tasks,
//! then what runs now and the laptop. Exactly one row is marked: what is open. The rows come
//! from `hoomate_core::sidebar`.

use gpui::{
    ClickEvent, Context, FontWeight, IntoElement, MouseButton, SharedString, Stateful, div,
    prelude::*,
};
use hoomate_core::board;
use hoomate_core::health;
use hoomate_core::places::{PLACES, PlaceId};
use hoomate_core::reorganise::Node;
use hoomate_core::sidebar::{self, NodeId, Open, Row, RowKind};
use hoomate_core::words::workstation_detail;

use super::parts::{amber, dot, emoji, fs, icon, ring, state_mark};
use super::{Full, Hoomate, Pane, Side, View, key, place_icon};
use crate::chrome;
use crate::device::{DeviceSettings, zpx};

impl Hoomate {
    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        // The task on screen, itself or through its artefact.
        let task = match (&self.viewer, &self.side) {
            (Some(v), _) => match &v.what {
                Full::Artefact(a) => self.ws.artefact(a).and_then(|a| a.task_id.clone()),
                Full::File { .. } => None,
            },
            (None, Some(Side::Task(t))) => Some(t.clone()),
            _ => None,
        };
        let channel = match &self.view {
            View::Channel(c) => Some(c.as_str()),
            View::Place(_) => None,
        };
        // On a place the place is marked, whatever stands beside it.
        let marked =
            channel.and_then(|c| sidebar::marked(&self.ws, &self.tree, Some(c), task.as_deref()));
        let rows = sidebar::rows(&self.ws, &self.tree);
        let mut tree: Vec<gpui::AnyElement> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            tree.push(self.tree_row(i, row, marked.as_ref() == Some(&row.id), cx));
            if let NodeId::Group(g) = &row.id
                && row.fold != Some(true)
                && self.ws.shown_channels_in(g).next().is_none()
            {
                tree.push(
                    div()
                        .pl(zpx(26.))
                        .py(zpx(4.))
                        .text_size(fs(12.))
                        .text_color(t.muted)
                        .child("No channels yet")
                        .into_any_element(),
                );
            }
        }
        let places = PLACES.map(|p| self.place_row(p, cx).into_any_element());
        div()
            .id("sidebar")
            .w(gpui::px(self.sidebar_w))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(t.panel)
            .border_r_1()
            .border_color(t.border)
            .text_size(fs(13.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)),
            )
            .child(
                self.band("sidebar-band", Pane::Sidebar)
                    .border_color(gpui::transparent_black())
                    .child(div().flex_1())
                    .child(
                        chrome::icon_button(
                            "ask-open",
                            "find.svg",
                            false,
                            format!("Ask or find  {}", key("⌘K")),
                            t,
                        )
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.ask_open(window, cx)
                            }),
                        ),
                    )
                    .child(
                        chrome::icon_button(
                            "hide-sidebar",
                            "sidebar-left.svg",
                            false,
                            format!("Hide the sidebar  {}", key("⌘\\")),
                            t,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.show_sidebar = false;
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px(zpx(8.))
                    .pt(zpx(2.))
                    .pb(zpx(6.))
                    .flex()
                    .flex_col()
                    .children(places),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .id("tree")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.tree_scroll)
                            .child(
                                div()
                                    .mx(zpx(8.))
                                    .pt(zpx(7.))
                                    .pb(zpx(12.))
                                    .border_t_1()
                                    .border_color(t.border)
                                    .flex()
                                    .flex_col()
                                    .children(tree),
                            ),
                    )
                    .child(chrome::scroll_thumb(
                        "tree-thumb",
                        self.tree_scroll.clone(),
                        t,
                    )),
            )
            .when(board::now_says_something(&self.ws) || self.now_open, |d| {
                d.child(self.now_bar(cx))
            })
            .child(self.laptop_row(cx))
    }

    /// A row's box: its height, its mark and its hover.
    fn row(
        &self,
        id: impl Into<gpui::ElementId>,
        on: bool,
        cx: &Context<Self>,
    ) -> Stateful<gpui::Div> {
        let t = self.theme;
        div()
            .id(id.into())
            .relative()
            .w_full()
            .h(cx.global::<DeviceSettings>().row_height())
            .pl(zpx(8.))
            .pr(zpx(6.))
            .flex()
            .flex_none()
            .items_center()
            .gap(zpx(7.))
            .rounded(zpx(7.))
            .text_color(t.text)
            .cursor_pointer()
            .when(on, |d| d.bg(t.selection).font_weight(FontWeight::SEMIBOLD))
            .when(!on, |d| d.hover(|s| s.bg(t.hover)))
    }

    fn place_row(&self, p: PlaceId, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let on = match &self.view {
            View::Place(open) => *open == p,
            View::Channel(c) => p == PlaceId::Chat && self.ws.is_chat(c),
        };
        let waits = self.ws.needs_you();
        let hover = SharedString::from(format!("place-{}", p.key()));
        let el = self
            .row(SharedString::from(format!("go-{}", p.key())), on, cx)
            .group(hover.clone())
            .gap(zpx(9.))
            .when(!on, |d| d.font_weight(FontWeight::MEDIUM))
            .child(icon(
                place_icon(p),
                17.,
                if on { t.accent } else { t.muted },
            ))
            .child(div().flex_1().min_w_0().truncate().child(p.name()))
            .when(p == PlaceId::Home && waits > 0, |d| {
                d.child(amber(t, waits))
            })
            .when(
                p == PlaceId::Artefacts && board::has_fresh_artefacts(&self.ws),
                |d| d.child(dot(t.new)),
            )
            .when(p == PlaceId::Channels, |d| {
                d.child(
                    div()
                        .id("new-in-channels")
                        .size(zpx(22.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(zpx(5.))
                        .opacity(0.)
                        .group_hover(hover, |s| s.opacity(1.))
                        .hover(|s| s.bg(t.border))
                        .child(icon("plus.svg", 14., t.muted))
                        .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_new_menu(e.position(), cx);
                        })),
                )
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.show_place(p);
                cx.notify();
            }));
        // No tip: it would say the name again, over the next row.
        el
    }

    fn tree_row(&self, i: usize, row: &Row, on: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = self.theme;
        let group = row.kind == RowKind::Group;
        let small = matches!(row.kind, RowKind::Task(_) | RowKind::Finished { .. });
        let id = row.id.clone();
        let fold_id = row.id.clone();
        let hover = SharedString::from(format!("tree-{i}"));
        let node = Node::from_sidebar(&row.id);
        let renaming = node.as_ref().is_some_and(|n| self.renames_in_tree(n));
        let fold = div()
            .id(("fold", i))
            .size(zpx(16.))
            .ml(zpx(-4.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .when_some(row.fold, |d, folded| {
                d.child(icon(
                    if folded {
                        "chevron-right.svg"
                    } else {
                        "chevron.svg"
                    },
                    11.,
                    t.faint,
                ))
                // A group folds with a click anywhere on it.
                .when(!group, |d| {
                    d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        sidebar::toggle_fold(&mut this.tree, &fold_id);
                        cx.notify();
                    }))
                })
            });
        let name = if renaming {
            self.rename_box(12.5)
        } else {
            div().flex_1().min_w_0().truncate().child(row.label.clone())
        };
        let el = self
            .row(("tree-row", i), on, cx)
            .group(hover.clone())
            .when(group, |d| {
                d.mt(zpx(9.))
                    .text_size(fs(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.muted)
            })
            .when(small, |d| d.ml(zpx(22.)).w_auto().text_size(fs(12.5)))
            .map(|d| match row.kind {
                RowKind::Group | RowKind::Channel => d.child(fold).child(emoji(&row.emoji, 13.)),
                RowKind::Task(m) => d
                    .child(state_mark(t, m, self.emoji_on(cx), 11.5))
                    .when(m == board::StateMark::Finished, |d| d.opacity(0.7)),
                RowKind::Finished { .. } => d.pl(zpx(30.)).text_color(t.faint),
            })
            .child(name)
            .when_some(node.clone(), |d, node| {
                d.child(
                    div()
                        .id(("tree-more", i))
                        .size(zpx(20.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(zpx(5.))
                        .opacity(0.)
                        .group_hover(hover, |s| s.opacity(1.))
                        .hover(|s| s.bg(t.border))
                        .child(icon("more.svg", 15., t.muted))
                        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_menu(node.clone(), e.position(), cx);
                        })),
                )
            })
            .when(row.waits > 0 && (!group || row.fold == Some(true)), |d| {
                d.child(amber(t, row.waits))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                match sidebar::activate(&this.ws, &mut this.tree, &id) {
                    Open::Channel(c) => {
                        // The channel itself: its open task closes.
                        if this.view == View::Channel(c.clone()) {
                            this.side = None;
                        }
                        this.show_channel(c);
                    }
                    Open::Task { task, .. } => this.open_task(task, true, cx),
                    Open::Nothing => {}
                }
                cx.notify();
            }));
        match node {
            Some(node) => {
                let label = format!("{} {}", row.emoji, row.label);
                let el = self.with_menu(el, node.clone(), cx);
                self.draggable(el, node, label.trim(), cx)
                    .into_any_element()
            }
            None => el.into_any_element(),
        }
    }

    /// The round number of running agents, with how far they are together.
    pub(super) fn now_ring(&self, size: f32) -> impl IntoElement {
        let t = self.theme;
        let n = board::running(&self.ws);
        div()
            .relative()
            .size(zpx(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(div().absolute().top_0().left_0().child(ring(
                t,
                size,
                size / 11.,
                board::overall(&self.ws).part(),
                (n > 0).then_some(if board::is_moving(&self.ws, self.now()) {
                    t.accent
                } else {
                    t.muted
                }),
            )))
            // Nothing works: no "0" that asks what it counts.
            .child(if n > 0 {
                div()
                    .text_size(fs(12.))
                    .font_weight(FontWeight::BOLD)
                    .child(n.to_string())
                    .into_any_element()
            } else {
                icon("clock-l.svg", size * 0.45, t.muted).into_any_element()
            })
    }

    /// Now, at the foot of the sidebar: what runs and what runs next.
    fn now_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let (first, second) = board::now_button(&self.ws, self.now(), &self.zone);
        div()
            .id("now")
            .mx(zpx(8.))
            .mb(zpx(6.))
            .px(zpx(10.))
            .py(zpx(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(zpx(10.))
            .rounded(zpx(12.))
            .border_1()
            .border_color(if self.now_open {
                t.accent.opacity(0.5)
            } else {
                t.border
            })
            .bg(t.card)
            .cursor_pointer()
            .hover(|s| s.border_color(t.accent.opacity(0.5)))
            .child(self.now_ring(32.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(fs(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(first),
                    )
                    .when(!second.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(fs(12.))
                                .text_color(t.muted)
                                .child(second),
                        )
                    }),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.toggle_now();
                cx.notify();
            }))
    }

    /// The laptop and whether it answers. A click opens its settings.
    fn laptop_row(&self, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let (name, detail) = self
            .ws
            .workstation
            .as_ref()
            .map(|w| (w.name.clone(), workstation_detail(w)))
            .unwrap_or_else(|| ("hoomate".into(), String::new()));
        let off = self.offline();
        let trouble = health::hoocode_trouble(&self.ws).is_some();
        let el = div()
            .id("laptop")
            .flex_1()
            .min_w_0()
            .px(zpx(6.))
            .py(zpx(4.))
            .flex()
            .items_center()
            .gap(zpx(9.))
            .rounded(zpx(7.))
            .text_size(fs(12.))
            .text_color(t.muted)
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(dot(if off {
                t.faint
            } else if trouble {
                t.amber
            } else {
                t.green
            }))
            .child(div().min_w_0().truncate().child(if off {
                format!("{name}, offline")
            } else {
                name
            }))
            .on_click(|_, _, cx| crate::settings::open_section(cx, "workstation"));
        div()
            .flex_none()
            .px(zpx(8.))
            .py(zpx(5.))
            .flex()
            .border_t_1()
            .border_color(t.border)
            .child(if detail.is_empty() {
                el
            } else {
                Self::tip(el, format!("{}. {detail}", self.status.line()))
            })
    }
}

//! The sidebar: the workstation, Search, then the emoji tree (🏠 Home, 🙋 Needs you, groups,
//! channels one step in, open tasks one more step in) with thin guide lines, and a footer with
//! ⚙️ Settings and the connection dot. Its rows come from `hoomate_core::sidebar`.

use gpui::{ClickEvent, Context, FontWeight, Hsla, IntoElement, div, prelude::*, px, svg};
use hoomate_client::Status;
use hoomate_core::reorganise::Node;
use hoomate_core::sidebar::{self, Badge, NodeId, Row, RowKind};
use hoomate_protocol::TaskState;

use super::{Hoomate, OpenPalette, Pane, PaneEdge, View};
use crate::chrome::{self, BAND, Tip};
use crate::device::DeviceSettings;
use crate::settings::OpenSettings;
use crate::theme::Theme;

/// The step each level of the tree goes in. A row's height is in Settings › Appearance.
const INDENT: f32 = 16.;

/// A task's state as a dot, for when Settings › Appearance › Use emoji for states is off.
fn state_dot(t: Theme, s: TaskState) -> gpui::Div {
    let d = div().size(px(8.)).rounded_full().flex_none();
    match s {
        TaskState::Working => d.bg(t.accent),
        TaskState::NeedsYou => d.bg(t.amber),
        TaskState::Stopped => d.bg(t.red),
        TaskState::Done => d.border_1().border_color(t.green),
    }
}

fn count(t: Theme, n: usize, amber: bool) -> gpui::Div {
    let d = div()
        .px(px(6.))
        .rounded_full()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .flex_none()
        .child(n.to_string());
    if amber {
        d.bg(t.amber_soft).text_color(t.amber)
    } else {
        d.text_color(t.muted)
    }
}

fn dot(color: Hsla) -> gpui::Div {
    div().size(px(8.)).rounded_full().flex_none().bg(color)
}

impl Hoomate {
    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let (host, detail) = self
            .ws
            .workstation
            .as_ref()
            .map(|w| (w.name.clone(), hoomate_core::summary::workstation_detail(w)))
            .unwrap_or_else(|| ("hoomate".into(), String::new()));
        let (status_color, status_text) = match &self.status {
            Status::Connected { .. } => (t.green, "Connected".to_string()),
            Status::Connecting => (t.muted, "Connecting…".to_string()),
            Status::Offline { reason } => (t.muted, format!("Offline: {reason}")),
            Status::Refused { reason } => (t.red, reason.clone()),
        };
        let mut list: Vec<gpui::AnyElement> = Vec::new();
        for (i, row) in sidebar::rows(&self.ws, &self.side).into_iter().enumerate() {
            // An empty group's line goes in with its row: one child per row keeps the tree's
            // scrolling to the selected row right.
            match self.empty_group_hint(&row) {
                Some(hint) => list.push(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .child(self.render_row(i, row, cx))
                        .child(hint)
                        .into_any_element(),
                ),
                None => list.push(self.render_row(i, row, cx).into_any_element()),
            }
        }
        if self.ws.workstation.is_some() && self.ws.channels.len() <= 1 {
            list.push(
                div()
                    .px(px(8.))
                    .pt(px(12.))
                    .text_xs()
                    .text_color(t.muted)
                    .child("Add a channel with ＋ below.")
                    .into_any_element(),
            );
        }
        let key = |mac: &'static str, other: &'static str| {
            if cfg!(target_os = "macos") {
                mac
            } else {
                other
            }
        };
        let tree = self.keyboard_home(
            div()
                .id("tree")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.tree_scroll)
                .flex()
                .flex_col()
                .px(px(8.))
                .pb(px(12.)),
            cx,
        );
        div()
            .w(px(self.sidebar_w))
            .flex_none()
            .relative()
            .child(self.pane_handle(PaneEdge::Sidebar, cx))
            .h_full()
            .flex()
            .flex_col()
            .bg(t.panel)
            .border_r_1()
            .border_color(t.border)
            // The band: the window's handle, the lights' room on macOS, the sidebar toggle.
            .child(
                div()
                    .id("sidebar-band")
                    .h(px(BAND))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .pl(self.band_left(Pane::Sidebar, 16.))
                    .pr(self.band_right(Pane::Sidebar, 8.))
                    .map(chrome::drag_window)
                    .child(self.sidebar_toggle(cx)),
            )
            // The workstation. One for now: the chevron opens its page in Settings.
            .child(
                div()
                    .id("workstation")
                    .mx(px(8.))
                    .px(px(8.))
                    .h(px(42.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        crate::settings::open_section(cx, "workstation");
                    }))
                    .child(div().text_base().child("🖥️"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text)
                                    .truncate()
                                    .child(host),
                            )
                            .when(!detail.is_empty(), |d| {
                                d.child(
                                    div().text_xs().text_color(t.muted).truncate().child(detail),
                                )
                            }),
                    )
                    .child(
                        svg()
                            .path("chevron-down.svg")
                            .size(px(14.))
                            .flex_none()
                            .text_color(t.muted),
                    ),
            )
            .child(
                div()
                    .id("search")
                    .mx(px(8.))
                    .mb(px(8.))
                    .px(px(8.))
                    .h(px(30.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.bg)
                    .text_sm()
                    .text_color(t.muted)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(
                        svg()
                            .path("search.svg")
                            .size(px(14.))
                            .flex_none()
                            .text_color(t.muted),
                    )
                    .child(div().flex_1().child("Search"))
                    .child(
                        div()
                            .px(px(5.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(t.border)
                            .text_xs()
                            .child(key("⌘K", "Ctrl K")),
                    )
                    .on_click(cx.listener(|_, _: &ClickEvent, window, cx| {
                        window.dispatch_action(Box::new(OpenPalette), cx);
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(tree.children(list))
                    .child(chrome::scroll_thumb(
                        "tree-thumb",
                        self.tree_scroll.clone(),
                        t,
                    )),
            )
            .children(self.organise_notice(cx))
            // The footer: Settings, ＋ for a new channel or group, and how the connection stands.
            .child(
                div()
                    .px(px(16.))
                    .h(px(40.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .id("settings")
                            .flex_1()
                            .flex()
                            .gap(px(8.))
                            .text_sm()
                            .text_color(t.muted)
                            .cursor_pointer()
                            .hover(|s| s.text_color(t.text))
                            .child("⚙️")
                            .child("Settings")
                            .on_click(|_: &ClickEvent, window, cx| {
                                window.dispatch_action(Box::new(OpenSettings), cx);
                            }),
                    )
                    .child(self.plus_button(cx))
                    .child(
                        div()
                            .id("status")
                            .tooltip(move |_, cx| {
                                let s = status_text.clone();
                                cx.new(|_| Tip(s)).into()
                            })
                            .child(dot(status_color)),
                    ),
            )
    }

    fn render_row(&self, i: usize, row: Row, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        // The row of what the middle and right panes show is filled.
        let open = match &row.id {
            NodeId::Home => self.view == View::Home && self.task.is_none(),
            NodeId::NeedsYou => self.view == View::NeedsYou && self.task.is_none(),
            NodeId::Channel(c) => self.view == View::Channel(c.clone()) && self.task.is_none(),
            NodeId::Task(id) => self.task.as_ref() == Some(id),
            _ => false,
        };
        let fold_id = row.id.clone();
        let caret = div()
            .id(("fold", i))
            .w(px(12.))
            .flex_none()
            .flex()
            .items_center()
            .when_some(row.fold, |d, folded| {
                d.child(
                    svg()
                        .path(if folded {
                            "chevron-right.svg"
                        } else {
                            "chevron-down.svg"
                        })
                        .size(px(11.))
                        .text_color(t.muted),
                )
            })
            .when(row.fold.is_some(), |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if !this.side.folded.remove(&fold_id) {
                            this.side.folded.insert(fold_id.clone());
                        }
                        cx.notify();
                    }))
            });
        let (color, weight) = match row.kind {
            RowKind::Home | RowKind::NeedsYou => (t.text, FontWeight::MEDIUM),
            RowKind::Group => (t.muted, FontWeight::SEMIBOLD),
            RowKind::Channel => (t.text, FontWeight::NORMAL),
            RowKind::Task { closed: true, .. } | RowKind::Closed { .. } => {
                (t.muted, FontWeight::NORMAL)
            }
            RowKind::Task { .. } => (t.text, FontWeight::NORMAL),
        };
        let dim = matches!(row.kind, RowKind::Task { closed: true, .. });
        // The guide lines: one thin line for each level the row sits in.
        let guides = (0..row.depth).map(|level| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(8. + 6. + INDENT * level as f32))
                .w(px(1.))
                .bg(t.border)
        });
        let device = cx.global::<DeviceSettings>();
        let (emoji_states, row_height) = (device.emoji_states, device.row_height());
        let r = row.clone();
        let label = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_sm()
            .font_weight(weight)
            .text_color(color)
            .when(matches!(row.kind, RowKind::Closed { .. }), |d| d.text_xs())
            .child(row.label.clone());
        let label = self.organise_label(&row, label);
        let el = div()
            .id(("row", i))
            .relative()
            .h(row_height)
            .flex_none()
            .pl(px(4. + INDENT * row.depth as f32))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .cursor_pointer()
            .when(open, |d| d.bg(t.selection))
            .when(!open && row.selected, |d| d.bg(t.hover))
            .when(!open, |d| d.hover(|s| s.bg(t.hover)))
            .when(row.selected, |d| {
                d.border_1().border_color(t.accent.opacity(0.4))
            })
            .children(guides)
            .child(caret)
            .map(|d| match row.kind {
                RowKind::Task { state, .. } if !emoji_states => {
                    d.child(state_dot(t, state).when(dim, |d| d.opacity(0.5)))
                }
                _ if row.emoji.is_empty() => d,
                _ => d.child(
                    div()
                        .flex_none()
                        .text_sm()
                        .when(dim, |d| d.opacity(0.5))
                        .child(row.emoji.clone()),
                ),
            })
            .child(label)
            .map(|d| match row.badge {
                Badge::Amber(n) => d.child(count(t, n, true)),
                Badge::Grey(n) => d.child(count(t, n, false)),
                Badge::None => d,
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // A click while renaming this row stays in the field.
                if Node::from_sidebar(&r.id).is_some_and(|n| this.org_renaming(&n)) {
                    return;
                }
                let open = sidebar::activate(&this.ws, &mut this.side, &r);
                window.focus(&this.focus, cx);
                this.opened(open, cx);
            }));
        self.organise_row(i, &row, el, cx)
    }
}

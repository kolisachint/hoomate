//! Reorganising the sidebar (v2 spec, section 7): the row menu (right-click, or the ⋯ that shows
//! on hover), Rename in place (Enter saves, Esc cancels), the emoji picker, drag to reorder or
//! to drop a channel on another group, and the New channel and New group sheets (＋ at the
//! bottom of the sidebar, ＋ on a group, ⌘⇧N or Ctrl+Shift+N).
//!
//! The rules and the requests come from `hoomate_core::reorganise`, which the iPhone app uses
//! too: this file only draws them. What the host refuses shows as a line above the footer.

use crate::device::zpx;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    ClickEvent, ClipboardItem, Context, Entity, Focusable, FontWeight, IntoElement, MouseButton,
    MouseDownEvent, Pixels, Point, Render, SharedString, Stateful, Window, div, prelude::*,
};
use hoomate_core::Workspace;
use hoomate_core::reorganise::{self as rules, Action, MenuItem, Node};
use hoomate_core::sidebar::{NodeId, Row, RowKind};
use hoomate_protocol::ClientMessage;

use super::Hoomate;
use crate::field::{Field, FieldEvent};
use crate::theme::Theme;

gpui::actions!(organise, [NewChannel, NewGroup]);

/// How long after a sidebar request a refusal from the host is shown as its answer.
const ANSWER_WINDOW: Duration = Duration::from_secs(10);
const LINE: f32 = 28.;
const MENU_WIDTH: f32 = 240.;

/// A row being dragged.
#[derive(Clone, Debug)]
pub(super) struct Dragged {
    node: Node,
    label: SharedString,
}

/// What follows the pointer while a row is dragged.
struct Ghost {
    label: SharedString,
    theme: Theme,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div()
            .px(zpx(10.))
            .h(zpx(26.))
            .flex()
            .items_center()
            .rounded(zpx(6.))
            .border_1()
            .border_color(t.accent)
            .bg(t.surface)
            .shadow_lg()
            .text_sm()
            .text_color(t.text)
            .child(self.label.clone())
    }
}

/// An open menu: a row's, or the ＋ menu at the bottom of the sidebar.
struct Menu {
    node: Option<Node>,
    at: Point<Pixels>,
    caption: String,
    lines: Vec<MenuItem>,
}

/// A box over the window.
enum Modal {
    /// The emoji picker for a group or a channel.
    Emoji(Node),
    /// The New channel (`channel`) or New group sheet.
    New {
        channel: bool,
        group: Option<String>,
        emoji: String,
        /// The group list of the channel sheet is open.
        groups_open: bool,
    },
}

pub(super) struct Organise {
    menu: Option<Menu>,
    renaming: Option<Node>,
    modal: Option<Modal>,
    /// What the host refused, shown above the footer until dismissed.
    notice: Option<String>,
    sent_at: Option<Instant>,
    /// Groups and channels alone, for the rows' drop rules.
    shape: Rc<Workspace>,
    rename: Entity<Field>,
    name: Entity<Field>,
    /// New channel's optional description.
    description: Entity<Field>,
    emoji: Entity<Field>,
}

impl Organise {
    pub(super) fn new(theme: Theme, window: &mut Window, cx: &mut Context<Hoomate>) -> Self {
        let field = |cx: &mut Context<Hoomate>, ph: &'static str| {
            cx.new(|cx| Field::new("", theme, cx).scrolling().placeholder(ph))
        };
        let rename = field(cx, "Name");
        let name = field(cx, "Name");
        let description = field(cx, "e.g. Beds, seeds and the watering plan");
        let emoji = field(cx, "Or type any emoji");
        cx.subscribe_in(
            &rename,
            window,
            |this, _, e: &FieldEvent, window, cx| match e {
                FieldEvent::Done => this.rename_done(window, cx),
                FieldEvent::Cancel => this.organise_close(window, cx),
                FieldEvent::Changed => {}
            },
        )
        .detach();
        cx.subscribe_in(
            &name,
            window,
            |this, _, e: &FieldEvent, window, cx| match e {
                FieldEvent::Done => this.create(window, cx),
                FieldEvent::Cancel => this.organise_close(window, cx),
                FieldEvent::Changed => {}
            },
        )
        .detach();
        cx.subscribe_in(
            &description,
            window,
            |this, _, e: &FieldEvent, window, cx| match e {
                FieldEvent::Done => this.create(window, cx),
                FieldEvent::Cancel => this.organise_close(window, cx),
                FieldEvent::Changed => {}
            },
        )
        .detach();
        cx.subscribe_in(
            &emoji,
            window,
            |this, _, e: &FieldEvent, window, cx| match e {
                FieldEvent::Done => {
                    let typed = this.org.emoji.read(cx).text().to_string();
                    this.emoji_picked(typed, window, cx);
                }
                FieldEvent::Cancel => this.organise_close(window, cx),
                FieldEvent::Changed => {}
            },
        )
        .detach();
        Organise {
            menu: None,
            renaming: None,
            modal: None,
            notice: None,
            sent_at: None,
            shape: Rc::new(Workspace::default()),
            rename,
            name,
            description,
            emoji,
        }
    }

    pub(super) fn fields(&self) -> [&Entity<Field>; 4] {
        [&self.rename, &self.name, &self.description, &self.emoji]
    }

    pub(super) fn set_shape(&mut self, ws: &Workspace) {
        self.shape = Rc::new(ws.shape());
    }

    /// A menu, a sheet or a rename is open (Esc closes it first).
    pub(super) fn is_open(&self) -> bool {
        self.menu.is_some() || self.modal.is_some() || self.renaming.is_some()
    }

    /// Takes the host's refusals: one that answers a recent sidebar request is shown.
    pub(super) fn take_refusals(&mut self) -> bool {
        let mut changed = false;
        for reason in crate::settings::take_refusals() {
            if self.sent_at.is_some_and(|t| t.elapsed() < ANSWER_WINDOW) {
                self.notice = Some(reason);
                self.sent_at = None;
                changed = true;
            }
        }
        changed
    }
}

fn name_of(ws: &Workspace, node: &Node) -> String {
    match node {
        Node::Group(g) => ws.group(g).map(|g| g.name.clone()),
        Node::Channel(c) => ws.channel(c).map(|c| c.name.clone()),
        Node::Task(t) => ws.task(t).map(|t| t.title.clone()),
    }
    .unwrap_or_default()
}

fn emoji_of(ws: &Workspace, node: &Node) -> String {
    match node {
        Node::Group(g) => ws.group(g).map(Workspace::group_emoji),
        Node::Channel(c) => ws.channel(c).map(Workspace::channel_emoji),
        Node::Task(_) => None,
    }
    .map(str::to_string)
    .unwrap_or_default()
}

impl Hoomate {
    pub(super) fn org_renaming(&self, node: &Node) -> bool {
        self.org.renaming.as_ref() == Some(node)
    }

    fn organise_send(&mut self, m: ClientMessage) {
        self.org.notice = None;
        self.org.sent_at = Some(Instant::now());
        self.send(m);
    }

    pub(super) fn organise_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.org.menu = None;
        self.org.modal = None;
        self.org.renaming = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn focus_field(field: &Entity<Field>, window: &mut Window, cx: &mut Context<Self>) {
        let f = field.focus_handle(cx);
        window.focus(&f, cx);
    }

    // ---- the menus ------------------------------------------------------------------------

    pub(super) fn open_menu(&mut self, node: Node, at: Point<Pixels>, cx: &mut Context<Self>) {
        let lines = rules::menu(&self.ws, &node);
        if lines.is_empty() {
            return;
        }
        self.org.menu = Some(Menu {
            caption: name_of(&self.ws, &node),
            node: Some(node),
            at,
            lines,
        });
        self.org.renaming = None;
        cx.notify();
    }

    fn open_new_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let line = |action, label: &str| MenuItem {
            action,
            label: label.into(),
            enabled: true,
            why: None,
            target: None,
            line_above: false,
            danger: false,
        };
        self.org.menu = Some(Menu {
            node: None,
            at,
            caption: "New".into(),
            lines: vec![
                line(Action::NewChannel, "＋ New channel"),
                // Any other action stands for New group here.
                line(Action::Rename, "＋ New group"),
            ],
        });
        cx.notify();
    }

    fn run_line(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.org.menu.take() else {
            return;
        };
        let Some(line) = menu.lines.get(i).cloned().filter(|l| l.enabled) else {
            return self.organise_close(window, cx);
        };
        let Some(node) = menu.node else {
            // The ＋ menu: New channel, or New group.
            return self.open_new(line.action == Action::NewChannel, None, window, cx);
        };
        match line.action {
            Action::Rename => {
                let name = name_of(&self.ws, &node);
                self.org.rename.update(cx, |f, cx| f.set_text(&name, cx));
                self.org.renaming = Some(node);
                let field = self.org.rename.clone();
                Self::focus_field(&field, window, cx);
            }
            Action::ChangeEmoji => {
                self.org.emoji.update(cx, |f, cx| f.set_text("", cx));
                self.org.modal = Some(Modal::Emoji(node));
                let field = self.org.emoji.clone();
                Self::focus_field(&field, window, cx);
            }
            Action::NewChannel => {
                let group = match node {
                    Node::Group(g) => Some(g),
                    _ => None,
                };
                return self.open_new(true, group, window, cx);
            }
            Action::Settings => {
                if let Node::Channel(c) = node {
                    crate::settings::open_channel(cx, c);
                }
            }
            Action::CopySession => {
                if let Node::Task(t) = &node
                    && let Some(s) = self.ws.task(t).and_then(|t| t.session.as_ref())
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(s.open_command()));
                }
            }
            _ => {
                if let Some(m) = rules::request(&self.ws, &node, &line) {
                    self.organise_send(m);
                }
            }
        }
        cx.notify();
    }

    fn rename_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(node) = self.org.renaming.take() {
            let name = self.org.rename.read(cx).text().to_string();
            let same = rules::clean_name(&name) == Some(name_of(&self.ws, &node));
            match rules::rename(&self.ws, &node, &name) {
                _ if same => {}
                Some(m) => self.organise_send(m),
                None => self.org.notice = Some("A name is needed.".into()),
            }
        }
        self.organise_close(window, cx);
    }

    fn emoji_picked(&mut self, emoji: String, window: &mut Window, cx: &mut Context<Self>) {
        match self.org.modal.as_mut() {
            Some(Modal::Emoji(node)) => {
                let node = node.clone();
                match rules::set_emoji(&self.ws, &node, &emoji) {
                    Some(m) => self.organise_send(m),
                    None => {
                        self.org.notice = Some("That is not an emoji.".into());
                        cx.notify();
                        return;
                    }
                }
                self.organise_close(window, cx);
            }
            Some(Modal::New { emoji: e, .. }) => {
                if let Some(clean) = rules::clean_emoji(&emoji) {
                    *e = clean;
                }
                cx.notify();
            }
            None => {}
        }
    }

    // ---- the sheets -----------------------------------------------------------------------

    /// Opens the New channel (`channel`) or New group sheet.
    pub(super) fn open_new(
        &mut self,
        channel: bool,
        group: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group = group.or_else(|| {
            // The open channel's group, else the first.
            let open = match &self.view {
                super::View::Channel(c) => self.ws.channel(c).map(|c| c.group_id.clone()),
                _ => None,
            };
            open.filter(|g| self.ws.group(g).is_some_and(|g| !g.archived))
                .or_else(|| self.ws.live_groups().next().map(|g| g.id.clone()))
        });
        self.org.menu = None;
        self.org.renaming = None;
        self.org.name.update(cx, |f, cx| f.set_text("", cx));
        self.org.description.update(cx, |f, cx| f.set_text("", cx));
        self.org.emoji.update(cx, |f, cx| f.set_text("", cx));
        self.org.modal = Some(Modal::New {
            channel,
            group,
            emoji: if channel { "📁" } else { "🗂️" }.into(),
            groups_open: false,
        });
        let field = self.org.name.clone();
        Self::focus_field(&field, window, cx);
        cx.notify();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::New {
            channel,
            group,
            emoji,
            ..
        }) = self.org.modal.as_ref()
        else {
            return;
        };
        let typed = self.org.name.read(cx).text().to_string();
        let Some(name) = rules::clean_name(&typed) else {
            return;
        };
        let typed_emoji =
            rules::clean_emoji(self.org.emoji.read(cx).text()).filter(|e| !e.is_empty());
        let emoji = typed_emoji.unwrap_or_else(|| emoji.clone());
        let m = if *channel {
            let Some(group_id) = group.clone() else {
                self.org.notice = Some("Add a group first.".into());
                return self.organise_close(window, cx);
            };
            ClientMessage::AddChannel {
                group: String::new(),
                name,
                folder: None,
                group_id: Some(group_id),
                emoji,
                description: self.org.description.read(cx).text().trim().to_string(),
                group_emoji: String::new(),
            }
        } else {
            ClientMessage::AddGroup { name, emoji }
        };
        self.organise_send(m);
        self.organise_close(window, cx);
    }

    // ---- the sidebar's parts --------------------------------------------------------------

    /// Adds the menu, the ⋯, Rename in place and drag and drop to a sidebar row.
    pub(super) fn organise_row(
        &self,
        i: usize,
        row: &Row,
        el: Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let Some(node) = Node::from_sidebar(&row.id) else {
            return el;
        };
        let t = self.theme;
        let hover = SharedString::from(format!("organise-{i}"));
        let menu_node = node.clone();
        let dots_node = node.clone();
        let mut el = el
            .group(hover.clone())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_menu(menu_node.clone(), e.position, cx);
                }),
            )
            .child(
                div()
                    .id(("row-more", i))
                    .flex_none()
                    .px(zpx(4.))
                    .rounded(zpx(4.))
                    .text_sm()
                    .text_color(t.muted)
                    .opacity(0.)
                    .group_hover(hover, |s| s.opacity(1.))
                    .hover(|s| s.bg(t.border))
                    .child("⋯")
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_menu(dots_node.clone(), e.position(), cx);
                    })),
            );
        if rules::can_drag(&self.ws, &node) {
            let dragged = Dragged {
                node: node.clone(),
                label: format!("{} {}", row.emoji, row.label)
                    .trim()
                    .to_string()
                    .into(),
            };
            el = el.on_drag(dragged, move |d, _, _, cx| {
                cx.new(|_| Ghost {
                    label: d.label.clone(),
                    theme: t,
                })
            });
        }
        if matches!(row.kind, RowKind::Group | RowKind::Channel) {
            let (lands, lands_style) = (self.org.shape.clone(), self.org.shape.clone());
            let (onto, onto_style, onto_drop) = (node.clone(), node.clone(), node);
            el = el
                .can_drop(move |v, _, _| {
                    v.downcast_ref::<Dragged>()
                        .is_some_and(|d| rules::drop_on(&lands, &d.node, &onto).is_some())
                })
                .drag_over::<Dragged>(move |s, d, _, _| {
                    if rules::drop_on(&lands_style, &d.node, &onto_style).is_some() {
                        s.border_t_2().border_color(t.accent)
                    } else {
                        s
                    }
                })
                .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                    if let Some(m) = rules::drop_on(&this.ws, &d.node, &onto_drop) {
                        this.organise_send(m);
                    }
                    cx.notify();
                }));
        }
        el
    }

    /// The row's label, or the rename field while it is renamed.
    pub(super) fn organise_label(&self, row: &Row, label: gpui::Div) -> gpui::AnyElement {
        let renaming = Node::from_sidebar(&row.id).is_some_and(|n| self.org.renaming == Some(n));
        if !renaming {
            return label.into_any_element();
        }
        let t = self.theme;
        div()
            .flex_1()
            .min_w_0()
            .h(zpx(24.))
            .px(zpx(6.))
            .flex()
            .items_center()
            .rounded(zpx(4.))
            .border_1()
            .border_color(t.accent)
            .bg(t.bg)
            .text_sm()
            .text_color(t.text)
            .child(self.org.rename.clone())
            .into_any_element()
    }

    /// The line under an empty group.
    pub(super) fn empty_group_hint(&self, row: &Row) -> Option<gpui::Div> {
        let NodeId::Group(g) = &row.id else {
            return None;
        };
        if row.fold == Some(true) || self.ws.channels_in(g).next().is_some() {
            return None;
        }
        Some(
            div()
                .pl(zpx(28.))
                .py(zpx(4.))
                .text_xs()
                .text_color(self.theme.muted)
                .child("No channels. Right-click the group for New channel."),
        )
    }

    /// ＋ in the footer: New channel or New group.
    pub(super) fn plus_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div()
            .id("organise-new")
            .flex_none()
            .px(zpx(6.))
            .rounded(zpx(4.))
            .text_color(t.muted)
            .cursor_pointer()
            .hover(|s| s.bg(t.hover).text_color(t.text))
            .child("＋")
            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.open_new_menu(e.position(), cx);
            }))
    }

    /// The host's last refusal, above the footer.
    pub(super) fn organise_notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let t = self.theme;
        let notice = self.org.notice.clone()?;
        Some(
            div()
                .mx(zpx(8.))
                .mb(zpx(6.))
                .px(zpx(8.))
                .py(zpx(6.))
                .flex()
                .items_start()
                .gap(zpx(6.))
                .rounded(zpx(6.))
                .border_1()
                .border_color(t.red.opacity(0.4))
                .text_xs()
                .text_color(t.red)
                .child(div().flex_1().child(notice))
                .child(
                    div()
                        .id("organise-notice-close")
                        .cursor_pointer()
                        .text_color(t.muted)
                        .child("✕")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.org.notice = None;
                            cx.notify();
                        })),
                ),
        )
    }

    // ---- the layers over the window -------------------------------------------------------

    pub(super) fn render_organise(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if let Some(menu) = &self.org.menu {
            return Some(self.render_menu(menu, window, cx).into_any_element());
        }
        let modal = self.org.modal.as_ref()?;
        let t = self.theme;
        let body = match modal {
            Modal::Emoji(node) => self.render_picker(&emoji_of(&self.ws, node), cx),
            Modal::New {
                channel,
                group,
                emoji,
                groups_open,
            } => self.render_new(*channel, group.as_deref(), emoji, *groups_open, cx),
        };
        Some(
            div()
                .id("organise-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .justify_center()
                .items_start()
                .pt(zpx(96.))
                .bg(gpui::black().opacity(if t.dark { 0.45 } else { 0.18 }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.organise_close(window, cx)),
                )
                .child(
                    div()
                        .id("organise-modal")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .w(zpx(380.))
                        .max_w(gpui::relative(0.9))
                        .p(zpx(16.))
                        .flex()
                        .flex_col()
                        .gap(zpx(12.))
                        .rounded(zpx(12.))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.surface)
                        .shadow_lg()
                        .child(body),
                )
                .into_any_element(),
        )
    }

    fn render_menu(
        &self,
        menu: &Menu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        // Keep the whole menu in the window.
        let view = window.viewport_size();
        let lines = menu.lines.len() as f32;
        let seps = menu.lines.iter().filter(|l| l.line_above).count() as f32;
        let height = LINE * lines + 9. * seps + 40.;
        let left = menu
            .at
            .x
            .min(view.width - zpx(MENU_WIDTH + 8.))
            .max(zpx(4.));
        let top = menu.at.y.min(view.height - zpx(height + 8.)).max(zpx(4.));
        let mut list = div()
            .id("organise-menu")
            .absolute()
            .left(left)
            .top(top)
            .w(zpx(MENU_WIDTH))
            .py(zpx(4.))
            .flex()
            .flex_col()
            .rounded(zpx(8.))
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(zpx(12.))
                    .pt(zpx(4.))
                    .pb(zpx(4.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.muted)
                    .truncate()
                    .child(menu.caption.clone()),
            );
        for (i, line) in menu.lines.iter().enumerate() {
            if line.line_above {
                list = list.child(div().my(zpx(4.)).h(zpx(1.)).bg(t.border));
            }
            let color = if !line.enabled {
                t.muted.opacity(0.6)
            } else if line.danger {
                t.red
            } else {
                t.text
            };
            let why = line.why.clone();
            list = list.child(
                div()
                    .id(("organise-line", i))
                    .mx(zpx(4.))
                    .px(zpx(8.))
                    .h(zpx(LINE))
                    .flex()
                    .items_center()
                    .rounded(zpx(6.))
                    .text_sm()
                    .text_color(color)
                    .when(line.enabled, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.run_line(i, window, cx);
                            }))
                    })
                    .when_some(why, |d, why| {
                        d.tooltip(move |_, cx| {
                            let why = why.clone();
                            cx.new(|_| crate::chrome::Tip(why)).into()
                        })
                    })
                    .child(div().truncate().child(line.label.clone())),
            );
        }
        // A click anywhere else closes the menu.
        div()
            .id("organise-menu-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.organise_close(window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| this.organise_close(window, cx)),
            )
            .child(list)
    }

    fn emoji_grid(&self, current: &str, count: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div().flex().flex_wrap().gap(zpx(4.)).children(
            rules::EMOJI.iter().take(count).enumerate().map(|(i, e)| {
                let pick = e.to_string();
                div()
                    .id(("organise-emoji", i))
                    .size(zpx(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(zpx(6.))
                    .text_lg()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .when(*e == current, |d| {
                        d.bg(t.selection).border_1().border_color(t.accent)
                    })
                    .child(*e)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.emoji_picked(pick.clone(), window, cx);
                    }))
            }),
        )
    }

    fn field_box(&self, field: &Entity<Field>) -> gpui::Div {
        let t = self.theme;
        div()
            .h(zpx(32.))
            .px(zpx(8.))
            .flex()
            .items_center()
            .rounded(zpx(6.))
            .border_1()
            .border_color(t.border)
            .bg(t.bg)
            .text_sm()
            .text_color(t.text)
            .child(field.clone())
    }

    fn heading(&self, text: &'static str) -> gpui::Div {
        div()
            .text_base()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.theme.text)
            .child(text)
    }

    fn render_picker(&self, current: &str, cx: &mut Context<Self>) -> gpui::AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(zpx(12.))
            .child(self.heading("Pick an emoji"))
            .child(self.emoji_grid(current, rules::EMOJI.len(), cx))
            .child(self.field_box(&self.org.emoji))
            .child(div().flex().justify_end().child(self.button(
                "organise-cancel",
                "Cancel",
                hoomate_protocol::OptionStyle::Default,
                cx,
                |this, window, cx| this.organise_close(window, cx),
            )))
            .into_any_element()
    }

    fn render_new(
        &self,
        channel: bool,
        group: Option<&str>,
        emoji: &str,
        groups_open: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let t = self.theme;
        let label = |s: &'static str| div().text_xs().text_color(t.muted).child(s);
        let mut sheet = div()
            .flex()
            .flex_col()
            .gap(zpx(8.))
            .child(self.heading(if channel { "New channel" } else { "New group" }))
            .child(label("Name"))
            .child(self.field_box(&self.org.name));
        if channel {
            sheet = sheet
                .child(label("Description (optional)"))
                .child(self.field_box(&self.org.description));
        }
        sheet = sheet
            .child(label("Emoji"))
            .child(self.emoji_grid(emoji, 16, cx))
            .child(self.field_box(&self.org.emoji));
        if channel {
            let shown = group
                .and_then(|g| self.ws.group(g))
                .map(|g| format!("{} {}", Workspace::group_emoji(g), g.name))
                .unwrap_or_else(|| "No group yet".into());
            sheet = sheet.child(label("Group")).child(
                div()
                    .id("organise-group")
                    .h(zpx(32.))
                    .px(zpx(8.))
                    .flex()
                    .items_center()
                    .rounded(zpx(6.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.bg)
                    .text_sm()
                    .text_color(t.text)
                    .cursor_pointer()
                    .child(div().flex_1().child(shown))
                    .child(div().text_xs().text_color(t.muted).child("▾"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if let Some(Modal::New { groups_open, .. }) = this.org.modal.as_mut() {
                            *groups_open = !*groups_open;
                        }
                        cx.notify();
                    })),
            );
            if groups_open {
                let rows = self.ws.live_groups().enumerate().map(|(i, g)| {
                    let id = g.id.clone();
                    div()
                        .id(("organise-group-row", i))
                        .h(zpx(LINE))
                        .px(zpx(8.))
                        .flex()
                        .items_center()
                        .rounded(zpx(6.))
                        .text_sm()
                        .text_color(t.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .when(Some(g.id.as_str()) == group, |d| d.bg(t.selection))
                        .child(format!("{} {}", Workspace::group_emoji(g), g.name))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some(Modal::New {
                                group, groups_open, ..
                            }) = this.org.modal.as_mut()
                            {
                                *group = Some(id.clone());
                                *groups_open = false;
                            }
                            cx.notify();
                        }))
                });
                sheet = sheet.child(
                    div()
                        .p(zpx(4.))
                        .flex()
                        .flex_col()
                        .rounded(zpx(6.))
                        .border_1()
                        .border_color(t.border)
                        .children(rows),
                );
            }
            sheet = sheet.child(
                div()
                    .text_xs()
                    .text_color(t.muted)
                    .child("hoomate makes its folder. Change it in Settings › Channels."),
            );
        }
        sheet
            .child(
                div()
                    .pt(zpx(4.))
                    .flex()
                    .justify_end()
                    .gap(zpx(8.))
                    .child(self.button(
                        "organise-cancel",
                        "Cancel",
                        hoomate_protocol::OptionStyle::Default,
                        cx,
                        |this, window, cx| this.organise_close(window, cx),
                    ))
                    .child(self.button(
                        "organise-create",
                        "Create",
                        hoomate_protocol::OptionStyle::Primary,
                        cx,
                        |this, window, cx| this.create(window, cx),
                    )),
            )
            .into_any_element()
    }
}

//! The window: the sidebar tree, the open channel, and the open task.
//!
//! ```text
//! ┌ sidebar ──────┬ channel ───────────────────┬ task ─────────────────┐
//! │ laptop      ● │ Garden plan                │ Pick seed kits    ●   │
//! │ All │ Needs 1 │ ~/Notes/garden             │ summary               │
//! │ Home          │                            │ ┌ Change these files? │
//! │ Personal  (1) │ You: pick seed kits…       │ │ [Approve] [Decline] │
//! │   Garden plan │ ● Pick seed kits needs you │ └─────────────────────│
//! │     ● Pick s… │                            │ thread · reply        │
//! │               │ [ Ask in Garden plan…   ]  │ $ hoocode --session … │
//! └───────────────┴────────────────────────────┴───────────────────────┘
//! ```
//!
//! There is no system title bar: each pane's top row is the window's handle, with the window
//! buttons where they belong (`chrome`). The sidebar's band and the channel's header carry the
//! two toggles: the left one shows or hides the sidebar (Cmd-\), the right one the task pane
//! (Cmd-Shift-\, which reopens the task shown last). Cmd-] hides the channel (the task moves
//! left), Esc closes the task. Every pane scrolls on its own, with a thumb while it overflows.

use std::time::Duration;

use gpui::{
    App, ClickEvent, ClipboardItem, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla,
    KeyBinding, ScrollHandle, SharedString, Window, actions, div, prelude::*, px,
};
use hoomate_client::{Client, Pairing, Status};
use hoomate_core::Workspace;
use hoomate_core::nav::{self, Move, Open};
use hoomate_core::tree::{self, Filter, NodeId, Row, RowKind, TreeState};
use hoomate_protocol::{Ask, Author, ClientMessage, Message, OptionStyle, Place, Task, TaskState};

use crate::chrome::{self, BAND, LIGHTS_ROOM, PILL_ROOM, Tip};
#[path = "palette.rs"]
mod palette;
use crate::device::DeviceSettings;
use crate::field::{Field, FieldEvent};
use crate::theme::Theme;
use palette::{OpenPalette, PaletteState};

actions!(
    hoomate,
    [
        Up,
        Down,
        Fold,
        Unfold,
        OpenRow,
        First,
        Last,
        ToggleFilter,
        ToggleSidebar,
        ToggleTaskPane,
        ToggleChannel,
        CloseTask,
        FocusTree,
        FocusComposer,
        FocusReply,
        Quit
    ]
);

pub fn bindings() -> Vec<KeyBinding> {
    let tree = Some("Tree");
    let app = Some("Hoomate");
    // Command on macOS, Ctrl elsewhere.
    let mac = cfg!(target_os = "macos");
    let w = |on_mac: &'static str, other: &'static str| if mac { on_mac } else { other };
    vec![
        KeyBinding::new("up", Up, tree),
        KeyBinding::new("k", Up, tree),
        KeyBinding::new("down", Down, tree),
        KeyBinding::new("j", Down, tree),
        KeyBinding::new("left", Fold, tree),
        KeyBinding::new("h", Fold, tree),
        KeyBinding::new("right", Unfold, tree),
        KeyBinding::new("l", Unfold, tree),
        KeyBinding::new("enter", OpenRow, tree),
        KeyBinding::new("space", OpenRow, tree),
        KeyBinding::new("home", First, tree),
        KeyBinding::new("end", Last, tree),
        KeyBinding::new("escape", CloseTask, tree),
        KeyBinding::new(w("cmd-j", "ctrl-j"), ToggleFilter, app),
        KeyBinding::new(w("cmd-\\", "ctrl-\\"), ToggleSidebar, app),
        KeyBinding::new(w("cmd-shift-\\", "ctrl-shift-\\"), ToggleTaskPane, app),
        KeyBinding::new(w("cmd-]", "ctrl-]"), ToggleChannel, app),
        KeyBinding::new(w("cmd-1", "ctrl-1"), FocusTree, app),
        KeyBinding::new(w("cmd-n", "ctrl-n"), FocusComposer, app),
        KeyBinding::new(w("cmd-r", "ctrl-r"), FocusReply, app),
        KeyBinding::new(w("cmd-w", "ctrl-w"), CloseTask, app),
        KeyBinding::new(w("cmd-q", "ctrl-q"), Quit, None),
    ]
    .into_iter()
    .chain(palette::bindings())
    .collect()
}

pub struct Hoomate {
    theme: Theme,
    client: Option<Client>,
    ws: Workspace,
    status: Status,
    tree: TreeState,
    channel: Option<String>,
    task: Option<String>,
    show_sidebar: bool,
    show_channel: bool,
    focus: FocusHandle,
    composer: Entity<Field>,
    reply: Entity<Field>,
    pair_field: Entity<Field>,
    /// The command palette's search line, and where it stands.
    palette_field: Entity<Field>,
    palette: PaletteState,
    pair_error: Option<String>,
    feed_scroll: ScrollHandle,
    thread_scroll: ScrollHandle,
    tree_scroll: ScrollHandle,
    copied: bool,
    /// The channel's session line was copied (reset when the view moves).
    channel_copied: bool,
    /// The task shown last, which the task pane's toggle opens again.
    last_task: Option<String>,
    /// The resize edge under the pointer (a floating Linux window).
    edge: Option<gpui::ResizeEdge>,
    /// Set at each frame: the pane at the window's top left (it leaves the traffic lights room on
    /// macOS), the one at the top right (it leaves the window buttons room where the app draws
    /// them), and whether the app draws them.
    left_pane: Pane,
    right_pane: Pane,
    own_buttons: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pane {
    Sidebar,
    Channel,
    Task,
}

impl Hoomate {
    pub fn new(pairing: Option<Pairing>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = crate::theme::current(window, cx);
        let composer = cx.new(|cx| {
            Field::new("", theme, cx)
                .placeholder("Ask, or /task to start one, /new for a fresh chat…")
        });
        let reply = cx.new(|cx| Field::new("", theme, cx).placeholder("Reply to this task…"));
        let pair_field = cx.new(|cx| {
            Field::new("", theme, cx)
                .scrolling()
                .placeholder("hoomate://laptop:7466?token=…")
        });
        cx.subscribe_in(
            &composer,
            window,
            |this, _, e: &FieldEvent, window, cx| match e {
                FieldEvent::Done => this.send_ask(cx),
                FieldEvent::Cancel => window.focus(&this.focus, cx),
                FieldEvent::Changed => {}
            },
        )
        .detach();
        cx.subscribe_in(
            &reply,
            window,
            |this, _, e: &FieldEvent, window, cx| match e {
                FieldEvent::Done => this.send_reply(cx),
                FieldEvent::Cancel => window.focus(&this.focus, cx),
                FieldEvent::Changed => {}
            },
        )
        .detach();
        let palette_field = cx.new(|cx| {
            Field::new("", theme, cx)
                .scrolling()
                .placeholder("Find a channel or task, or type > for commands")
        });
        cx.subscribe_in(
            &palette_field,
            window,
            |this, _, e: &FieldEvent, window, cx| this.palette_event(e, window, cx),
        )
        .detach();
        cx.subscribe_in(
            &pair_field,
            window,
            |this, _, e: &FieldEvent, window, cx| {
                if let FieldEvent::Done = e {
                    this.pair(window, cx);
                }
            },
        )
        .detach();
        cx.observe_window_appearance(window, |this, window, cx| {
            this.set_theme(crate::theme::current(window, cx), cx);
        })
        .detach();
        // Settings › Appearance: theme, text size, density, emoji, tasks in the sidebar.
        cx.observe_global_in::<DeviceSettings>(window, |this, window, cx| {
            this.set_theme(crate::theme::current(window, cx), cx);
            this.tree.hide_tasks = !cx.global::<DeviceSettings>().show_tasks_in_sidebar;
            cx.notify();
        })
        .detach();

        let mut this = Hoomate {
            theme,
            client: None,
            ws: Workspace::default(),
            status: Status::Connecting,
            tree: TreeState {
                hide_tasks: !cx.global::<DeviceSettings>().show_tasks_in_sidebar,
                ..TreeState::default()
            },
            channel: None,
            task: None,
            show_sidebar: true,
            show_channel: true,
            focus: cx.focus_handle(),
            composer,
            reply,
            pair_field,
            palette_field,
            palette: PaletteState::default(),
            pair_error: None,
            feed_scroll: ScrollHandle::new(),
            thread_scroll: ScrollHandle::new(),
            tree_scroll: ScrollHandle::new(),
            copied: false,
            channel_copied: false,
            last_task: None,
            edge: None,
            left_pane: Pane::Sidebar,
            right_pane: Pane::Channel,
            own_buttons: false,
        };
        if let Some(p) = pairing {
            this.connect(p);
        }
        window.focus(&this.focus, cx);
        // The client runs on its own thread; the window looks at it ten times a second.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if this.update(cx, |this, cx| this.poll(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        for f in [
            &self.composer,
            &self.reply,
            &self.pair_field,
            &self.palette_field,
        ] {
            f.update(cx, |f, cx| f.set_theme(theme, cx));
        }
        cx.notify();
    }

    fn connect(&mut self, p: Pairing) {
        if let Some(old) = self.client.take() {
            old.stop();
        }
        let os = if cfg!(target_os = "macos") {
            "macOS"
        } else {
            "Linux"
        };
        self.client = Some(Client::start(
            p,
            format!("hoomate-desktop {} ({os})", env!("CARGO_PKG_VERSION")),
            crate::settings::listener(),
        ));
        crate::settings::set_client(self.client.clone());
        self.status = Status::Connecting;
    }

    fn pair(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.pair_field.read(cx).text().trim().to_string();
        match Pairing::parse(&line) {
            Ok(p) => {
                if let Err(e) = crate::pairing::save(&p) {
                    self.pair_error = Some(format!("Paired, but could not save the line: {e}"));
                } else {
                    self.pair_error = None;
                }
                self.connect(p);
                window.focus(&self.focus, cx);
            }
            Err(e) => self.pair_error = Some(e.to_string()),
        }
        cx.notify();
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        let Some(client) = &self.client else {
            return;
        };
        let status = client.status();
        let mut changed = status != self.status;
        self.status = status;
        let rev = client.with_workspace(|ws| ws.rev);
        if rev != self.ws.rev || (rev == 0 && self.ws.workstation.is_none()) {
            let ws = client.workspace();
            if ws.rev != self.ws.rev || ws.workstation.is_some() != self.ws.workstation.is_some() {
                let grew = |place: Option<Place>, old: &Workspace, new: &Workspace| {
                    place.is_some_and(|p| new.messages(&p).len() != old.messages(&p).len())
                };
                let feed = grew(self.channel.clone().map(Place::Channel), &self.ws, &ws);
                let thread = grew(self.task.clone().map(Place::Task), &self.ws, &ws);
                let notify = &cx.global::<DeviceSettings>().notify;
                crate::notify::show(crate::notify::notices(
                    &self.ws,
                    &ws,
                    notify,
                    crate::notify::local_minute(),
                ));
                self.ws = ws;
                if self.channel.is_none() {
                    self.channel = self.ws.home().map(|c| c.id.clone());
                    self.tree.selected = Some(NodeId::Home);
                }
                if feed {
                    self.feed_scroll.scroll_to_bottom();
                }
                if thread {
                    self.thread_scroll.scroll_to_bottom();
                }
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn send(&self, m: ClientMessage) {
        if let Some(c) = &self.client {
            let _ = c.send(&m);
        }
    }

    fn send_ask(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channel.clone() else {
            return;
        };
        if self.composer.read(cx).text().trim().is_empty() || self.client_offline() {
            return;
        }
        let text = self.composer.update(cx, |f, cx| f.take(cx));
        self.send(ClientMessage::Ask {
            channel_id: channel,
            text,
            task_id: None,
            mode: hoomate_protocol::AskMode::Auto,
        });
        self.feed_scroll.scroll_to_bottom();
    }

    fn send_reply(&mut self, cx: &mut Context<Self>) {
        let Some(task) = self.task.clone() else {
            return;
        };
        if self.reply.read(cx).text().trim().is_empty() || self.client_offline() {
            return;
        }
        let text = self.reply.update(cx, |f, cx| f.take(cx));
        self.send(ClientMessage::Reply {
            task_id: task,
            text,
        });
        self.thread_scroll.scroll_to_bottom();
    }

    fn client_offline(&self) -> bool {
        !matches!(self.status, Status::Connected { .. })
    }

    // ---- the tree -----------------------------------------------------------------------

    fn step(&mut self, m: Move, cx: &mut Context<Self>) {
        nav::step(&self.ws, &mut self.tree, m);
        // Keep the selected row in view: the tree's rows are the scrolled element's children.
        if let Some(i) = tree::rows(&self.ws, &self.tree)
            .iter()
            .position(|r| r.selected)
        {
            self.tree_scroll.scroll_to_item(i);
        }
        cx.notify();
    }

    /// The task pane's toggle: closes the open task, or opens again the one shown last (else
    /// the channel's newest task that needs you, else its newest).
    fn toggle_task_pane(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.task.take() {
            self.last_task = Some(open);
            self.show_channel = true;
        } else if let Some((channel, task)) = self.task_to_reopen() {
            self.open_task(channel, task);
        }
        cx.notify();
    }

    fn task_to_reopen(&self) -> Option<(String, String)> {
        let channel = self.channel.clone()?;
        if let Some(t) = self.last_task.as_ref().and_then(|id| self.ws.task(id))
            && t.channel_id == channel
        {
            return Some((channel, t.id.clone()));
        }
        let mut tasks: Vec<&Task> = self
            .ws
            .tasks()
            .iter()
            .filter(|t| t.channel_id == channel)
            .collect();
        tasks.sort_by_key(|t| (t.state == TaskState::NeedsYou, t.updated_at));
        tasks.last().map(|t| (channel, t.id.clone()))
    }

    /// Left padding of a pane's top row: the traffic lights' room where it is the top-left pane
    /// on macOS.
    fn band_left(&self, pane: Pane, normal: f32) -> gpui::Pixels {
        if cfg!(target_os = "macos") && self.left_pane == pane {
            px(LIGHTS_ROOM)
        } else {
            px(normal)
        }
    }

    /// Right padding of a pane's top row: the window buttons' room where the app draws them and
    /// it is the top-right pane.
    fn band_right(&self, pane: Pane, normal: f32) -> gpui::Pixels {
        if self.own_buttons && self.right_pane == pane {
            px(PILL_ROOM)
        } else {
            px(normal)
        }
    }

    fn sidebar_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        chrome::icon_button(
            "toggle-sidebar",
            "sidebar-left.svg",
            self.show_sidebar,
            if cfg!(target_os = "macos") {
                "Sidebar  ⌘\\"
            } else {
                "Sidebar  Ctrl+\\"
            },
            self.theme,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.show_sidebar = !this.show_sidebar;
            cx.notify();
        }))
    }

    fn task_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        chrome::icon_button(
            "toggle-task",
            "sidebar-right.svg",
            self.task.is_some(),
            if cfg!(target_os = "macos") {
                "Task pane  ⇧⌘\\"
            } else {
                "Task pane  Ctrl+Shift+\\"
            },
            self.theme,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_task_pane(cx)))
    }

    fn opened(&mut self, open: Open, cx: &mut Context<Self>) {
        match open {
            Open::Channel(c) => {
                if self.channel.as_ref() != Some(&c) {
                    self.task = None;
                }
                self.channel = Some(c);
                self.show_channel = true;
                self.feed_scroll.scroll_to_bottom();
            }
            Open::Task { channel, task } => self.open_task(channel, task),
            Open::Fold | Open::ToggleDone | Open::Nothing => {}
        }
        self.copied = false;
        self.channel_copied = false;
        cx.notify();
    }

    fn open_task(&mut self, channel: String, task: String) {
        self.channel = Some(channel);
        self.task = Some(task.clone());
        self.tree.selected = Some(NodeId::Task(task));
        self.thread_scroll.scroll_to_bottom();
        self.copied = false;
    }

    fn click_row(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        let open = nav::activate(&self.ws, &mut self.tree, &row);
        window.focus(&self.focus, cx);
        self.opened(open, cx);
    }

    fn fold_row(&mut self, id: NodeId, cx: &mut Context<Self>) {
        if !self.tree.folded.remove(&id) {
            self.tree.folded.insert(id);
        }
        cx.notify();
    }
}

impl Focusable for Hoomate {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// ---- drawing ------------------------------------------------------------------------------

fn state_color(t: Theme, s: TaskState) -> Hsla {
    match s {
        TaskState::Working => t.accent,
        TaskState::NeedsYou => t.amber,
        TaskState::Stopped => t.red,
        TaskState::Done => t.green,
    }
}

/// A task's state as emoji (Settings › Appearance › Use emoji for states).
fn state_emoji(s: TaskState) -> &'static str {
    match s {
        TaskState::Working => "🔄",
        TaskState::NeedsYou => "🙋",
        TaskState::Stopped => "⏸️",
        TaskState::Done => "✅",
    }
}

fn dot(color: Hsla, filled: bool) -> gpui::Div {
    let d = div().size(px(8.)).rounded_full().flex_none();
    if filled {
        d.bg(color)
    } else {
        d.border_1().border_color(color)
    }
}

fn badge(t: Theme, n: usize) -> gpui::Div {
    div()
        .px(px(6.))
        .rounded_full()
        .bg(t.amber_soft)
        .text_color(t.amber)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .child(n.to_string())
}

fn mono() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    }
}

impl Hoomate {
    fn button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        style: OptionStyle,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let (bg, fg, border) = match style {
            OptionStyle::Primary => (t.accent, t.on_accent, t.accent),
            OptionStyle::Default => (t.bg, t.text, t.border),
            OptionStyle::Danger => (t.bg, t.red, t.border),
        };
        div()
            .id(id.into())
            .h(px(32.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(|s| s.opacity(0.85))
            .child(label.into())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                on(this, window, cx);
                cx.notify();
            }))
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let host = self
            .ws
            .workstation
            .as_ref()
            .map(|w| w.name.clone())
            .unwrap_or_else(|| "hoomate".into());
        let (status_color, status_text) = match &self.status {
            Status::Connected { .. } => (t.green, "Connected".to_string()),
            Status::Connecting => (t.muted, "Connecting…".to_string()),
            Status::Offline { reason } => (t.red, format!("Offline: {reason}")),
            Status::Refused { reason } => (t.red, reason.clone()),
        };
        let needs = self.ws.needs_you();
        let filter = self.tree.filter;
        let tab = |id: &'static str, label: String, on: bool, cx: &mut Context<Self>, f: Filter| {
            div()
                .id(id)
                .flex_1()
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .text_sm()
                .cursor_pointer()
                .when(on, |d| d.bg(t.bg).font_weight(FontWeight::SEMIBOLD))
                .text_color(if on { t.text } else { t.muted })
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.tree.filter = f;
                    cx.notify();
                }))
        };
        let rows = tree::rows(&self.ws, &self.tree);
        let focused_tree = true;
        let mut list: Vec<gpui::AnyElement> = Vec::new();
        for (i, row) in rows.into_iter().enumerate() {
            list.push(self.render_row(i, row, focused_tree, cx).into_any_element());
        }
        if self.ws.workstation.is_some() && self.ws.channels.len() <= 1 && filter == Filter::All {
            list.push(
                div()
                    .px(px(8.))
                    .pt(px(12.))
                    .text_xs()
                    .text_color(t.muted)
                    .child("Add a channel with: hoomate channel add Group/Name")
                    .into_any_element(),
            );
        }
        if filter == Filter::NeedsYou && needs == 0 {
            list.push(
                div()
                    .px(px(8.))
                    .py(px(12.))
                    .text_sm()
                    .text_color(t.muted)
                    .child("Nothing needs you.")
                    .into_any_element(),
            );
        }
        div()
            .w(px(272.))
            .flex_none()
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
                    .pl(self.band_left(Pane::Sidebar, 16.))
                    .pr(self.band_right(Pane::Sidebar, 8.))
                    .gap(px(8.))
                    .map(chrome::drag_window)
                    // The host's name and how the connection stands share the band.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(t.text)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(host),
                    )
                    .child(
                        div()
                            .id("status")
                            .tooltip(move |_, cx| {
                                let s = status_text.clone();
                                cx.new(|_| Tip(s)).into()
                            })
                            .child(dot(status_color, true)),
                    )
                    .child(self.sidebar_toggle(cx)),
            )
            .child(
                div()
                    .mx(px(12.))
                    .mb(px(8.))
                    .p(px(2.))
                    .flex()
                    .gap(px(2.))
                    .rounded(px(8.))
                    .bg(t.hover)
                    .child(tab(
                        "all",
                        "All".into(),
                        filter == Filter::All,
                        cx,
                        Filter::All,
                    ))
                    .child(tab(
                        "needs",
                        if needs > 0 {
                            format!("Needs you  {needs}")
                        } else {
                            "Needs you".into()
                        },
                        filter == Filter::NeedsYou,
                        cx,
                        Filter::NeedsYou,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .id("tree")
                            .key_context("Tree")
                            .track_focus(&self.focus)
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.tree_scroll)
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .px(px(8.))
                            .pb(px(12.))
                            .on_action(cx.listener(|this, _: &Up, _, cx| this.step(Move::Up, cx)))
                            .on_action(
                                cx.listener(|this, _: &Down, _, cx| this.step(Move::Down, cx)),
                            )
                            .on_action(
                                cx.listener(|this, _: &Fold, _, cx| this.step(Move::Left, cx)),
                            )
                            .on_action(
                                cx.listener(|this, _: &Unfold, _, cx| this.step(Move::Right, cx)),
                            )
                            .on_action(
                                cx.listener(|this, _: &First, _, cx| this.step(Move::First, cx)),
                            )
                            .on_action(
                                cx.listener(|this, _: &Last, _, cx| this.step(Move::Last, cx)),
                            )
                            .on_action(cx.listener(|this, _: &OpenRow, _, cx| {
                                let open = nav::open(&this.ws, &mut this.tree);
                                this.opened(open, cx);
                            }))
                            .children(list),
                    )
                    .child(chrome::scroll_thumb(
                        "tree-thumb",
                        self.tree_scroll.clone(),
                        t,
                    )),
            )
            .child(
                div()
                    .px(px(16.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(t.border)
                    .text_xs()
                    .text_color(t.muted)
                    .child(if cfg!(target_os = "macos") {
                        "↑↓ move · ⏎ open · ⌘J needs you"
                    } else {
                        "↑↓ move · ⏎ open · Ctrl+J needs you"
                    }),
            )
    }

    fn render_row(
        &self,
        i: usize,
        row: Row,
        _focused: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let open = match &row.id {
            NodeId::Home => {
                self.channel.is_some()
                    && self.channel.as_deref() == self.ws.home().map(|c| c.id.as_str())
                    && self.task.is_none()
            }
            NodeId::Channel(c) => self.channel.as_ref() == Some(c) && self.task.is_none(),
            NodeId::Task(id) => self.task.as_ref() == Some(id),
            _ => false,
        };
        let indent = px(8. + 14. * row.depth as f32);
        let caret = match row.fold {
            Some(true) => "▸",
            Some(false) => "▾",
            None => "",
        };
        let fold_id = row.id.clone();
        let caret_el = div()
            .id(("fold", i))
            .w(px(14.))
            .flex_none()
            .text_xs()
            .text_color(t.muted)
            .child(caret)
            .when(row.fold.is_some(), |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.fold_row(fold_id.clone(), cx);
                    }))
            });
        let device = cx.global::<DeviceSettings>();
        let (emoji_states, row_height) = (device.emoji_states, device.row_height());
        let named = (!row.emoji.is_empty()).then(|| {
            div()
                .flex_none()
                .text_sm()
                .child(row.emoji.clone())
                .into_any_element()
        });
        let (label_color, weight, icon) = match row.kind {
            RowKind::Home => (t.text, FontWeight::MEDIUM, named),
            RowKind::Group => (t.muted, FontWeight::SEMIBOLD, named),
            RowKind::Channel => (t.text, FontWeight::MEDIUM, named),
            RowKind::Task(s) => (
                if s == TaskState::Done {
                    t.muted
                } else {
                    t.text
                },
                FontWeight::NORMAL,
                Some(if emoji_states {
                    div()
                        .flex_none()
                        .text_xs()
                        .child(state_emoji(s))
                        .into_any_element()
                } else {
                    dot(state_color(t, s), s != TaskState::Done).into_any_element()
                }),
            ),
            RowKind::Done { .. } => (t.muted, FontWeight::NORMAL, None),
        };
        let label = match row.kind {
            RowKind::Group => row.label.to_uppercase(),
            _ => row.label.clone(),
        };
        let bg = if open {
            Some(t.selection)
        } else if row.selected {
            Some(t.hover)
        } else {
            None
        };
        let r = row.clone();
        div()
            .id(("row", i))
            .h(row_height)
            .pl(indent)
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .cursor_pointer()
            .when_some(bg, |d, bg| d.bg(bg))
            .when(bg.is_none(), |d| d.hover(|s| s.bg(t.hover)))
            .when(row.selected, |d| {
                d.border_1().border_color(t.accent.opacity(0.4))
            })
            .child(caret_el)
            .children(icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .when(matches!(row.kind, RowKind::Group), |d| d.text_xs())
                    .font_weight(weight)
                    .text_color(label_color)
                    .child(label),
            )
            .when(row.badge > 0, |d| d.child(badge(t, row.badge)))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.click_row(r.clone(), window, cx);
            }))
    }

    fn render_message(
        &self,
        i: usize,
        m: &Message,
        in_feed: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let task = m.task_id.as_ref().and_then(|id| self.ws.task(id)).cloned();
        let when = hoomate_core::time::ago(m.at, now_ms());
        match m.author {
            Author::Activity => div()
                .id(("msg", i))
                .flex()
                .gap(px(8.))
                .text_xs()
                .text_color(t.muted)
                .child(div().w(px(12.)).flex_none().child("·"))
                .child(div().flex_1().min_w_0().child(m.text.clone())),
            _ => {
                let (who, color) = match m.author {
                    Author::You => ("You", t.text),
                    Author::Coordinator => ("hoomate", t.accent),
                    Author::Worker => ("Worker", t.accent),
                    Author::Activity => ("", t.muted),
                };
                let mut body = div()
                    .id(("msg", i))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .items_baseline()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(color)
                                    .child(who),
                            )
                            .child(div().text_xs().text_color(t.muted).child(when)),
                    )
                    .child(div().text_sm().text_color(t.text).child(m.text.clone()));
                if in_feed && let Some(task) = task {
                    let (ch, id) = (task.channel_id.clone(), task.id.clone());
                    body = body.child(
                        div()
                            .id(("open", i))
                            .mt(px(4.))
                            .px(px(10.))
                            .py(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(if task.state == TaskState::NeedsYou {
                                t.amber
                            } else {
                                t.border
                            })
                            .bg(t.surface)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .child(dot(
                                state_color(t, task.state),
                                task.state != TaskState::Done,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text)
                                    .child(task.title.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(state_color(t, task.state))
                                    .child(task.state.label()),
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.open_task(ch.clone(), id.clone());
                                cx.notify();
                            })),
                    );
                }
                body
            }
        }
    }

    fn render_channel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let channel = self
            .channel
            .as_ref()
            .and_then(|c| self.ws.channel(c))
            .cloned();
        let (name, folder) = channel
            .as_ref()
            .map(|c| (c.name.clone(), tilde(&c.folder)))
            .unwrap_or_else(|| ("".into(), "".into()));
        let group = channel
            .as_ref()
            .and_then(|c| self.ws.group(&c.group_id))
            .map(|g| g.name.clone());
        let messages: Vec<Message> = channel
            .as_ref()
            .map(|c| self.ws.messages(&Place::Channel(c.id.clone())).to_vec())
            .unwrap_or_default();
        // A task's card shows once, on the newest message about it.
        let mut last_about = std::collections::HashMap::new();
        for (i, m) in messages.iter().enumerate() {
            if let Some(t) = &m.task_id {
                last_about.insert(t.clone(), i);
            }
        }
        let mut feed = div().flex().flex_col().gap(px(16.)).px(px(24.)).py(px(16.));
        for (i, m) in messages.iter().enumerate() {
            let card = m
                .task_id
                .as_ref()
                .is_some_and(|t| last_about.get(t) == Some(&i));
            feed = feed.child(self.render_message(i, m, card, cx));
        }
        if messages.is_empty() {
            feed = feed.child(
                div()
                    .text_sm()
                    .text_color(t.muted)
                    .child("Nothing here yet. Ask below: small things get an answer here, bigger work becomes a task. Type /task to start one at once, or /new for a fresh chat."),
            );
        }
        let offline = self.client_offline();
        // The coordinator's own hoocode session, for a look in the TUI.
        let session = channel
            .as_ref()
            .and_then(|c| c.session.as_ref())
            .map(|s| s.open_command());
        let copied = self.channel_copied;
        div()
            .flex_1()
            .min_w(px(320.))
            .h_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            // The band: the window's handle, with the pane toggles at its ends.
            .child(
                div()
                    .id("channel-band")
                    .h(px(BAND))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(self.band_left(Pane::Channel, 16.))
                    .pr(self.band_right(Pane::Channel, 12.))
                    .border_b_1()
                    .border_color(t.border)
                    .map(chrome::drag_window)
                    .when(!self.show_sidebar, |d| d.child(self.sidebar_toggle(cx)))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(6.))
                            .items_baseline()
                            .when_some(group, |d, g| {
                                d.child(div().text_sm().text_color(t.muted).child(format!("{g} /")))
                            })
                            .child(
                                div()
                                    .text_color(t.text)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(t.muted)
                            .font_family(mono())
                            .truncate()
                            .child(folder),
                    )
                    .when(self.right_pane == Pane::Channel, |d| {
                        d.child(self.task_toggle(cx))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .id("feed")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.feed_scroll)
                            .child(feed),
                    )
                    .child(chrome::scroll_thumb(
                        "feed-thumb",
                        self.feed_scroll.clone(),
                        t,
                    )),
            )
            .child(
                div().px(px(24.)).pb(px(16.)).pt(px(8.)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .min_h(px(44.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.surface)
                        .text_sm()
                        .text_color(t.text)
                        .child(self.composer.clone())
                        .child(self.button(
                            "send",
                            if offline { "Offline" } else { "Send" },
                            OptionStyle::Primary,
                            cx,
                            |this, _, cx| this.send_ask(cx),
                        )),
                ),
            )
            .when_some(session, |d, cmd| {
                d.child(
                    div()
                        .id("channel-session")
                        .px(px(24.))
                        .pb(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .font_family(mono())
                                .text_color(t.muted)
                                .child(format!("Channel session: $ {cmd}")),
                        )
                        .child(
                            div()
                                .id("copy-channel-session")
                                .text_xs()
                                .text_color(t.accent)
                                .cursor_pointer()
                                .child(if copied { "Copied" } else { "Copy" })
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(cmd.clone()));
                                    this.channel_copied = true;
                                    cx.notify();
                                })),
                        ),
                )
            })
    }

    fn render_ask(&self, task: &Task, ask: &Ask, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let mut buttons = div().flex().flex_wrap().gap(px(8.));
        for o in &ask.options {
            let (tid, aid, oid) = (task.id.clone(), ask.id.clone(), o.id.clone());
            buttons = buttons.child(self.button(
                SharedString::from(format!("opt-{}", o.id)),
                o.label.clone(),
                o.style,
                cx,
                move |this, _, _| {
                    this.send(ClientMessage::Answer {
                        task_id: tid.clone(),
                        ask_id: aid.clone(),
                        option_id: oid.clone(),
                    })
                },
            ));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.amber)
            .bg(t.amber_soft)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .child(ask.question.clone()),
            )
            .when(!ask.detail.is_empty(), |d| {
                d.child(
                    div()
                        .p(px(8.))
                        .rounded(px(6.))
                        .bg(t.bg)
                        .text_xs()
                        .font_family(mono())
                        .text_color(t.text)
                        .child(ask.detail.clone()),
                )
            })
            .child(buttons)
    }

    fn render_task(&self, task: &Task, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let thread: Vec<Message> = self.ws.messages(&Place::Task(task.id.clone())).to_vec();
        let mut list = div().flex().flex_col().gap(px(12.));
        for (i, m) in thread.iter().enumerate() {
            list = list.child(self.render_message(1_000_000 + i, m, false, cx));
        }
        let session = task.session.as_ref().map(|s| s.open_command());
        let copied = self.copied;
        let (stop_id, done_id) = (task.id.clone(), task.id.clone());
        // Close folds a task away (stopping it first if it still runs); Reopen brings it back.
        let closed = task.closed;
        let wide = !self.show_channel;
        div()
            .when(wide, |d| d.flex_1())
            .when(!wide, |d| d.w(px(420.)).flex_none())
            .h_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .border_l_1()
            .border_color(t.border)
            .child(
                div()
                    .pb(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .id("task-band")
                            .h(px(BAND))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .pl(self.band_left(Pane::Task, 20.))
                            .pr(self.band_right(Pane::Task, 12.))
                            .map(chrome::drag_window)
                            .when(self.left_pane == Pane::Task, |d| {
                                d.child(self.sidebar_toggle(cx))
                            })
                            .child(dot(
                                state_color(t, task.state),
                                task.state != TaskState::Done,
                            ))
                            .child(
                                div()
                                    .id("task-title")
                                    .flex_1()
                                    .min_w_0()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text)
                                    // One line in the band; the whole title shows on hover.
                                    .truncate()
                                    .tooltip({
                                        let title = task.title.clone();
                                        move |_, cx| cx.new(|_| Tip(title.clone())).into()
                                    })
                                    .child(task.title.clone()),
                            )
                            .child(self.task_toggle(cx)),
                    )
                    .child(
                        div()
                            .px(px(20.))
                            .text_xs()
                            .text_color(state_color(t, task.state))
                            .child(task.state.label()),
                    )
                    .when(!task.summary.is_empty(), |d| {
                        d.child(
                            div()
                                .px(px(20.))
                                .text_sm()
                                .text_color(t.muted)
                                .child(task.summary.clone()),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(chrome::scroll_thumb(
                        "thread-thumb",
                        self.thread_scroll.clone(),
                        t,
                    ))
                    .child(
                        div()
                            .id("thread")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.thread_scroll)
                            .child(
                                div()
                                    .px(px(20.))
                                    .py(px(16.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(16.))
                                    .when_some(task.ask.clone(), |d, ask| {
                                        d.child(self.render_ask(task, &ask, cx))
                                    })
                                    .child(list),
                            ),
                    ),
            )
            .child(
                div()
                    .px(px(20.))
                    .pt(px(8.))
                    .pb(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(12.))
                            .min_h(px(44.))
                            .rounded(px(10.))
                            .border_1()
                            .border_color(t.border)
                            .bg(t.surface)
                            .text_sm()
                            .text_color(t.text)
                            .child(self.reply.clone())
                            .child(self.button(
                                "reply",
                                "Reply",
                                OptionStyle::Default,
                                cx,
                                |this, _, cx| this.send_reply(cx),
                            )),
                    )
                    .child(div().flex().gap(px(8.)).map(|d| {
                        d.child(self.button(
                            "close",
                            if closed { "Reopen" } else { "Close" },
                            OptionStyle::Default,
                            cx,
                            move |this, _, _| {
                                let task_id = done_id.clone();
                                this.send(if closed {
                                    ClientMessage::Reopen { task_id }
                                } else {
                                    ClientMessage::Close { task_id }
                                })
                            },
                        ))
                        .when(
                            task.state == TaskState::Working || task.state == TaskState::NeedsYou,
                            |d| {
                                d.child(self.button(
                                    "stop",
                                    "Stop",
                                    OptionStyle::Danger,
                                    cx,
                                    move |this, _, _| {
                                        this.send(ClientMessage::Stop {
                                            task_id: stop_id.clone(),
                                        })
                                    },
                                ))
                            },
                        )
                    })),
            )
            .child(
                div()
                    .px(px(20.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(t.border)
                    .bg(t.panel)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .font_family(mono())
                            .text_color(t.muted)
                            .child(match &session {
                                Some(c) => format!("$ {c}"),
                                None => "No session yet".into(),
                            }),
                    )
                    .when_some(session, |d, cmd| {
                        d.child(
                            div()
                                .id("copy-session")
                                .text_xs()
                                .text_color(t.accent)
                                .cursor_pointer()
                                .child(if copied { "Copied" } else { "Copy" })
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(cmd.clone()));
                                    this.copied = true;
                                    cx.notify();
                                })),
                        )
                    }),
            )
    }

    fn render_pairing(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.bg)
            .child(
                div()
                    .w(px(460.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).text_color(t.text).child("Pair with your laptop"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(t.muted)
                            .child("On the laptop that runs the host, run `hoomate pair` and paste the line here."),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .px(px(12.))
                            .h(px(44.))
                            .rounded(px(10.))
                            .border_1()
                            .border_color(t.border)
                            .bg(t.surface)
                            .text_sm()
                            .font_family(mono())
                            .text_color(t.text)
                            .child(self.pair_field.clone()),
                    )
                    .when_some(self.pair_error.clone(), |d, e| d.child(div().text_sm().text_color(t.red).child(e)))
                    .child(self.button("pair", "Pair", OptionStyle::Primary, cx, |this, window, cx| this.pair(window, cx))),
            )
    }
}

impl Render for Hoomate {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        window.set_rem_size(cx.global::<DeviceSettings>().rem());
        let needs_pairing = self.client.is_none()
            || (matches!(self.status, Status::Refused { .. }) && self.ws.workstation.is_none());
        let task = self.task.as_ref().and_then(|id| self.ws.task(id)).cloned();
        let (own_buttons, floating) = chrome::decorations(window);
        self.own_buttons = own_buttons;
        let show_channel = self.show_channel || task.is_none();
        self.left_pane = if self.show_sidebar {
            Pane::Sidebar
        } else if show_channel {
            Pane::Channel
        } else {
            Pane::Task
        };
        self.right_pane = if task.is_some() {
            Pane::Task
        } else {
            Pane::Channel
        };
        if !floating {
            self.edge = None;
        }
        let edge = self.edge;
        let root = div()
            .key_context("Hoomate")
            .relative()
            .size_full()
            .flex()
            .when(floating, |d| {
                d.on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, window, cx| {
                    let edge = chrome::resize_edge(e.position, window.viewport_size());
                    if edge != this.edge {
                        this.edge = edge;
                        cx.notify();
                    }
                }))
                .capture_any_mouse_down(cx.listener(
                    |this, e: &gpui::MouseDownEvent, window, cx| {
                        if e.button != gpui::MouseButton::Left {
                            return;
                        }
                        if let Some(edge) = chrome::resize_edge(e.position, window.viewport_size())
                        {
                            this.edge = Some(edge);
                            window.start_window_resize(edge);
                            cx.stop_propagation();
                        }
                    },
                ))
            })
            .when_some(edge, |d, edge| d.cursor(chrome::resize_cursor(edge)))
            .bg(t.bg)
            .text_color(t.text)
            .font_family(if cfg!(target_os = "macos") {
                ".SystemUIFont"
            } else {
                "Inter"
            })
            .on_action(cx.listener(|this, _: &OpenPalette, window, cx| {
                this.palette_open(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleFilter, _, cx| {
                this.tree.filter = match this.tree.filter {
                    Filter::All => Filter::NeedsYou,
                    Filter::NeedsYou => Filter::All,
                };
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.show_sidebar = !this.show_sidebar;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleChannel, _, cx| {
                // Hiding the channel only makes sense with a task open: the task takes its place.
                if this.task.is_some() {
                    this.show_channel = !this.show_channel;
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleTaskPane, _, cx| {
                this.toggle_task_pane(cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTask, window, cx| {
                if let Some(open) = this.task.take() {
                    this.last_task = Some(open);
                }
                this.show_channel = true;
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusTree, window, cx| {
                this.show_sidebar = true;
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusComposer, window, cx| {
                this.show_channel = true;
                let f = this.composer.focus_handle(cx);
                window.focus(&f, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusReply, window, cx| {
                if this.task.is_some() {
                    let f = this.reply.focus_handle(cx);
                    window.focus(&f, cx);
                }
                cx.notify();
            }));
        if needs_pairing {
            if self.client.is_none() && !self.pair_field.focus_handle(cx).is_focused(window) {
                let f = self.pair_field.focus_handle(cx);
                window.focus(&f, cx);
            }
            return root
                .child(self.render_pairing(cx))
                // No pane band here: a clear strip along the top moves the window.
                .child(
                    div()
                        .id("pairing-band")
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(BAND))
                        .map(chrome::drag_window),
                )
                .when(own_buttons, |d| d.child(chrome::window_controls(window, t)));
        }
        let palette_open = self.palette.open;
        root.when(self.show_sidebar, |d| d.child(self.render_sidebar(cx)))
            .when(show_channel, |d| d.child(self.render_channel(cx)))
            .when_some(task, |d, task| d.child(self.render_task(&task, cx)))
            .when(own_buttons, |d| d.child(chrome::window_controls(window, t)))
            .when(palette_open, |d| d.child(self.render_palette(cx)))
    }
}

/// A folder as people write it: the home folder as `~`.
fn tilde(folder: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && folder.starts_with(&home) => {
            format!("~{}", &folder[home.len()..])
        }
        _ => folder.to_string(),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

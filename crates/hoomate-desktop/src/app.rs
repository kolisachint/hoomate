//! The window: the sidebar tree, the open view (a channel, 🏠 Home or 🙋 Needs you), and the open
//! task.
//!
//! ```text
//! ┌ sidebar ─────────┬ channel ─────────────────────┬ task ──────────────────┐
//! │ 🖥️ laptop      ▾ │ 🌱 Garden plan  Seeds & beds │ 🙋 Pick seed kits      │
//! │ 🔍 Search     ⌘K │                              │ Needs you              │
//! │ 🏠 Home        3 │ hoomate: On it.              │ ✓ Read the plan        │
//! │ 🙋 Needs you   1 │ ┌ 🙋 Needs you · Pick seeds  │ ◉ Compare kits         │
//! │ ▾ 🗂️ Personal    │ │ 🔐 Change plan.md?         │ ○ Order                │
//! │   │ 🌱 Garden  1 │ │ [Approve] [Decline]        │ ▸ Activity · 3 steps   │
//! │   │ │ 🙋 Pick… │ └──────────────────────────────│ Reply…                 │
//! │ ⚙️ Settings   🟢 │ Active · 1   [Ask…] [Auto ▾] │ Goes to this task's …  │
//! └──────────────────┴──────────────────────────────┴────────────────────────┘
//! ```
//!
//! There is no system title bar: each pane's top row is the window's handle, with the window
//! buttons where they belong (`chrome`). The sidebar's band and the channel's header carry the
//! two toggles: the left one shows or hides the sidebar (Cmd-\), the right one the task pane
//! (Cmd-Shift-\, which reopens the task shown last). Cmd-] hides the channel (the task moves
//! left), Cmd-W or Esc closes the task, Cmd-J shows Needs you and goes back. A 📄 chip on a result
//! opens the file in Inkuno's reader in the task pane's place (`document.rs`); Esc goes back to the
//! task. Every pane scrolls on its own, with a thumb while it overflows.
//!
//! The pieces are drawn in their own files: `tree_view.rs` (the sidebar), `feed_view.rs` (the
//! channel, Home and Needs you, with their items, the Active tray and the composer) and
//! `task_view.rs` (the task). What they show is worked out in `hoomate_core::sidebar` and
//! `hoomate_core::feed`, which the iPhone app can use too.

use crate::device::zpx;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    App, ClickEvent, Context, Entity, FocusHandle, Focusable, FontWeight, KeyBinding, ScrollHandle,
    SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use hoomate_client::{Client, Event, Pairing, Status};
use hoomate_core::document::{DocState, OpenDocument};
use hoomate_core::feed::{self, AskOwner};
use hoomate_core::sidebar::{self, Move, NodeId, Open, SidebarState};
use hoomate_core::{Workspace, panes};
use hoomate_protocol::{AskMode, ClientMessage, OptionStyle, Place};

use crate::chrome::{self, BAND, LIGHTS_ROOM, PILL_ROOM};
use crate::device::DeviceSettings;
use crate::document::{self, DocumentEvent, DocumentView};
use crate::field::{Field, FieldEvent};
use crate::theme::Theme;

#[path = "attach_view.rs"]
mod attach_view;
#[path = "feed_view.rs"]
mod feed_view;
#[path = "organise_view.rs"]
mod organise_view;
#[path = "palette.rs"]
mod palette;
#[path = "task_view.rs"]
mod task_view;
#[path = "tree_view.rs"]
mod tree_view;
use attach_view::{Composer, Picked};
use organise_view::{NewChannel, NewGroup, Organise};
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
        ToggleNeedsYou,
        ToggleSidebar,
        ToggleTaskPane,
        ToggleChannel,
        GoBack,
        GoForward,
        CloseTask,
        Escape,
        FocusTree,
        FocusComposer,
        FocusReply,
        AnswerFirst,
        AnswerSecond,
        AnswerThird,
        /// ⌘+ (Ctrl +): all text one step larger, in every window.
        TextBigger,
        /// ⌘− (Ctrl −): all text one step smaller.
        TextSmaller,
        /// ⌘0 (Ctrl 0): text back to the size chosen in Appearance.
        TextNormal,
        Quit
    ]
);

/// ⌘+, ⌘− and ⌘0: the text size of every window, kept on this machine.
pub fn zoom_text(cx: &mut App, change: fn(f32) -> f32) {
    DeviceSettings::update(cx, |d| {
        let next = change(d.zoom());
        d.set_zoom(next);
    });
}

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
        KeyBinding::new("escape", Escape, tree),
        KeyBinding::new("1", AnswerFirst, tree),
        KeyBinding::new("2", AnswerSecond, tree),
        KeyBinding::new("3", AnswerThird, tree),
        KeyBinding::new(w("cmd-j", "ctrl-j"), ToggleNeedsYou, app),
        KeyBinding::new(w("cmd-\\", "ctrl-\\"), ToggleSidebar, app),
        KeyBinding::new(w("cmd-shift-\\", "ctrl-shift-\\"), ToggleTaskPane, app),
        KeyBinding::new(w("cmd-alt-\\", "ctrl-alt-\\"), ToggleChannel, app),
        KeyBinding::new(w("cmd-[", "alt-left"), GoBack, app),
        KeyBinding::new(w("cmd-]", "alt-right"), GoForward, app),
        KeyBinding::new(w("cmd-1", "ctrl-1"), FocusTree, app),
        KeyBinding::new(w("cmd-n", "ctrl-n"), FocusComposer, app),
        KeyBinding::new(w("cmd-shift-n", "ctrl-shift-n"), NewChannel, app),
        KeyBinding::new(w("cmd-r", "ctrl-r"), FocusReply, app),
        KeyBinding::new(w("cmd-w", "ctrl-w"), CloseTask, app),
        KeyBinding::new(w("cmd-q", "ctrl-q"), Quit, None),
        // Text size: everywhere, so the Settings window follows too (a picture in the viewer
        // takes these keys first).
        KeyBinding::new(w("cmd-=", "ctrl-="), TextBigger, None),
        KeyBinding::new(w("cmd-+", "ctrl-+"), TextBigger, None),
        KeyBinding::new(w("cmd-shift-=", "ctrl-shift-="), TextBigger, None),
        KeyBinding::new(w("cmd--", "ctrl--"), TextSmaller, None),
        KeyBinding::new(w("cmd-0", "ctrl-0"), TextNormal, None),
    ]
    .into_iter()
    .chain(palette::bindings())
    .collect()
}

/// A place Back and Forward return to: the middle pane's view and the open task, if any.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Spot {
    view: View,
    task: Option<String>,
}

/// A place is gone when its channel is archived or its task closed away.
fn spot_is_live(ws: &Workspace, p: &Spot) -> bool {
    let view = match &p.view {
        View::Channel(c) => ws.is_live(c),
        View::Home | View::NeedsYou | View::Files => true,
    };
    view && p.task.as_ref().is_none_or(|t| ws.task(t).is_some())
}

/// What the middle pane shows.
#[derive(Clone, PartialEq, Eq, Debug)]
enum View {
    /// The home channel's feed, with every channel's asks and results.
    Home,
    /// Every ask that waits, from every channel.
    NeedsYou,
    /// Every file sent and made, with where it came from.
    Files,
    Channel(String),
}

/// Which pane edge is being dragged, where the drag began and the pane's width then.
#[derive(Clone, Copy)]
struct PaneDrag {
    edge: PaneEdge,
    start_x: f32,
    start_w: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaneEdge {
    /// The sidebar's right edge.
    Sidebar,
    /// The task or file pane's left edge.
    SidePane,
}

pub struct Hoomate {
    theme: Theme,
    client: Option<Client>,
    ws: Workspace,
    status: Status,
    side: SidebarState,
    view: View,
    /// The view Cmd-J goes back to from Needs you.
    back: Option<View>,
    /// Back and Forward (⌘[ and ⌘]) through the places seen.
    history: hoomate_core::nav::History<Spot>,
    task: Option<String>,
    /// A result file open in the viewer, in the task pane's place.
    document: Option<Entity<DocumentView>>,
    /// Answers to documents this window opened, from the client's thread, for `poll`.
    inbox: Arc<Mutex<Vec<Event>>>,
    show_sidebar: bool,
    show_channel: bool,
    /// The side panes' widths for this frame, from the saved ones and the window's room
    /// (`hoomate_core::panes`).
    sidebar_w: f32,
    pane_w: f32,
    /// A pane edge the person is dragging, and the width it has reached.
    pane_drag: Option<PaneDrag>,
    drag_width: Option<u16>,
    /// This frame has the task or file pane beside the channel.
    pane_beside: bool,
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
    /// The composer's override for the next ask; back to Auto once sent.
    mode: AskMode,
    /// The override menu beside Send is open.
    mode_menu: bool,
    /// The task the next ask goes to ("↳ to …"), set by an item's Reply.
    reply_to: Option<String>,
    /// Activity blocks of the task view that are unfolded, by their first line's id.
    unfolded: HashSet<String>,
    /// Approval asks whose raw detail is shown ("Show details ›"), by ask id.
    details_open: HashSet<String>,
    /// The task shown last, which the task pane's toggle opens again.
    last_task: Option<String>,
    /// Settings › General › On open, show is applied once, with the first snapshot.
    started: bool,
    /// The resize edge under the pointer (a floating Linux window).
    edge: Option<gpui::ResizeEdge>,
    /// Set at each frame: the pane at the window's top left (it leaves the traffic lights room on
    /// macOS), the one at the top right (it leaves the window buttons room where the app draws
    /// them), and whether the app draws them.
    left_pane: Pane,
    right_pane: Pane,
    own_buttons: bool,
    /// The sidebar's menus, rename, emoji picker and New channel and New group sheets.
    org: Organise,
    /// Files picked in the composers, not yet sent.
    picked: Picked,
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
        let composer = cx.new(|cx| Field::new("", theme, cx).placeholder("Ask the channel agent…"));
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
                FieldEvent::Cancel => {
                    this.mode_menu = false;
                    window.focus(&this.focus, cx);
                }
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
            this.side.hide_tasks = !cx.global::<DeviceSettings>().show_tasks_in_sidebar;
            cx.notify();
        })
        .detach();

        let org = Organise::new(theme, window, cx);
        let mut this = Hoomate {
            theme,
            client: None,
            ws: Workspace::default(),
            status: Status::Connecting,
            side: SidebarState {
                selected: Some(NodeId::Home),
                hide_tasks: !cx.global::<DeviceSettings>().show_tasks_in_sidebar,
                ..SidebarState::default()
            },
            view: View::Home,
            back: None,
            history: Default::default(),
            task: None,
            document: None,
            inbox: Arc::default(),
            show_sidebar: true,
            show_channel: true,
            sidebar_w: f32::from(panes::SIDEBAR.default),
            pane_w: f32::from(panes::SIDE_PANE.default),
            pane_drag: None,
            drag_width: None,
            pane_beside: false,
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
            mode: AskMode::Auto,
            mode_menu: false,
            reply_to: None,
            unfolded: HashSet::new(),
            details_open: HashSet::new(),
            picked: Picked::default(),
            last_task: None,
            started: false,
            edge: None,
            left_pane: Pane::Sidebar,
            right_pane: Pane::Channel,
            own_buttons: false,
            org,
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
        let [rename, name, description, emoji] = self.org.fields();
        for f in [
            &self.composer,
            &self.reply,
            &self.pair_field,
            &self.palette_field,
            rename,
            name,
            description,
            emoji,
        ] {
            f.update(cx, |f, cx| f.set_theme(theme, cx));
        }
        if let Some(view) = &self.document {
            view.update(cx, |v, cx| v.set_theme(theme, cx));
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
        let inbox = self.inbox.clone();
        let settings = crate::settings::listener();
        self.client = Some(Client::start(
            p,
            format!("hoomate-desktop {} ({os})", env!("CARGO_PKG_VERSION")),
            Box::new(move |e| {
                // Answers to a document this window opened wait here for `poll`; the Settings
                // window keeps what it needs of the rest.
                if matches!(e, Event::Document { .. } | Event::DocumentRefused { .. }) {
                    if let Ok(mut inbox) = inbox.lock() {
                        inbox.push(e);
                    }
                } else {
                    settings(e);
                }
            }),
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
        self.answer_documents(cx);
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
                let feed = self.feed_len(&ws) != self.feed_len(&self.ws);
                let thread = self
                    .task
                    .clone()
                    .map(Place::Task)
                    .is_some_and(|p| ws.messages(&p).len() != self.ws.messages(&p).len());
                let notify = &cx.global::<DeviceSettings>().notify;
                crate::notify::show(crate::notify::notices(
                    &self.ws,
                    &ws,
                    notify,
                    crate::notify::local_minute(),
                ));
                self.org.set_shape(&ws);
                self.ws = ws;
                if feed {
                    self.feed_scroll.scroll_to_bottom();
                }
                if thread {
                    self.thread_scroll.scroll_to_bottom();
                }
                changed = true;
            }
        }
        if self.org.take_refusals() {
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// How many lines the open view's feed has, to follow it as it grows.
    fn feed_len(&self, ws: &Workspace) -> usize {
        match &self.view {
            View::Home => feed::home(ws).len(),
            View::NeedsYou => feed::needs_you(ws).len(),
            View::Files => 0,
            View::Channel(c) => ws.messages(&Place::Channel(c.clone())).len(),
        }
    }

    fn send(&self, m: ClientMessage) {
        if let Some(c) = &self.client {
            let _ = c.send(&m);
        }
    }

    /// The channel the composer asks in: the open channel, or the home channel on Home.
    fn composer_channel(&self) -> Option<String> {
        match &self.view {
            View::Home => self.ws.home().map(|c| c.id.clone()),
            View::NeedsYou | View::Files => None,
            View::Channel(c) => Some(c.clone()),
        }
    }

    fn send_ask(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.composer_channel() else {
            return;
        };
        let empty = self.composer.read(cx).text().trim().is_empty();
        if (empty && self.picked.channel.is_empty()) || self.client_offline() {
            return;
        }
        let Some(attachments) = self.picked.take(Composer::Channel) else {
            cx.notify();
            return;
        };
        let text = self.composer.update(cx, |f, cx| f.take(cx));
        let task_id = self.reply_to.take();
        // A message passed on to a task needs no override: the task already exists.
        let mode = if task_id.is_some() {
            AskMode::Auto
        } else {
            self.mode
        };
        self.send(ClientMessage::Ask {
            attachments,
            channel_id: channel,
            text,
            task_id,
            mode,
        });
        self.mode = AskMode::Auto;
        self.mode_menu = false;
        self.feed_scroll.scroll_to_bottom();
        cx.notify();
    }

    fn send_reply(&mut self, cx: &mut Context<Self>) {
        let Some(task) = self.task.clone() else {
            return;
        };
        let empty = self.reply.read(cx).text().trim().is_empty();
        if (empty && self.picked.task.is_empty()) || self.client_offline() {
            return;
        }
        let Some(attachments) = self.picked.take(Composer::Task) else {
            cx.notify();
            return;
        };
        let text = self.reply.update(cx, |f, cx| f.take(cx));
        self.send(ClientMessage::Reply {
            attachments,
            task_id: task,
            text,
        });
        self.thread_scroll.scroll_to_bottom();
    }

    fn client_offline(&self) -> bool {
        !matches!(self.status, Status::Connected { .. })
    }

    /// Presses an option of an ask, wherever it shows.
    fn answer(&self, owner: &AskOwner, ask_id: &str, option_id: &str) {
        self.send(match owner {
            AskOwner::Task(t) => ClientMessage::Answer {
                task_id: t.clone(),
                ask_id: ask_id.into(),
                option_id: option_id.into(),
            },
            AskOwner::Channel(c) => ClientMessage::AnswerChannel {
                channel_id: c.clone(),
                ask_id: ask_id.into(),
                option_id: option_id.into(),
            },
        });
    }

    /// The keys 1, 2 and 3: the open task's ask, else the oldest that waits in the view.
    fn answer_key(&mut self, n: usize, cx: &mut Context<Self>) {
        let entries = self.entries();
        let Some((owner, ask)) = feed::open_ask(&self.ws, self.task.as_deref(), &entries) else {
            return;
        };
        if let Some(o) = ask.options.get(n) {
            self.answer(&owner, &ask.id, &o.id);
        }
        cx.notify();
    }

    /// The open view's feed.
    fn entries(&self) -> Vec<feed::Entry<'_>> {
        match &self.view {
            View::Home => feed::home(&self.ws),
            View::NeedsYou => feed::needs_you(&self.ws),
            View::Files => Vec::new(),
            View::Channel(c) => feed::channel(&self.ws, c),
        }
    }

    // ---- moving around ------------------------------------------------------------------

    /// Up and Down: with a task open, the next or previous task (its row follows); else the
    /// sidebar's rows.
    fn step(&mut self, m: Move, cx: &mut Context<Self>) {
        if let (Some(task), Move::Up | Move::Down) = (self.task.clone(), m)
            && let Some(next) = sidebar::next_task(&self.ws, &self.side, &task, m == Move::Down)
        {
            self.open_task(next, true);
        } else {
            sidebar::step(&self.ws, &mut self.side, m);
        }
        // Keep the selected row in view: the tree's rows are the scrolled element's children.
        if let Some(i) = sidebar::rows(&self.ws, &self.side)
            .iter()
            .position(|r| r.selected)
        {
            self.tree_scroll.scroll_to_item(i);
        }
        cx.notify();
    }

    /// The view a channel shows in: Home for the home channel.
    fn view_of(&self, channel: &str) -> View {
        if self.ws.home().is_some_and(|h| h.id == channel) {
            View::Home
        } else {
            View::Channel(channel.to_string())
        }
    }

    fn show_view(&mut self, v: View) {
        if self.view != v {
            if let Some(open) = self.task.take() {
                self.last_task = Some(open);
            }
            self.document = None;
            self.reply_to = None;
            self.mode_menu = false;
        }
        self.side.selected = Some(match &v {
            View::Home => NodeId::Home,
            View::NeedsYou => NodeId::NeedsYou,
            View::Files => NodeId::Files,
            View::Channel(c) => NodeId::Channel(c.clone()),
        });
        if v != View::NeedsYou {
            self.back = None;
        }
        self.view = v;
        self.show_channel = true;
        self.feed_scroll.scroll_to_bottom();
    }

    /// ⌘[ and ⌘]: the place before, or the one Back left. A place whose channel or task is gone
    /// is passed over.
    fn go(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ws = &self.ws;
        let live = |p: &Spot| spot_is_live(ws, p);
        let next = if forward {
            self.history.forward(live)
        } else {
            self.history.back(live)
        };
        if let Some(place) = next {
            if place.view != self.view {
                let from = self.view.clone();
                self.show_view(place.view.clone());
                // Cmd-J from a Needs you reached this way goes back to where you were.
                if place.view == View::NeedsYou {
                    self.back = Some(from);
                }
            }
            match place.task {
                Some(task) => self.open_task(task, false),
                None => {
                    self.document = None;
                    if let Some(open) = self.task.take() {
                        self.last_task = Some(open);
                    }
                    self.show_channel = true;
                }
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// ‹ › in the header of the pane on the left of the window's middle: the channel's, or the
    /// task's or file's while the channel is hidden.
    fn go_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_none()
            .flex()
            .child(self.go_button(false, cx))
            .child(self.go_button(true, cx))
    }

    fn go_button(&self, forward: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let can = if forward {
            self.history.can_go_forward()
        } else {
            self.history.can_go_back()
        };
        let mac = cfg!(target_os = "macos");
        let (id, icon, tip) = match (forward, mac) {
            (false, true) => ("go-back", "back.svg", "Back  ⌘["),
            (false, false) => ("go-back", "back.svg", "Back  Alt+←"),
            (true, true) => ("go-forward", "forward.svg", "Forward  ⌘]"),
            (true, false) => ("go-forward", "forward.svg", "Forward  Alt+→"),
        };
        chrome::icon_button(id, icon, false, tip, self.theme)
            .when(!can, |d| d.opacity(0.35))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| this.go(forward, window, cx)),
            )
    }

    /// Cmd-J: Needs you, and back to where you were.
    fn toggle_needs_you(&mut self, cx: &mut Context<Self>) {
        if self.view == View::NeedsYou {
            let back = self.back.take().unwrap_or(View::Home);
            self.show_view(back);
        } else {
            let here = self.view.clone();
            self.show_view(View::NeedsYou);
            self.back = Some(here);
        }
        cx.notify();
    }

    /// The task pane's toggle: closes the open task, or opens again the one shown last (else
    /// the newest task of the view's channel that needs you, else its newest).
    fn toggle_task_pane(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.task.take() {
            self.last_task = Some(open);
            self.show_channel = true;
        } else if let Some(task) = self.task_to_reopen() {
            self.open_task(task, false);
        }
        cx.notify();
    }

    fn task_to_reopen(&self) -> Option<String> {
        if let Some(t) = self.last_task.as_ref().and_then(|id| self.ws.task(id))
            && (self.view == View::NeedsYou
                || Some(&t.channel_id) == self.composer_channel().as_ref())
        {
            return Some(t.id.clone());
        }
        let channel = self.composer_channel()?;
        self.ws
            .tasks_in(&channel)
            .max_by_key(|t| {
                (
                    t.state == hoomate_protocol::TaskState::NeedsYou,
                    t.updated_at,
                )
            })
            .map(|t| t.id.clone())
    }

    /// Opens a task in the task view. From the sidebar (`follow`) the middle pane moves to the
    /// task's channel; from an item in Home or Needs you it stays.
    fn open_task(&mut self, task: String, follow: bool) {
        let Some(channel) = self.ws.task(&task).map(|t| t.channel_id.clone()) else {
            return;
        };
        if follow {
            let v = self.view_of(&channel);
            if v != self.view {
                self.show_view(v);
            }
        }
        self.side.selected = Some(NodeId::Task(task.clone()));
        // Another task, or the same one picked again: the viewer gives way to it.
        self.document = None;
        self.task = Some(task);
        self.thread_scroll.scroll_to_bottom();
    }

    fn opened(&mut self, open: Open, cx: &mut Context<Self>) {
        match open {
            Open::Home => self.show_view(View::Home),
            Open::NeedsYou => {
                if self.view != View::NeedsYou {
                    self.toggle_needs_you(cx);
                }
            }
            Open::Channel(c) => {
                let v = self.view_of(&c);
                self.show_view(v);
            }
            Open::Files => self.show_view(View::Files),
            Open::Task { task, .. } => self.open_task(task, true),
            Open::Nothing => {}
        }
        cx.notify();
    }

    /// Opens a result file in the viewer, in the task pane's place. With `task`, that task opens
    /// under it, so Esc goes back to the task the file came from.
    fn open_document(
        &mut self,
        channel: String,
        task: Option<String>,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(task) = task {
            // The viewer stays open (with its mode and outline) while its task opens under it.
            let view = self.document.take();
            self.open_task(task, false);
            self.document = view;
        }
        let mut doc = OpenDocument::new(&channel, &path);
        let sent = self
            .client
            .as_ref()
            .map(|c| c.open_document(&channel, &path));
        if !matches!(sent, Some(Ok(()))) {
            doc.state = DocState::Refused {
                reason: "hoomate is not connected to the host right now".into(),
            };
        }
        match &self.document {
            Some(view) => view.update(cx, |v, cx| v.open(doc, cx)),
            None => {
                let theme = self.theme;
                let view = cx.new(|cx| DocumentView::new(doc, theme, cx));
                cx.subscribe_in(
                    &view,
                    window,
                    |this, _, e: &DocumentEvent, window, cx| match e {
                        DocumentEvent::Close => this.close_document(window, cx),
                    },
                )
                .detach();
                self.document = Some(view);
            }
        }
        if let Some(view) = &self.document {
            let f = view.read(cx).text_focus(cx);
            window.focus(&f, cx);
        }
        cx.notify();
    }

    /// "More" on a short reply: the whole reply in the viewer, read as Markdown (nothing to ask
    /// the host for: the words are here).
    fn show_full_reply(
        &mut self,
        channel: String,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut doc = OpenDocument::new(&channel, "Reply.md");
        doc.state = DocState::Ready { text };
        match &self.document {
            Some(view) => view.update(cx, |v, cx| v.open(doc, cx)),
            None => {
                let theme = self.theme;
                let view = cx.new(|cx| DocumentView::new(doc, theme, cx));
                cx.subscribe_in(
                    &view,
                    window,
                    |this, _, e: &DocumentEvent, window, cx| match e {
                        DocumentEvent::Close => this.close_document(window, cx),
                    },
                )
                .detach();
                self.document = Some(view);
            }
        }
        if let Some(view) = &self.document {
            let f = view.read(cx).text_focus(cx);
            window.focus(&f, cx);
        }
        cx.notify();
    }

    fn close_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.document = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Gives the open document the host's answer (its text, or why it could not be read).
    fn answer_documents(&mut self, cx: &mut Context<Self>) {
        let events = match self.inbox.lock() {
            Ok(mut inbox) => std::mem::take(&mut *inbox),
            Err(_) => return,
        };
        let Some(view) = &self.document else {
            return;
        };
        for e in events {
            let (channel_id, path, state) = match e {
                Event::Document {
                    channel_id,
                    path,
                    text,
                    picture,
                } => {
                    let state = if picture.is_empty() {
                        DocState::Ready { text }
                    } else {
                        DocState::Picture { bytes: picture }
                    };
                    (channel_id, path, state)
                }
                Event::DocumentRefused {
                    channel_id,
                    path,
                    reason,
                } => (channel_id, path, DocState::Refused { reason }),
                _ => continue,
            };
            view.update(cx, |v, cx| {
                if v.doc.is(&channel_id, &path) {
                    v.answer(state, cx);
                }
            });
        }
    }

    /// The viewer in the task pane's place: 📄 and the file name, Read · Live · Source, the
    /// outline, Copy Markdown and Back (Esc), as in the v2 prototype.
    fn render_document(
        &self,
        view: Entity<DocumentView>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let (name, outline, copied, ready) = {
            let v = view.read(cx);
            (
                v.doc.name(),
                v.outline,
                v.copied,
                matches!(v.doc.state, DocState::Ready { .. }),
            )
        };
        let wide = !self.show_channel;
        let (outline_view, copy_view, close_view) = (view.clone(), view.clone(), view.clone());
        let full = !self.show_channel;
        div()
            .when(wide, |d| d.flex_1())
            // The task pane's width: the viewer takes its place.
            .when(!wide, |d| d.w(px(self.pane_w)).flex_none())
            .h_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .border_l_1()
            .border_color(t.border)
            .child(
                div()
                    .id("document-band")
                    .h(zpx(BAND))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(zpx(6.))
                    .pl(self.band_left(Pane::Task, 14.))
                    .pr(self.band_right(Pane::Task, 10.))
                    .border_b_1()
                    .border_color(t.border)
                    .map(chrome::drag_window)
                    .when(self.left_pane == Pane::Task, |d| {
                        d.child(self.sidebar_toggle(cx))
                    })
                    .when(wide, |d| d.child(self.go_buttons(cx)))
                    .child(div().flex_none().child("📄"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .when(ready, |d| d.child(document::modes(&view, t, cx)))
                    .child(
                        chrome::icon_button(
                            "doc-outline",
                            "sidebar-left.svg",
                            outline,
                            "Outline",
                            t,
                        )
                        .on_click(move |_, _, cx| {
                            outline_view.update(cx, |v, cx| v.toggle_outline(cx));
                        }),
                    )
                    .child(
                        chrome::icon_button(
                            "doc-copy",
                            if copied { "check.svg" } else { "copy.svg" },
                            false,
                            "Copy Markdown",
                            t,
                        )
                        .on_click(move |_, _, cx| {
                            copy_view.update(cx, |v, cx| {
                                v.copy(cx);
                            });
                        }),
                    )
                    .child(
                        chrome::icon_button(
                            "doc-full",
                            if full { "shrink.svg" } else { "expand.svg" },
                            full,
                            if full {
                                "Back to the side"
                            } else {
                                "Full size"
                            },
                            t,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.show_channel = !this.show_channel;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        chrome::icon_button("doc-close", "close.svg", false, "Back (Esc)", t)
                            .on_click(move |_, _, cx| {
                                close_view.update(cx, |_, cx| cx.emit(DocumentEvent::Close));
                            }),
                    ),
            )
            .child(view)
    }

    fn close_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.document = None;
        if let Some(open) = self.task.take() {
            self.last_task = Some(open);
        }
        self.show_channel = true;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Esc: a menu or sheet first, then the document, then the task.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.org.is_open() {
            self.organise_close(window, cx);
        } else if self.mode_menu {
            self.mode_menu = false;
            cx.notify();
        } else if self.document.is_some() {
            self.close_document(window, cx);
        } else {
            self.close_task(window, cx);
        }
    }

    /// Makes `el` the keyboard's home: the tree's keys and the answer keys act while it has
    /// focus. The tree has it; with the sidebar hidden the feed takes it.
    fn keyboard_home(
        &self,
        el: Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        el.key_context("Tree")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Up, _, cx| this.step(Move::Up, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.step(Move::Down, cx)))
            .on_action(cx.listener(|this, _: &Fold, _, cx| this.step(Move::Left, cx)))
            .on_action(cx.listener(|this, _: &Unfold, _, cx| this.step(Move::Right, cx)))
            .on_action(cx.listener(|this, _: &First, _, cx| this.step(Move::First, cx)))
            .on_action(cx.listener(|this, _: &Last, _, cx| this.step(Move::Last, cx)))
            .on_action(cx.listener(|this, _: &OpenRow, _, cx| {
                let open = sidebar::open(&this.ws, &mut this.side);
                this.opened(open, cx);
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.escape(window, cx)))
            .on_action(cx.listener(|this, _: &AnswerFirst, _, cx| this.answer_key(0, cx)))
            .on_action(cx.listener(|this, _: &AnswerSecond, _, cx| this.answer_key(1, cx)))
            .on_action(cx.listener(|this, _: &AnswerThird, _, cx| this.answer_key(2, cx)))
    }

    /// Left padding of a pane's top row: the traffic lights' room where it is the top-left pane
    /// on macOS.
    fn band_left(&self, pane: Pane, normal: f32) -> gpui::Pixels {
        if cfg!(target_os = "macos") && self.left_pane == pane {
            px(LIGHTS_ROOM)
        } else {
            zpx(normal)
        }
    }

    /// Right padding of a pane's top row: the window buttons' room where the app draws them and
    /// it is the top-right pane.
    fn band_right(&self, pane: Pane, normal: f32) -> gpui::Pixels {
        if self.own_buttons && self.right_pane == pane {
            zpx(PILL_ROOM)
        } else {
            zpx(normal)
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

    /// × at the right of the task band: hides the task pane, like ⇧⌘\.
    fn task_close_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        chrome::icon_button(
            "close-task-pane",
            "close.svg",
            false,
            if cfg!(target_os = "macos") {
                "Close pane  ⇧⌘\\"
            } else {
                "Close pane  Ctrl+Shift+\\"
            },
            self.theme,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_task_pane(cx)))
    }

    fn button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        style: OptionStyle,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<gpui::Div> {
        let t = self.theme;
        let (bg, fg, border) = match style {
            OptionStyle::Primary => (t.accent, t.on_accent, t.accent),
            OptionStyle::Default => (t.bg, t.text, t.border),
            OptionStyle::Danger => (t.bg, t.red, t.border),
        };
        div()
            .id(id.into())
            .h(zpx(30.))
            .px(zpx(12.))
            .flex()
            .flex_none()
            .items_center()
            .gap(zpx(6.))
            .rounded(zpx(6.))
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

    /// A quiet text link, such as "↩ Reply" or "Details ›".
    fn link(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<gpui::Div> {
        let t = self.theme;
        div()
            .id(id.into())
            .text_xs()
            .text_color(t.muted)
            .cursor_pointer()
            .hover(|s| s.text_color(t.text))
            .child(label.into())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                on(this, window, cx);
                cx.notify();
            }))
    }
}

impl Focusable for Hoomate {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub(crate) fn mono() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    }
}

impl Hoomate {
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
                    .w(zpx(460.))
                    .flex()
                    .flex_col()
                    .gap(zpx(12.))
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
                            .px(zpx(12.))
                            .h(zpx(44.))
                            .rounded(zpx(10.))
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
        // A task that went away (or a view's channel) closes quietly.
        if self
            .task
            .as_ref()
            .is_some_and(|id| self.ws.task(id).is_none())
            && self.ws.rev > 0
        {
            self.task = None;
        }
        // On open, show: once, when the first snapshot is in.
        if !self.started && self.ws.rev > 0 {
            self.started = true;
            let d = cx.global::<DeviceSettings>();
            match hoomate_core::nav::start(&self.ws, d.open_to, d.last_channel.as_deref()) {
                hoomate_core::nav::Start::Home => {}
                hoomate_core::nav::Start::NeedsYou => self.show_view(View::NeedsYou),
                hoomate_core::nav::Start::Channel(c) => self.show_view(View::Channel(c)),
            }
        }
        // "Last channel" remembers the channel shown, on this machine.
        if let View::Channel(c) = &self.view
            && self.started
            && cx.global::<DeviceSettings>().last_channel.as_ref() != Some(c)
        {
            let c = c.clone();
            cx.defer(move |cx| DeviceSettings::update(cx, |d| d.last_channel = Some(c)));
        }
        // An archived channel leaves the view too.
        if let View::Channel(c) = &self.view
            && self.ws.rev > 0
            && !self.ws.is_live(c)
        {
            self.view = View::Home;
        }
        // Back and Forward: note the place shown, once the first snapshot is in and the view is
        // settled, and drop places that are gone so the buttons tell true.
        if self.started {
            let place = Spot {
                view: self.view.clone(),
                task: self.task.clone(),
            };
            self.history.seen(&place);
            let ws = &self.ws;
            self.history.prune(|p| spot_is_live(ws, p));
        }
        let task = self.task.as_ref().and_then(|id| self.ws.task(id)).cloned();
        // The grey hints follow the view and the task: "Message Garden plan…".
        let hint = self.composer_hint();
        self.composer
            .update(cx, |f, cx| f.set_placeholder(hint, cx));
        if let Some(task) = &task {
            let hint = hoomate_core::words::reply_hint(task);
            self.reply.update(cx, |f, cx| f.set_placeholder(hint, cx));
        }
        let (own_buttons, floating) = chrome::decorations(window);
        self.own_buttons = own_buttons;
        let document = self.document.clone();
        let show_channel = self.show_channel || (task.is_none() && document.is_none());
        self.left_pane = if self.show_sidebar {
            Pane::Sidebar
        } else if show_channel {
            Pane::Channel
        } else {
            Pane::Task
        };
        self.right_pane = if task.is_some() || document.is_some() {
            Pane::Task
        } else {
            Pane::Channel
        };
        if !floating {
            self.edge = None;
        }
        let edge = self.edge;
        self.fit_panes(
            window,
            show_channel,
            task.is_some() || document.is_some(),
            cx,
        );
        let side_pane = show_channel && (task.is_some() || document.is_some());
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
            .on_action(cx.listener(|this, _: &NewChannel, window, cx| {
                this.open_new(true, None, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewGroup, window, cx| {
                this.open_new(false, None, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleNeedsYou, _, cx| {
                this.toggle_needs_you(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.show_sidebar = !this.show_sidebar;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.go(false, window, cx)))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| this.go(true, window, cx)))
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
                this.close_task(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusTree, window, cx| {
                this.show_sidebar = true;
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusComposer, window, cx| {
                if this.view == View::NeedsYou {
                    let back = this.back.take().unwrap_or(View::Home);
                    this.show_view(back);
                }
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
                        .h(zpx(BAND))
                        .map(chrome::drag_window),
                )
                .when(own_buttons, |d| d.child(chrome::window_controls(window, t)));
        }
        let palette_open = self.palette.open;
        let organise = self.render_organise(window, cx);
        root.when(self.show_sidebar, |d| d.child(self.render_sidebar(cx)))
            .when(show_channel, |d| d.child(self.render_view(cx)))
            .map(|d| match (document, task) {
                (Some(view), _) => d.child(self.render_document(view, cx)),
                (None, Some(task)) => d.child(self.render_task(&task, cx)),
                (None, None) => d,
            })
            // The edges are drawn over the panes, so neither a band nor a scroll bar takes them.
            .when(self.show_sidebar, |d| {
                d.child(self.pane_handle(PaneEdge::Sidebar, self.sidebar_w, cx))
            })
            .when(side_pane, |d| {
                let x = f32::from(window.viewport_size().width) - self.pane_w;
                d.child(self.pane_handle(PaneEdge::SidePane, x, cx))
            })
            .when(own_buttons, |d| d.child(chrome::window_controls(window, t)))
            .when_some(organise, |d, o| d.child(o))
            .when(palette_open, |d| d.child(self.render_palette(cx)))
            .when(self.pane_drag.is_some(), |d| d.child(self.drag_cover(cx)))
    }
}

impl Hoomate {
    /// This frame's pane widths: the saved ones (or the live drag), fitted to the window so the
    /// channel between keeps room to read.
    fn fit_panes(&mut self, window: &Window, middle: bool, side: bool, cx: &mut Context<Self>) {
        let dev = cx.global::<DeviceSettings>();
        let (mut sidebar, mut pane) = (dev.sidebar_width, dev.pane_width);
        let mut first = panes::First::SidePane;
        if let Some(d) = self.pane_drag {
            let w = Some(self.sidebar_or_pane(d.edge));
            match d.edge {
                PaneEdge::Sidebar => (sidebar, first) = (w, panes::First::Sidebar),
                PaneEdge::SidePane => pane = w,
            }
        }
        self.pane_beside = side && middle;
        (self.sidebar_w, self.pane_w) = panes::fit_both(
            sidebar,
            pane,
            f32::from(window.viewport_size().width),
            self.show_sidebar,
            side && middle,
            first,
        );
    }

    /// The width a drag has reached, within the pane's limits.
    fn sidebar_or_pane(&self, edge: PaneEdge) -> u16 {
        match edge {
            PaneEdge::Sidebar => self.drag_width.unwrap_or(self.sidebar_w as u16),
            PaneEdge::SidePane => self.drag_width.unwrap_or(self.pane_w as u16),
        }
    }

    pub(crate) fn start_pane_drag(&mut self, edge: PaneEdge, x: f32) {
        let start_w = match edge {
            PaneEdge::Sidebar => self.sidebar_w,
            PaneEdge::SidePane => self.pane_w,
        };
        self.pane_drag = Some(PaneDrag {
            edge,
            start_x: x,
            start_w,
        });
        self.drag_width = None;
    }

    /// Moves the dragged edge to `x`; true when the width changed.
    fn drag_pane(&mut self, x: f32) -> bool {
        let Some(d) = self.pane_drag else {
            return false;
        };
        let dx = x - d.start_x;
        let w = Some(match d.edge {
            PaneEdge::Sidebar => panes::SIDEBAR.dragged(d.start_w, dx),
            // The right pane's edge is on its left: moving it left makes the pane wider.
            PaneEdge::SidePane => panes::SIDE_PANE.dragged(d.start_w, -dx),
        });
        let changed = w != self.drag_width;
        self.drag_width = w;
        changed
    }

    fn end_pane_drag(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.pane_drag.take() else {
            return;
        };
        if let Some(w) = self.drag_width.take() {
            let first = match d.edge {
                PaneEdge::Sidebar => panes::First::Sidebar,
                PaneEdge::SidePane => panes::First::SidePane,
            };
            let shown = (self.sidebar_w, self.pane_w);
            let both = self.show_sidebar && self.pane_beside;
            cx.defer(move |cx| {
                DeviceSettings::update(cx, |s| {
                    (s.sidebar_width, s.pane_width) =
                        panes::after_drag(first, w, shown, (s.sidebar_width, s.pane_width), both);
                })
            });
        }
        cx.notify();
    }

    /// The strip on a pane's inner edge, `x` from the window's left, that the person drags to
    /// make it wider or narrower. Drawn over the panes, below the bands, so neither a band nor a
    /// scroll bar takes its press. A double click puts the default width back.
    fn pane_handle(
        &self,
        edge: PaneEdge,
        x: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let t = self.theme;
        let active = self.pane_drag.is_some_and(|d| d.edge == edge);
        div()
            .id(match edge {
                PaneEdge::Sidebar => "sidebar-resize",
                PaneEdge::SidePane => "pane-resize",
            })
            .absolute()
            .top(zpx(BAND))
            .bottom_0()
            // Mostly beside the scroll bar that sits just left of the edge.
            .left(px(x - 1.))
            .w(zpx(6.))
            .occlude()
            .cursor_col_resize()
            .child(
                div()
                    .w(zpx(2.))
                    .h_full()
                    .when(active, |d| d.bg(t.accent))
                    .hover(|s| s.bg(t.border)),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    if e.click_count >= 2 {
                        this.reset_pane(edge, cx);
                    } else {
                        this.start_pane_drag(edge, f32::from(e.position.x));
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    /// A double click on an edge: the pane goes back to its default width.
    fn reset_pane(&mut self, edge: PaneEdge, cx: &mut Context<Self>) {
        self.pane_drag = None;
        self.drag_width = None;
        cx.defer(move |cx| {
            DeviceSettings::update(cx, |s| match edge {
                PaneEdge::Sidebar => s.sidebar_width = None,
                PaneEdge::SidePane => s.pane_width = None,
            })
        });
        cx.notify();
    }

    /// While an edge is dragged: a clear cover over the whole window that follows the pointer,
    /// keeps the resize cursor, and ends the drag when the button comes up, even outside the
    /// window or if the release was lost.
    fn drag_cover(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        div()
            .id("pane-drag-cover")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .cursor_col_resize()
            // A press while a drag is still on means its release was missed (a quick click): the
            // second click of a double click resets the width, any other press ends the drag.
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    match this.pane_drag {
                        Some(d) if e.click_count >= 2 => this.reset_pane(d.edge, cx),
                        _ => this.end_pane_drag(cx),
                    }
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(gpui::MouseButton::Left) {
                    this.end_pane_drag(cx);
                } else if this.drag_pane(f32::from(e.position.x)) {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_pane_drag(cx)),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_pane_drag(cx)),
            )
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

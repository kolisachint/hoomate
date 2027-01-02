//! The window: the sidebar, what is open beside it, and the pane on the right.
//!
//! ```text
//! ┌ sidebar ─────────┬ Home, a chat or a channel ────┬ task, artefacts, context ┐
//! │ ● ● ●     🔍  ◧  │ ‹  🌱 Garden  1 needs you      │ ‹ 🌱 Garden      ⋯ ⤢ ×   │
//! │ ⌂ Home         1 │                                │ Pick seed kits           │
//! │ ◯ Chat           │  Your turn                     │ Needs you                │
//! │ ▦ Channels     ＋ │  ┌ Which kit? ──────────────┐  │ ┌ Which kit? ──────────┐ │
//! │ ▤ Artefacts    • │  │ [1 Bloom] [2 Kitchen]    │  │ │ …                    │ │
//! │ ◷ Scheduled      │  └──────────────────────────┘  │ └──────────────────────┘ │
//! │ ▾ 🏡 Personal     │  New for you                   │ Steps ▬▬▬── 2 of 5  Show │
//! │   ▾ 🌱 Garden  1 │  HTML  Beds plan.html        › │                          │
//! │ (2) 2 working    │ ╭ Ask, find or schedule  ⌘K ╮  │ ╭ Message this task   ↑ ╮ │
//! └──────────────────┴────────────────────────────────┴──────────────────────────┘
//! ```
//!
//! Five places ([`PlaceId`]) and the channels are in the sidebar (`tree_view.rs`); the places
//! are drawn in `place_view.rs`, a channel or chat and the box in `feed_view.rs`, the pane on
//! the right and an open artefact in `side_view.rs`, Ask or find and Now in `ask_view.rs`, and
//! menus, forms and notices in `organise_view.rs`. The parts they share are in `parts.rs`. What
//! they show is worked out in `hoomate_core` (`board`, `feed`, `sidebar`, `artefacts`,
//! `context`), which the iPhone app uses too.
//!
//! An artefact takes the whole space, with Back first. Esc goes out one step. There is no system
//! title bar: each pane's top row is the window's handle (`chrome`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    App, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyBinding,
    ScrollHandle, SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use hoomate_client::{Client, Event, Pairing, Status};
use hoomate_core::artefacts::{self, FileKind};
use hoomate_core::ask::Opened;
use hoomate_core::board::{self, Turn};
use hoomate_core::document::{DocState, OpenDocument};
use hoomate_core::health::{self, OwnHost, Trouble};
use hoomate_core::needs::{About, Fix, Need};
use hoomate_core::places::{PLACES, PlaceId};
use hoomate_core::sidebar::SidebarState;
use hoomate_core::when::Zone;
use hoomate_core::{Workspace, panes};
use hoomate_protocol::{AskMode, ClientMessage, Place, Rule};

use crate::chrome::{self, BAND, LIGHTS_ROOM, PILL_ROOM};
use crate::device::{DeviceSettings, zpx};
use crate::document::{DocumentEvent, DocumentView};
use crate::field::{Field, FieldEvent};
use crate::own_host;
use crate::pairing::Paired;
use crate::theme::Theme;

#[cfg(test)]
#[path = "app_tests.rs"]
mod app_tests;
#[path = "ask_view.rs"]
mod ask_view;
#[path = "attach_view.rs"]
mod attach_view;
#[path = "feed_view.rs"]
mod feed_view;
#[path = "organise_view.rs"]
mod organise_view;
#[path = "parts.rs"]
mod parts;
#[path = "place_view.rs"]
mod place_view;
#[path = "side_view.rs"]
mod side_view;
#[path = "take_view.rs"]
mod take_view;
#[path = "tree_view.rs"]
mod tree_view;
use ask_view::AskState;
use attach_view::{Composer, Picked};
use organise_view::Organise;
use parts::Look;

actions!(
    hoomate,
    [
        GoHome,
        GoChat,
        GoChannels,
        GoArtefacts,
        GoScheduled,
        ShowNow,
        AskOrFind,
        HomeAndBack,
        NewChat,
        Write,
        GoBack,
        GoForward,
        FocusPane,
        ToggleSidebar,
        ClosePane,
        Escape,
        AnswerFirst,
        AnswerSecond,
        AnswerThird,
        PreviousThing,
        NextThing,
        ScrollUp,
        ScrollDown,
        PageUp,
        PageDown,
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
    // The window's own keys, while no text is typed.
    let keys = Some("Keys");
    let app = Some("Hoomate");
    // Command on macOS, Ctrl elsewhere.
    let mac = cfg!(target_os = "macos");
    let w = |on_mac: &'static str, other: &'static str| if mac { on_mac } else { other };
    vec![
        KeyBinding::new("1", AnswerFirst, keys),
        KeyBinding::new("2", AnswerSecond, keys),
        KeyBinding::new("3", AnswerThird, keys),
        KeyBinding::new("left", PreviousThing, keys),
        KeyBinding::new("right", NextThing, keys),
        KeyBinding::new("up", ScrollUp, keys),
        KeyBinding::new("down", ScrollDown, keys),
        KeyBinding::new("pageup", PageUp, keys),
        KeyBinding::new("pagedown", PageDown, keys),
        KeyBinding::new("space", PageDown, keys),
        KeyBinding::new("escape", Escape, keys),
        KeyBinding::new(w("cmd-1", "ctrl-1"), GoHome, app),
        KeyBinding::new(w("cmd-2", "ctrl-2"), GoChat, app),
        KeyBinding::new(w("cmd-3", "ctrl-3"), GoChannels, app),
        KeyBinding::new(w("cmd-4", "ctrl-4"), GoArtefacts, app),
        KeyBinding::new(w("cmd-5", "ctrl-5"), GoScheduled, app),
        KeyBinding::new(w("cmd-6", "ctrl-6"), ShowNow, app),
        KeyBinding::new(w("cmd-k", "ctrl-k"), AskOrFind, app),
        KeyBinding::new(w("cmd-j", "ctrl-j"), HomeAndBack, app),
        KeyBinding::new(w("cmd-n", "ctrl-n"), NewChat, app),
        KeyBinding::new(w("cmd-r", "ctrl-r"), Write, app),
        KeyBinding::new(w("cmd-[", "alt-left"), GoBack, app),
        KeyBinding::new(w("cmd-]", "alt-right"), GoForward, app),
        KeyBinding::new(w("cmd-.", "ctrl-."), FocusPane, app),
        KeyBinding::new(w("cmd-\\", "ctrl-\\"), ToggleSidebar, app),
        KeyBinding::new(w("cmd-w", "ctrl-w"), ClosePane, app),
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
    .chain(ask_view::bindings())
    .collect()
}

/// A key as this system writes it: ⌘K, or Ctrl+K.
pub(crate) fn key(mac: &str) -> String {
    if cfg!(target_os = "macos") {
        return mac.to_string();
    }
    match mac {
        "⌘[" => "Alt+←".into(),
        "⌘]" => "Alt+→".into(),
        k => k.replace('⌘', "Ctrl+"),
    }
}

/// The icon of a place, the same in the sidebar and in Ask or find.
fn place_icon(p: PlaceId) -> &'static str {
    match p {
        PlaceId::Home => "home.svg",
        PlaceId::Chat => "chat.svg",
        PlaceId::Channels => "channels.svg",
        PlaceId::Artefacts => "artefacts.svg",
        PlaceId::Scheduled => "clock-l.svg",
    }
}

/// What the middle of the window shows.
#[derive(Clone, PartialEq, Eq, Debug)]
enum View {
    Place(PlaceId),
    /// A channel or a chat.
    Channel(String),
}

/// The pane on the right.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Side {
    Task(String),
    /// The artefacts of the open channel or chat.
    Artefacts,
    /// What the agent of the open channel or chat remembers.
    Context,
}

/// What takes the whole space.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Full {
    Artefact(String),
    /// A file that is not kept as an artefact, such as a picture the person sent.
    File {
        channel: String,
        path: String,
    },
}

/// A place Back and Forward return to.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Spot {
    view: View,
    side: Option<Side>,
    full: Option<Full>,
}

/// A place is gone when its channel is archived, or its task or artefact removed.
fn spot_is_live(ws: &Workspace, p: &Spot) -> bool {
    let view = match &p.view {
        View::Channel(c) => ws.is_live(c),
        View::Place(_) => true,
    };
    let side = !matches!(&p.side, Some(Side::Task(t)) if ws.task(t).is_none());
    let full = match &p.full {
        Some(Full::Artefact(a)) => ws.artefact(a).is_some_and(|a| a.removed_at.is_none()),
        _ => true,
    };
    view && side && full
}

/// The artefact or file that is open, with its view.
struct Viewer {
    what: Full,
    /// The channel and path the host was asked for.
    channel: String,
    path: String,
    /// The version shown; a newer one is read again.
    version: u32,
    view: Entity<DocumentView>,
    /// The documents whose links led here: Back goes through them.
    from: Vec<Full>,
}

/// Focus: one pane alone in the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Alone {
    Main,
    Side,
}

/// When the words in a box go out, once the person has said so.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum When {
    Now,
    At(Rule),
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
    /// The right pane's left edge.
    SidePane,
}

pub struct Hoomate {
    theme: Theme,
    client: Option<Client>,
    ws: Workspace,
    status: Status,
    /// The host is this machine's own, and this app's to look after.
    own: bool,
    /// What this machine's system allows, at the last look.
    machine: hoomate_core::needs::Machine,
    /// When the first setup was done but for the permissions: they are offered then, before Home, and
    /// never later.
    offering: Option<Instant>,
    /// How that host stands, as last drawn.
    own_host: OwnHost,
    /// When the connection was last there, or last tried from the start.
    reached: Instant,
    /// The person chose to run hoomate on this machine: pair with it once it runs.
    setting_up: bool,
    /// The host was heard on this run: what changes from then on is news.
    heard_live: bool,
    zone: Zone,
    tree: SidebarState,
    view: View,
    side: Option<Side>,
    viewer: Option<Viewer>,
    alone: Option<Alone>,
    /// The view ⌘J goes back to from Home.
    before_home: Option<View>,
    /// Back and Forward (⌘[ and ⌘]) through the places seen.
    history: hoomate_core::nav::History<Spot>,
    /// What was open, newest first: for Now and for Ask or find.
    recent: Vec<Opened>,
    /// Answers to documents this window opened, from the client's thread, for `poll`.
    inbox: Arc<Mutex<Vec<Event>>>,
    show_sidebar: bool,
    /// The side panes' widths for this frame, from the saved ones and the window's room
    /// (`hoomate_core::panes`).
    sidebar_w: f32,
    pane_w: f32,
    /// A pane edge the person is dragging, and the width it has reached.
    pane_drag: Option<PaneDrag>,
    drag_width: Option<u16>,
    /// This frame has the right pane beside the middle.
    pane_beside: bool,
    focus: FocusHandle,
    /// The box of a channel or chat (and of a new chat), and whose words are in it.
    composer: Entity<Field>,
    composer_of: String,
    /// The box under a task or an artefact.
    reply: Entity<Field>,
    reply_of: String,
    /// Words typed and not sent, by the box they were typed in.
    drafts: HashMap<String, String>,
    /// The time chosen for the words in a box.
    when: HashMap<String, When>,
    pair_field: Entity<Field>,
    pair_error: Option<String>,
    ask: AskState,
    ask_field: Entity<Field>,
    /// The Now panel is open.
    now_open: bool,
    /// Each channel and place keeps where it was scrolled to.
    feed_scroll: ScrollHandle,
    place_scroll: ScrollHandle,
    side_scroll: ScrollHandle,
    tree_scroll: ScrollHandle,
    /// Who decides on the next words; back to the agent once sent.
    mode: AskMode,
    /// The task the next words go to ("To: …").
    reply_to: Option<String>,
    /// The parts that are folded open: details, Decided, Removed, a task's steps, by key.
    open: HashSet<String>,
    /// The open decision on Home, by [`Turn::key`]; none: the first.
    card: Option<String>,
    /// The Artefacts place shows one kind, or groups by channel.
    kind: Option<FileKind>,
    by_channel: bool,
    /// Results the person looks at now. They leave Home once the person moves on.
    seeing: HashSet<String>,
    /// The window is in front: a result in it is seen.
    active: bool,
    /// Settings › General › On open, show is applied once, with the first snapshot.
    started: bool,
    drawn_at: Instant,
    /// The resize edge under the pointer (a floating Linux window).
    edge: Option<gpui::ResizeEdge>,
    /// Set at each frame: the pane at the window's top left (it leaves the traffic lights room on
    /// macOS), the one at the top right (it leaves the window buttons room where the app draws
    /// them), and whether the app draws them.
    left_pane: Pane,
    right_pane: Pane,
    own_buttons: bool,
    /// Menus, rename, forms and notices.
    org: Organise,
    /// Files picked in the boxes, not yet sent.
    picked: Picked,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pane {
    Sidebar,
    Main,
    Side,
}

impl Hoomate {
    pub fn new(pairing: Option<Paired>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = crate::theme::current(window, cx);
        let composer = cx.new(|cx| Field::new("", theme, cx));
        let reply = cx.new(|cx| Field::new("", theme, cx));
        let pair_field = cx.new(|cx| {
            Field::new("", theme, cx)
                .scrolling()
                .placeholder("hoomate://laptop:7466?token=…")
        });
        cx.subscribe_in(
            &composer,
            window,
            |this, _, e: &FieldEvent, window, cx| match e {
                FieldEvent::Done => this.send_ask(window, cx),
                FieldEvent::Cancel => window.focus(&this.focus, cx),
                // The words may name a time: the box shows it.
                FieldEvent::Changed => cx.notify(),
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
        let ask_field = cx.new(|cx| {
            Field::new("", theme, cx)
                .scrolling()
                .placeholder("Ask, find or schedule")
        });
        cx.subscribe_in(&ask_field, window, |this, _, e: &FieldEvent, window, cx| {
            this.ask_event(e, window, cx)
        })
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
        cx.observe_window_activation(window, |this, window, cx| {
            this.active = window.is_window_active();
            cx.notify();
        })
        .detach();
        // Settings › Appearance: theme, text size, density, emoji, tasks in the sidebar.
        cx.observe_global_in::<DeviceSettings>(window, |this, window, cx| {
            this.set_theme(crate::theme::current(window, cx), cx);
            this.tree.hide_tasks = !cx.global::<DeviceSettings>().show_tasks_in_sidebar;
            cx.notify();
        })
        .detach();
        // A result that was on screen is seen, also when the app closes on it.
        cx.on_app_quit(|this, _| {
            this.moved_on(&HashSet::new());
            async {}
        })
        .detach();

        let org = Organise::new(theme, window, cx);
        let mut this = Hoomate {
            theme,
            client: None,
            ws: Workspace::default(),
            status: Status::Connecting,
            own: false,
            machine: Default::default(),
            offering: None,
            own_host: OwnHost::default(),
            reached: Instant::now(),
            setting_up: false,
            heard_live: false,
            zone: Zone::system(),
            tree: SidebarState {
                hide_tasks: !cx.global::<DeviceSettings>().show_tasks_in_sidebar,
                ..SidebarState::default()
            },
            view: View::Place(PlaceId::Home),
            side: None,
            viewer: None,
            alone: None,
            before_home: None,
            history: Default::default(),
            recent: Vec::new(),
            inbox: Arc::default(),
            show_sidebar: true,
            sidebar_w: f32::from(panes::SIDEBAR.default),
            pane_w: f32::from(panes::SIDE_PANE.default),
            pane_drag: None,
            drag_width: None,
            pane_beside: false,
            focus: cx.focus_handle(),
            composer,
            composer_of: String::new(),
            reply,
            reply_of: String::new(),
            drafts: HashMap::new(),
            when: HashMap::new(),
            pair_field,
            pair_error: None,
            ask: AskState::default(),
            ask_field,
            now_open: false,
            feed_scroll: ScrollHandle::new(),
            place_scroll: ScrollHandle::new(),
            side_scroll: ScrollHandle::new(),
            tree_scroll: ScrollHandle::new(),
            mode: AskMode::Auto,
            reply_to: None,
            open: HashSet::new(),
            card: None,
            kind: None,
            by_channel: false,
            seeing: HashSet::new(),
            active: window.is_window_active(),
            started: false,
            drawn_at: Instant::now(),
            edge: None,
            left_pane: Pane::Sidebar,
            right_pane: Pane::Main,
            own_buttons: false,
            org,
            picked: Picked::default(),
        };
        if let Some(p) = pairing {
            this.connect(p);
        }
        window.focus(&this.focus, cx);
        // The client runs on its own thread; the window looks at it ten times a second. A poll
        // that found something new also refreshes the window: marking the view changed alone
        // does not always schedule the next frame, and the feed would wait for the next key.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let done = this.update_in(cx, |this, window, cx| {
                    let changed = this.poll(cx);
                    if changed {
                        window.refresh();
                    }
                    changed
                });
                if done.is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        let mut fields = vec![
            &self.composer,
            &self.reply,
            &self.pair_field,
            &self.ask_field,
        ];
        fields.extend(self.org.fields());
        for f in fields {
            f.update(cx, |f, cx| f.set_theme(theme, cx));
        }
        if let Some(v) = &self.viewer {
            v.view.update(cx, |v, cx| v.set_theme(theme, cx));
        }
        cx.notify();
    }

    /// Connects to a host, and looks after it when it is this machine's own.
    fn connect(&mut self, p: Paired) {
        self.own = p.own;
        if p.own {
            own_host::start();
        }
        self.connect_to(p.pairing);
    }

    fn connect_to(&mut self, p: Pairing) {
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
        // What this machine keeps for when the host is away, next to the pairing line.
        let kept = crate::pairing::file().map(|f| f.with_file_name("kept"));
        self.client = Some(Client::start_in(
            p,
            format!("hoomate-desktop {} ({os})", env!("CARGO_PKG_VERSION")),
            kept.as_deref(),
            Box::new(move |e| {
                // Answers to a document this window opened, and every workspace change, wait
                // here for `poll`: a `Changed` makes the next poll repaint all open views even
                // when nothing else noticed (see `answer_documents`). The Settings window keeps
                // what it needs of the rest.
                if matches!(
                    e,
                    Event::Document { .. } | Event::DocumentRefused { .. } | Event::Changed
                ) {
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
        self.reached = Instant::now();
    }

    /// The host is there but of another version: its update, or the app's, isn't through.
    fn updating(&self) -> bool {
        matches!(&self.status, Status::Refused { reason } if reason == hoomate_core::words::VERSION_WORDS)
    }

    /// Looks after this machine's own host: starts it when it is down, and comes back to it after an
    /// update. `true` when what the window says about it changed.
    fn look_after(&mut self) -> bool {
        if !self.own && !self.setting_up {
            return false;
        }
        let now = own_host::look();
        let changed = now != self.own_host;
        self.own_host = now;
        if self.setting_up {
            if self.own_host.report.as_ref().is_some_and(|r| r.running)
                && let Some(p) = crate::pairing::own()
            {
                self.setting_up = false;
                self.offering = Some(Instant::now());
                self.connect(p);
                return true;
            }
            return changed;
        }
        if self.status.is_connected() {
            self.reached = Instant::now();
        } else if self.reached.elapsed() > Duration::from_secs(5) {
            if self.updating() {
                if let Some(p) = self.client.as_ref().map(|c| c.pairing().clone()) {
                    self.connect_to(p);
                }
            } else {
                own_host::start_again();
            }
        }
        changed
    }

    /// Runs hoomate on this machine: the first page's main button.
    fn set_up_here(&mut self) {
        self.pair_error = None;
        self.setting_up = true;
        own_host::start();
        self.own_host = own_host::look();
    }

    /// What to say while the host doesn't answer.
    fn trouble(&self) -> Trouble {
        let own = self.own.then_some(&self.own_host);
        health::trouble(own, self.updating(), cfg!(target_os = "macos"))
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
                self.setting_up = false;
                self.offering = Some(Instant::now());
                self.connect(crate::pairing::paired(p));
                window.focus(&self.focus, cx);
            }
            Err(e) => self.pair_error = Some(e.to_string()),
        }
        cx.notify();
    }

    /// Looks at the client and the inbox; `true` when anything changed and the window should
    /// be drawn again (the caller also refreshes it: see the spawn in `new`).
    fn poll(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = self.answer_documents(cx);
        changed |= self.org.drop_old_notices();
        // "5m" and the time of the next schedule move on by themselves.
        changed |= self.drawn_at.elapsed() > Duration::from_secs(20);
        changed |= self.look_after();
        crate::permissions::refresh(self.own);
        let machine = crate::permissions::machine();
        changed |= machine != self.machine;
        self.machine = machine;
        // The system answers in a moment. With nothing to allow by then, the setup is over.
        if self
            .offering
            .is_some_and(|at| at.elapsed() > Duration::from_secs(15))
            && self.open_needs(cx).is_empty()
        {
            self.offering = None;
        }
        let Some(client) = &self.client else {
            if changed {
                cx.notify();
            }
            return changed;
        };
        let status = client.status();
        changed |= status != self.status;
        self.status = status;
        let (rev, away) = client.with_workspace(|ws| (ws.rev, ws.away));
        if rev != self.ws.rev || (rev == 0 && self.ws.workstation.is_none()) {
            let ws = client.workspace();
            if ws.rev != self.ws.rev || ws.workstation.is_some() != self.ws.workstation.is_some() {
                let follow = self.follows_feed(&ws);
                // What was kept from last time is old, so what the host says first is no news.
                if self.heard_live {
                    let notify = &cx.global::<DeviceSettings>().notify;
                    crate::notify::show(crate::notify::notices(
                        &self.ws,
                        &ws,
                        notify,
                        crate::notify::local_minute(),
                    ));
                }
                self.org.set_shape(&ws);
                self.ws = ws;
                self.open_coming();
                if follow {
                    self.feed_scroll.scroll_to_bottom();
                }
                self.read_newer_version(cx);
                changed = true;
            }
        }
        changed |= away.is_some() != self.ws.away.is_some();
        self.ws.away = away;
        self.ws.at_laptop = self.own;
        self.heard_live |= self.status.is_connected();
        changed |= self.org.take_refusals();
        if changed {
            cx.notify();
        }
        changed
    }

    /// Whether the open feed grew while its end was on screen: then it follows.
    fn follows_feed(&self, new: &Workspace) -> bool {
        let View::Channel(c) = &self.view else {
            return false;
        };
        let place = Place::Channel(c.clone());
        new.messages(&place).len() != self.ws.messages(&place).len() && self.at_feed_end()
    }

    fn at_feed_end(&self) -> bool {
        let (h, max) = (self.feed_scroll.offset().y, self.feed_scroll.max_offset().y);
        -h > max - zpx(80.)
    }

    /// Before the side opens or closes: the feed gets another width, and its end stays on screen.
    fn keep_feed_end(&self) {
        if self.at_feed_end() {
            self.feed_scroll.scroll_to_bottom();
        }
    }

    fn now(&self) -> i64 {
        now_ms()
    }

    fn send(&self, m: ClientMessage) {
        if let Some(c) = &self.client {
            let _ = c.send(&m);
        }
    }

    /// Sends a request and says what it did, with Undo where there is one.
    fn ask_host(&mut self, m: ClientMessage) {
        if self.offline() {
            self.org.say(hoomate_core::words::OFFLINE);
            return;
        }
        match hoomate_core::reorganise::undo(&self.ws, &m) {
            Some((words, back)) => self.org.say_with_undo(words, back),
            None => {
                if let Some(words) = hoomate_core::reorganise::said(&self.ws, &m) {
                    self.org.say(words);
                }
            }
        }
        self.org.sent();
        self.send(m);
    }

    fn offline(&self) -> bool {
        !matches!(self.status, Status::Connected { .. })
    }

    // ---- the boxes --------------------------------------------------------------------------

    /// Whose words the big box holds: a channel's or chat's id, or "new" on the Chat place.
    fn main_box(&self) -> Option<String> {
        match &self.view {
            View::Channel(c) => Some(c.clone()),
            View::Place(PlaceId::Chat) => Some("new".into()),
            View::Place(_) => None,
        }
    }

    /// Whose words the box under a task or an artefact holds.
    fn side_box(&self) -> Option<String> {
        match (&self.viewer, &self.side) {
            (Some(v), _) => match &v.what {
                Full::Artefact(a) => Some(format!("artefact:{a}")),
                Full::File { .. } => None,
            },
            (None, Some(Side::Task(t))) => Some(format!("task:{t}")),
            _ => None,
        }
    }

    /// What was typed stays with the place it was typed in.
    fn settle_boxes(&mut self, cx: &mut Context<Self>) {
        let main = self.main_box().unwrap_or_default();
        if main != self.composer_of {
            let words = self.composer.read(cx).text().to_string();
            self.drafts.insert(
                std::mem::replace(&mut self.composer_of, main.clone()),
                words,
            );
            let next = self.drafts.remove(&main).unwrap_or_default();
            self.composer.update(cx, |f, cx| f.set_text(&next, cx));
            self.reply_to = None;
            self.mode = AskMode::Auto;
        }
        let side = self.side_box().unwrap_or_default();
        if side != self.reply_of {
            let words = self.reply.read(cx).text().to_string();
            self.drafts
                .insert(std::mem::replace(&mut self.reply_of, side.clone()), words);
            let next = self.drafts.remove(&side).unwrap_or_default();
            self.reply.update(cx, |f, cx| f.set_text(&next, cx));
        }
    }

    /// Whether the big box writes to a chat: no schedules, no tasks.
    fn box_is_chat(&self) -> bool {
        self.composer_of == "new" || self.ws.is_chat(&self.composer_of)
    }

    /// When the words in the big box go out: what the person chose, else the time they wrote.
    fn box_time(&self, cx: &App) -> Option<Rule> {
        if self.box_is_chat() || self.reply_to.is_some() {
            return None;
        }
        match self.when.get(&self.composer_of) {
            Some(When::Now) => None,
            Some(When::At(r)) => Some(*r),
            None => self.time_in_words(cx).map(|f| f.rule),
        }
    }

    fn time_in_words(&self, cx: &App) -> Option<hoomate_core::when::Found> {
        hoomate_core::when::scan(self.composer.read(cx).text(), self.now(), &self.zone)
    }

    fn send_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(to) = self.main_box() else {
            return;
        };
        let text = self.composer.read(cx).text().trim().to_string();
        if text.is_empty() && self.picked.channel.is_empty() {
            return;
        }
        if self.offline() {
            self.org.say(hoomate_core::words::OFFLINE);
            cx.notify();
            return;
        }
        let rule = self.box_time(cx);
        if let Some(rule) = rule {
            if !self.picked.channel.is_empty() {
                self.org.say(hoomate_core::words::FILES_CANT_WAIT);
                cx.notify();
                return;
            }
            let words = self
                .time_in_words(cx)
                .map(|f| f.rest)
                .filter(|r| !r.is_empty())
                .unwrap_or(text);
            self.composer.update(cx, |f, cx| f.take(cx));
            self.when.remove(&to);
            self.schedule(None, to, words, rule, true);
            self.feed_scroll.scroll_to_bottom();
            cx.notify();
            return;
        }
        let refused = self
            .ws
            .cant_write(&to, self.reply_to.as_deref(), &text)
            .filter(|_| to != "new");
        if let Some(why) = refused {
            self.org.say(why);
            cx.notify();
            return;
        }
        let Some(attachments) = self.picked.take(Composer::Channel) else {
            cx.notify();
            return;
        };
        self.composer.update(cx, |f, cx| f.take(cx));
        self.when.remove(&to);
        if to == "new" {
            let chat_id = self.start_chat(text, attachments);
            self.show_channel(chat_id);
            self.settle_boxes(cx);
            self.focus_composer(window, cx);
            cx.notify();
            return;
        }
        let task_id = self.reply_to.take();
        // Words for a task need no choice of who decides: the task is there.
        let mode = if task_id.is_some() {
            AskMode::Auto
        } else {
            std::mem::take(&mut self.mode)
        };
        self.send(ClientMessage::Ask {
            attachments,
            channel_id: to,
            text,
            task_id,
            mode,
        });
        self.feed_scroll.scroll_to_bottom();
        cx.notify();
    }

    /// Starts a chat with these words and gives its id. It opens once the host has made it.
    fn start_chat(
        &mut self,
        text: String,
        attachments: Vec<hoomate_protocol::Attachment>,
    ) -> String {
        let moment = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos());
        let chat_id = hoomate_core::nav::new_chat_id(moment);
        self.send(ClientMessage::NewChat {
            chat_id: chat_id.clone(),
            text,
            attachments,
        });
        chat_id
    }

    /// Makes or changes a schedule and says when it runs.
    fn schedule(
        &mut self,
        schedule_id: Option<String>,
        channel_id: String,
        text: String,
        rule: Rule,
        post: bool,
    ) {
        let now = self.now();
        let next = hoomate_core::when::next_run(rule, now, &self.zone);
        let at = hoomate_core::when::moment_in_words(next, now, &self.zone);
        self.org.say(if schedule_id.is_some() {
            format!("Saved. Next run {at}.")
        } else {
            format!("Scheduled. First run {at}.")
        });
        self.org.sent();
        self.send(ClientMessage::SetSchedule {
            schedule_id,
            channel_id,
            text,
            rule,
            post,
        });
    }

    /// The box under a task or an artefact.
    fn send_reply(&mut self, cx: &mut Context<Self>) {
        let text = self.reply.read(cx).text().trim().to_string();
        if text.is_empty() && self.picked.task.is_empty() {
            return;
        }
        if self.offline() {
            self.org.say(hoomate_core::words::OFFLINE);
            cx.notify();
            return;
        }
        let artefact = match self.viewer.as_ref().map(|v| &v.what) {
            Some(Full::Artefact(a)) => Some(a.clone()),
            Some(Full::File { .. }) => return,
            None => None,
        };
        let refused = match (&artefact, &self.side) {
            (Some(a), _) => self.ws.cant_ask_about(a, &text),
            (None, Some(Side::Task(t))) => self.ws.cant_write("", Some(t), &text),
            _ => None,
        };
        if let Some(why) = refused {
            self.org.say(why);
            cx.notify();
            return;
        }
        if let Some(artefact_id) = artefact {
            self.send(ClientMessage::AskArtefact { artefact_id, text });
        } else if let Some(Side::Task(task_id)) = self.side.clone() {
            let Some(attachments) = self.picked.take(Composer::Task) else {
                cx.notify();
                return;
            };
            self.send(ClientMessage::Reply {
                attachments,
                task_id,
                text,
            });
            self.side_scroll.scroll_to_bottom();
        }
        self.reply.update(cx, |f, cx| f.take(cx));
        cx.notify();
    }

    fn focus_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        let f = self.composer.focus_handle(cx);
        window.focus(&f, cx);
    }

    // ---- moving around ----------------------------------------------------------------------

    /// Notes what is open for Recent.
    fn note(&mut self, o: Opened) {
        self.recent.retain(|x| *x != o);
        self.recent.insert(0, o);
        self.recent.truncate(8);
    }

    fn close_layers(&mut self) {
        self.now_open = false;
        self.ask.open = false;
        self.org.close_all();
    }

    fn show_place(&mut self, p: PlaceId) {
        self.close_layers();
        if self.view != View::Place(p) {
            self.place_scroll.set_offset(gpui::point(px(0.), px(0.)));
        }
        if p != PlaceId::Home {
            self.before_home = None;
        }
        self.view = View::Place(p);
        self.side = None;
        self.viewer = None;
        if self.alone == Some(Alone::Side) {
            self.alone = None;
        }
    }

    /// Opens a channel or a chat. An open task of the same channel stays beside it.
    fn show_channel(&mut self, id: String) {
        self.close_layers();
        self.note(Opened::Channel(id.clone()));
        let keeps = matches!(&self.side, Some(Side::Task(t))
            if self.ws.task(t).is_some_and(|t| t.channel_id == id));
        let view = View::Channel(id);
        if self.view != view {
            self.feed_scroll.scroll_to_bottom();
        }
        self.view = view;
        if !keeps {
            self.side = None;
        }
        self.viewer = None;
        self.before_home = None;
        if self.alone == Some(Alone::Side) {
            self.alone = None;
        }
    }

    /// Opens a task in the pane on the right. From the sidebar (`follow`), and from another
    /// channel, the middle goes to the task's channel; from a place it stays.
    fn open_task(&mut self, id: String, follow: bool, cx: &mut Context<Self>) {
        let Some(channel) = self.ws.task(&id).map(|t| t.channel_id.clone()) else {
            return;
        };
        self.close_layers();
        self.note(Opened::Task(id.clone()));
        let elsewhere = matches!(&self.view, View::Channel(c) if *c != channel);
        if (follow || elsewhere) && self.view != View::Channel(channel.clone()) {
            self.view = View::Channel(channel);
            self.before_home = None;
            self.feed_scroll.scroll_to_bottom();
        }
        if self.side != Some(Side::Task(id.clone())) {
            self.side_scroll.set_offset(gpui::point(px(0.), px(0.)));
        }
        if self.side.is_none() {
            self.keep_feed_end();
        }
        self.side = Some(Side::Task(id));
        self.viewer = None;
        if self.alone == Some(Alone::Main) {
            self.alone = None;
        }
        cx.notify();
    }

    /// Shows the open channel's artefacts or context on the right, or closes them.
    fn toggle_side(&mut self, side: Side) {
        self.close_layers();
        self.keep_feed_end();
        self.viewer = None;
        self.side = if self.side.as_ref() == Some(&side) {
            None
        } else {
            self.side_scroll.set_offset(gpui::point(px(0.), px(0.)));
            Some(side)
        };
        if self.alone == Some(Alone::Main) {
            self.alone = None;
        }
    }

    /// Opens an artefact in the whole space.
    fn open_artefact(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.ws.artefact(&id).filter(|a| a.removed_at.is_none()) else {
            return;
        };
        let path = hoomate_core::artefacts::open_path(a);
        let (channel, version) = (a.channel_id.clone(), a.version);
        let task = a.task_id.clone();
        self.note(Opened::Artefact(id.clone()));
        // A task that is not where it comes from is out of the way.
        if matches!(&self.side, Some(Side::Task(t)) if Some(t) != task.as_ref()) {
            self.side = None;
        }
        self.open_viewer(Full::Artefact(id), channel, path, version, window, cx);
    }

    /// Opens a file that is not an artefact.
    fn open_file(
        &mut self,
        channel: String,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let what = Full::File {
            channel: channel.clone(),
            path: path.clone(),
        };
        self.open_viewer(what, channel, path, 0, window, cx);
    }

    fn open_viewer(
        &mut self,
        what: Full,
        channel: String,
        path: String,
        version: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_layers();
        let mut doc = OpenDocument::new(&channel, &path);
        if doc.state == DocState::Loading {
            let sent = self
                .client
                .as_ref()
                .map(|c| c.open_document(&channel, &path));
            if !matches!(sent, Some(Ok(()))) {
                doc.state = DocState::Refused {
                    reason: "It is not on this machine, and the host can't be reached.".into(),
                };
            }
        }
        let root = self.page_root(&what, &channel);
        let view = match &self.viewer {
            Some(v) => {
                v.view.update(cx, |v, cx| v.open(doc, root, cx));
                v.view.clone()
            }
            None => {
                let theme = self.theme;
                let view = cx.new(|cx| DocumentView::new(doc, theme, root, cx));
                cx.subscribe_in(
                    &view,
                    window,
                    |this, _, e: &DocumentEvent, window, cx| match e {
                        DocumentEvent::Close => this.escape(window, cx),
                        DocumentEvent::PageKey(key) => this.page_key(key, window, cx),
                        DocumentEvent::Play => {
                            if let Some(Full::Artefact(id)) = this.viewer.as_ref().map(|v| &v.what)
                            {
                                this.play(&id.clone(), cx);
                            }
                        }
                        DocumentEvent::Follow(to) => {
                            let Some(v) = &this.viewer else { return };
                            let (channel, here) = (v.channel.clone(), v.what.clone());
                            let mut from = v.from.clone();
                            this.follow(&channel, to, window, cx);
                            if let Some(v) = this.viewer.as_mut().filter(|v| v.what != here) {
                                from.push(here);
                                v.from = from;
                            }
                        }
                    },
                )
                .detach();
                view
            }
        };
        self.viewer = Some(Viewer {
            what,
            channel,
            path,
            version,
            view,
            from: Vec::new(),
        });
        if self.alone == Some(Alone::Main) {
            self.alone = None;
        }
        // The window's keys work at once: Esc goes back, the arrows go to the next one.
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The folder a page is served from: where its artefact is kept, else its channel's folder.
    /// The webview reads only inside it.
    fn page_root(&self, what: &Full, channel: &str) -> String {
        let folder = match what {
            Full::Artefact(id) => self
                .ws
                .artefact(id)
                .map(|a| hoomate_core::artefacts::folder_of(&self.ws, a)),
            Full::File { .. } => self.ws.channel(channel).map(|c| c.folder.clone()),
        };
        folder.unwrap_or_default()
    }

    /// A key the open page handed over: Esc gives the keyboard back to the window, and the
    /// window's shortcuts work from the page too.
    fn page_key(
        &mut self,
        key: &crate::html_page::PageKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(v) = &self.viewer {
            v.view.read(cx).release_keys(cx);
        }
        window.focus(&self.focus, cx);
        let key = match key {
            crate::html_page::PageKey::Key(key) => {
                gpui::Keystroke::parse_with_os(key, gpui::OperatingSystem::Mac).ok()
            }
            crate::html_page::PageKey::Focus => None,
        };
        if let Some(key) = key {
            // After this update: the shortcut changes this view.
            window.defer(cx, move |window, cx| {
                window.dispatch_keystroke(key, cx);
            });
        }
    }

    /// Reads the open page again, with the files it names.
    pub(super) fn reload_page(&mut self, cx: &mut Context<Self>) {
        let Some(v) = &self.viewer else {
            return;
        };
        v.view.update(cx, |d, _| d.forget_page());
        if let Some(c) = &self.client {
            let _ = c.open_document(&v.channel, &v.path);
        }
    }

    /// The open artefact was changed or renamed: it is read again.
    fn read_newer_version(&mut self, cx: &mut Context<Self>) {
        let Some(v) = &mut self.viewer else {
            return;
        };
        let Full::Artefact(id) = &v.what else {
            return;
        };
        let Some(a) = self.ws.artefact(id).filter(|a| a.removed_at.is_none()) else {
            self.viewer = None;
            return;
        };
        let path = hoomate_core::artefacts::open_path(a);
        let renamed = path != v.path || a.channel_id != v.channel;
        if a.version == v.version && !renamed {
            return;
        }
        (v.version, v.path, v.channel) = (a.version, path, a.channel_id.clone());
        let root = hoomate_core::artefacts::folder_of(&self.ws, a);
        v.view.update(cx, |d, _| {
            if renamed {
                d.moved(&v.channel, &v.path, root);
            }
            d.forget_page();
        });
        if let Some(c) = &self.client {
            let _ = c.open_document(&v.channel, &v.path);
        }
    }

    /// Drains the client's inbox: answers for the open document, and `true` when the workspace
    /// changed since the last look (the listener queues every `Event::Changed` here).
    fn answer_documents(&mut self, cx: &mut Context<Self>) -> bool {
        let events = match self.inbox.lock() {
            Ok(mut inbox) => std::mem::take(&mut *inbox),
            Err(_) => return false,
        };
        let mut changed = false;
        for e in events {
            if matches!(e, Event::Changed) {
                changed = true;
                continue;
            }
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
            if self.org.copies(&channel_id, &path) {
                match &state {
                    DocState::Ready { text } => {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                        self.org.say("Copied.");
                    }
                    DocState::Refused { reason } => self.org.say(reason.clone()),
                    _ => {}
                }
            }
            let Some(viewer) = &self.viewer else {
                continue;
            };
            viewer.view.update(cx, |v, cx| {
                if v.doc.is(&channel_id, &path) {
                    v.answer(state, cx);
                }
            });
        }
        changed
    }

    fn spot(&self) -> Spot {
        Spot {
            view: self.view.clone(),
            side: self.side.clone(),
            full: self.viewer.as_ref().map(|v| v.what.clone()),
        }
    }

    /// ⌘[ and ⌘]: the place before, or the one Back left.
    fn go(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close_layers();
        let ws = &self.ws;
        let live = |p: &Spot| spot_is_live(ws, p);
        let next = if forward {
            self.history.forward(live)
        } else {
            self.history.back(live)
        };
        if let Some(p) = next {
            if p.view != self.view {
                self.feed_scroll.scroll_to_bottom();
                self.place_scroll.set_offset(gpui::point(px(0.), px(0.)));
            }
            self.view = p.view;
            self.side = p.side;
            match p.full {
                Some(what) => self.open_full(what, window, cx),
                None => self.viewer = None,
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// ⌘J: Home, and back to where you were.
    fn home_and_back(&mut self) {
        let home = View::Place(PlaceId::Home);
        if self.view == home && self.side.is_none() && self.viewer.is_none() {
            match self.before_home.take() {
                Some(View::Channel(c)) if self.ws.is_live(&c) => self.show_channel(c),
                Some(View::Place(p)) => self.show_place(p),
                _ => {}
            }
        } else {
            let from = self.view.clone();
            self.show_place(PlaceId::Home);
            self.before_home = (from != home).then_some(from);
        }
    }

    fn open_full(&mut self, what: Full, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            Full::Artefact(id) => self.open_artefact(id, window, cx),
            Full::File { channel, path } => self.open_file(channel, path, window, cx),
        }
    }

    /// ⌘W: the artefact, else the pane on the right. A document that a link opened gives way to
    /// the one with the link.
    fn close_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_layers();
        match self.viewer.take() {
            Some(mut v) => {
                if let Some(before) = v.from.pop() {
                    self.open_full(before, window, cx);
                    if let Some(now) = &mut self.viewer {
                        now.from = v.from;
                        return;
                    }
                }
            }
            None => self.side = None,
        }
        if self.alone == Some(Alone::Side) {
            self.alone = None;
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Esc: out one step.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.org.is_open() {
            self.organise_close(window, cx);
        } else if self.ask.open || self.now_open {
            self.close_layers();
        } else if self.alone.is_some() {
            self.alone = None;
        } else if self.viewer.is_some() || self.side.is_some() {
            self.close_pane(window, cx);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// ⌘.: the open pane alone in the window, and back.
    fn toggle_alone(&mut self, which: Alone) {
        self.close_layers();
        self.alone = if self.alone.is_some() {
            None
        } else {
            self.org.say("Focus. Esc leaves.");
            Some(which)
        };
    }

    fn main_or_side(&self) -> Alone {
        if self.viewer.is_some() || self.side.is_some() {
            Alone::Side
        } else {
            Alone::Main
        }
    }

    /// The left and right arrows: the artefact or task before or after the open one.
    fn neighbour(&mut self, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = &self.viewer {
            let Full::Artefact(id) = &v.what else {
                return;
            };
            let from = match &self.view {
                View::Channel(c) => Some(c.as_str()),
                View::Place(_) => None,
            };
            if let Some(id) = artefacts::neighbour(&self.ws, from, id, next) {
                self.open_artefact(id, window, cx);
            }
        } else if let Some(Side::Task(t)) = &self.side
            && let Some(t) = hoomate_core::sidebar::neighbour_task(&self.ws, t, next)
        {
            self.open_task(t, false, cx);
        }
    }

    /// The scrolled part the window's keys move.
    fn scroll_by(&self, screens: f32, points: f32, cx: &mut Context<Self>) {
        let h = if self.side.is_some() && self.alone != Some(Alone::Main) {
            &self.side_scroll
        } else if matches!(self.view, View::Place(_)) {
            &self.place_scroll
        } else {
            &self.feed_scroll
        };
        let (now, max) = (h.offset(), h.max_offset().y);
        let by = h.bounds().size.height * screens + zpx(points);
        h.set_offset(gpui::point(now.x, (now.y - by).max(-max).min(px(0.))));
        cx.notify();
    }

    /// The decision the keys 1, 2 and 3 answer: the open task's, else the open card on Home, else
    /// the only one in the channel.
    fn open_turn(&self) -> Option<Turn> {
        let now = self.now();
        if self.viewer.is_some() {
            return None;
        }
        if let Some(Side::Task(t)) = &self.side {
            return board::turn(&self.ws, self.ws.task(t)?, now);
        }
        match &self.view {
            View::Place(PlaceId::Home) => {
                let turns = board::turns(&self.ws, now);
                let open = self.open_card(&turns)?;
                turns.into_iter().find(|t| t.key == open)
            }
            View::Channel(c) => {
                let mut turns = board::turns(&self.ws, now)
                    .into_iter()
                    .filter(|t| t.channel_id == *c);
                turns.next().filter(|_| turns.next().is_none())
            }
            View::Place(_) => None,
        }
    }

    fn open_card(&self, turns: &[Turn]) -> Option<String> {
        self.card
            .clone()
            .filter(|c| turns.iter().any(|t| t.key == *c))
            .or_else(|| turns.first().map(|t| t.key.clone()))
    }

    fn answer_key(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(turn) = self.open_turn() else {
            return;
        };
        if turn.stopped {
            if let Some(task_id) = turn.task_id {
                self.ask_host(match n {
                    0 => ClientMessage::Resume { task_id },
                    1 => ClientMessage::Restart { task_id },
                    _ => ClientMessage::Close { task_id },
                });
            }
        } else if let Some(c) = turn.choices.get(n) {
            let id = c.id.clone();
            self.answer(&turn, &id);
        }
        cx.notify();
    }

    // ---- seen -------------------------------------------------------------------------------

    /// The new results on screen: the open task's, the open artefact's, the open channel's.
    fn on_screen(&self) -> HashSet<String> {
        let on = |o: Opened| board::fresh_on(&self.ws, &o);
        if let Some(v) = &self.viewer {
            return match &v.what {
                Full::Artefact(a) => on(Opened::Artefact(a.clone())).into_iter().collect(),
                Full::File { .. } => HashSet::new(),
            };
        }
        let mut out = HashSet::new();
        if let Some(Side::Task(t)) = &self.side {
            out.extend(on(Opened::Task(t.clone())));
        }
        if let View::Channel(c) = &self.view
            && self.alone != Some(Alone::Side)
        {
            out.extend(on(Opened::Channel(c.clone())));
        }
        out
    }

    /// Tells the host which results were seen: those that were on screen and are no more. While
    /// the person looks at one it stays where it is.
    fn moved_on(&mut self, now: &HashSet<String>) {
        let gone: Vec<String> = self.seeing.difference(now).cloned().collect();
        self.seeing.retain(|t| now.contains(t));
        if !gone.is_empty() {
            self.send(ClientMessage::Seen { task_ids: gone });
        }
    }

    fn note_seen(&mut self) {
        let now = self.on_screen();
        self.moved_on(&now);
        if self.active {
            self.seeing.extend(now);
        }
    }

    // ---- the window -------------------------------------------------------------------------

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

    /// The top row of a pane: the window's handle.
    fn band(&self, id: &'static str, pane: Pane) -> Stateful<Div> {
        let t = self.theme;
        div()
            .id(id)
            .h(zpx(BAND + 4.))
            .flex_none()
            .flex()
            .items_center()
            .gap(zpx(4.))
            .pl(self.band_left(pane, 10.))
            .pr(self.band_right(pane, 10.))
            .border_b_1()
            .border_color(t.border)
            .map(chrome::drag_window)
    }

    /// Shows the sidebar again, in the first pane's top row while it is hidden.
    fn sidebar_button(&self, pane: Pane, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        (self.left_pane == pane && self.alone.is_none()).then(|| {
            chrome::icon_button(
                "show-sidebar",
                "sidebar-left.svg",
                false,
                format!("Show the sidebar  {}", key("⌘\\")),
                self.theme,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.show_sidebar = true;
                cx.notify();
            }))
        })
    }

    fn alone_button(&self, which: Alone, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.alone == Some(which);
        chrome::icon_button(
            if which == Alone::Main {
                "focus-main"
            } else {
                "focus-side"
            },
            "expand.svg",
            on,
            if on {
                "Leave focus  Esc".to_string()
            } else {
                format!("Focus on this  {}", key("⌘."))
            },
            self.theme,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.toggle_alone(which);
            cx.notify();
        }))
    }

    /// "110%", when the text is not at its normal size. A click puts it back.
    fn zoom_pill(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let t = self.theme;
        let zoom = cx.global::<DeviceSettings>().zoom();
        if (zoom - 1.).abs() < 0.001 {
            return None;
        }
        let el = div()
            .id("zoom")
            .h(zpx(22.))
            .px(zpx(8.))
            .flex()
            .flex_none()
            .items_center()
            .rounded_full()
            .bg(t.selection)
            .text_color(t.accent)
            .text_size(parts::fs(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .child(format!("{}%", (zoom * 100.).round()))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| zoom_text(cx, |_| hoomate_core::zoom::NORMAL));
        Some(Self::tip(
            el,
            format!("Text size. Click for 100%  {}", key("⌘0")),
        ))
    }
}

impl Focusable for Hoomate {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub(crate) fn sans() -> &'static str {
    if cfg!(target_os = "macos") {
        ".SystemUIFont"
    } else {
        "Inter"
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
    /// The needs the person has not allowed or skipped yet.
    fn open_needs(&self, cx: &App) -> Vec<Need> {
        let skipped = &cx.global::<DeviceSettings>().skipped;
        hoomate_core::needs::desktop(&self.ws, &self.machine)
            .into_iter()
            // "Check again" is for later: a first setup offers only what can be allowed.
            .filter(|n| matches!(n.fix, Some(Fix::Allow | Fix::Settings)))
            .filter(|n| !skipped.contains(&n.about.key()))
            .collect()
    }

    /// The person pressed the button of a need.
    pub(super) fn fix_need(&self, about: &About, fix: Fix) {
        if let Some(m) = crate::permissions::fix(about, fix) {
            self.send(m);
        }
    }

    pub(super) fn skip_need(&self, about: &About, cx: &mut Context<Self>) {
        let key = about.key();
        cx.defer(move |cx| {
            DeviceSettings::update(cx, |d| {
                if !d.skipped.contains(&key) {
                    d.skipped.push(key);
                }
            })
        });
    }

    /// The last page of the first setup: what the system has to allow, each to allow or to skip.
    fn render_offer(&self, needs: Vec<Need>, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let small = |words: String| div().text_sm().text_color(t.muted).child(words);
        let last = needs.len() - 1;
        let rows: Vec<_> = needs
            .into_iter()
            .enumerate()
            .map(|(i, n)| {
                let (allow, skip) = (n.about.clone(), n.about.clone());
                let fix = n.fix.unwrap_or(Fix::Allow);
                div()
                    .px(zpx(14.))
                    .py(zpx(12.))
                    .flex()
                    .items_center()
                    .gap(zpx(10.))
                    .when(i < last, |d| d.border_b_1().border_color(t.border))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text)
                                    .child(n.name),
                            )
                            .child(small(n.words)),
                    )
                    .child(self.button(
                        SharedString::from(format!("allow-{}", allow.key())),
                        fix.label(),
                        Look::Main,
                        None,
                        cx,
                        move |this, _, _| this.fix_need(&allow, fix),
                    ))
                    .child(self.button(
                        SharedString::from(format!("skip-{}", skip.key())),
                        "Skip",
                        Look::Plain,
                        None,
                        cx,
                        move |this, _, cx| this.skip_need(&skip, cx),
                    ))
            })
            .collect();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.bg)
            .child(
                div()
                    .w(zpx(560.))
                    .flex()
                    .flex_col()
                    .gap(zpx(12.))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child("While you are here"),
                    )
                    .child(small(
                        "Allow these now, so that nothing waits for you later. They are also in \
                         Settings, under Permissions."
                            .into(),
                    ))
                    .child(
                        div()
                            .rounded(zpx(10.))
                            .border_1()
                            .border_color(t.border)
                            .bg(t.card)
                            .children(rows),
                    )
                    .child(div().flex().child(self.button(
                        "offer-done",
                        "Continue",
                        Look::Plain,
                        None,
                        cx,
                        |this, _, _| this.offering = None,
                    ))),
            )
    }

    /// The first page: run hoomate on this machine, or pair with another one.
    fn render_pairing(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let machine = health::this_machine(cfg!(target_os = "macos"));
        let trouble = health::trouble(Some(&self.own_host), false, cfg!(target_os = "macos"));
        let starting = self.setting_up && !trouble.again;
        let small = |words: String| div().text_sm().text_color(t.muted).child(words);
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
                    .child(gpui::img(chrome::BRAND_TILE).size(zpx(64.)))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child("Welcome to hoomate"),
                    )
                    .child(small(
                        "Your agents run on one computer that stays on.".into(),
                    ))
                    .map(|d| {
                        if starting {
                            return d.child(small(trouble.words.clone()));
                        }
                        d.when(self.setting_up, |d| {
                            d.child(
                                div()
                                    .text_sm()
                                    .text_color(t.red)
                                    .child(trouble.words.clone()),
                            )
                        })
                        .child(div().flex().child(self.button(
                            "run-here",
                            if self.setting_up {
                                "Try again".to_string()
                            } else {
                                format!("Run it on {machine}")
                            },
                            Look::Main,
                            None,
                            cx,
                            |this, _, _| this.set_up_here(),
                        )))
                    })
                    .child(div().mt(zpx(14.)).h(px(1.)).bg(t.border))
                    .child(small(
                        "Or run `hoomate pair` where it runs, and paste its line here.".into(),
                    ))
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
                    .when_some(self.pair_error.clone(), |d, e| {
                        d.child(div().text_sm().text_color(t.red).child(e))
                    })
                    .child(div().flex().child(self.button(
                        "pair",
                        "Pair",
                        Look::Plain,
                        None,
                        cx,
                        |this, window, cx| this.pair(window, cx),
                    ))),
            )
    }
}

impl Hoomate {
    /// Puts right what changed since the last frame: a channel, a task or an artefact that is
    /// gone, the boxes' words, what was seen, and the places Back returns to.
    fn settle(&mut self, cx: &mut Context<Self>) {
        self.drawn_at = Instant::now();
        if self.ws.rev == 0 {
            return;
        }
        if !self.started {
            self.started = true;
            let d = cx.global::<DeviceSettings>();
            match hoomate_core::nav::start(&self.ws, d.open_to, d.last_channel.as_deref()) {
                hoomate_core::nav::Start::Place(p) => self.show_place(p),
                hoomate_core::nav::Start::Channel(c) => self.show_channel(c),
            }
        }
        if let View::Channel(c) = &self.view {
            // A chat just started is on its way from the host.
            let coming = self.ws.channel(c).is_none() && c.starts_with('q');
            if !coming && !self.ws.is_live(c) {
                let chat = self.ws.is_chat(c);
                self.view = View::Place(if chat {
                    PlaceId::Chat
                } else {
                    PlaceId::Channels
                });
                self.side = None;
            } else if !coming && cx.global::<DeviceSettings>().last_channel.as_ref() != Some(c) {
                let c = c.clone();
                cx.defer(move |cx| DeviceSettings::update(cx, |d| d.last_channel = Some(c)));
            }
        }
        if matches!(&self.side, Some(Side::Task(t)) if self.ws.task(t).is_none())
            || (matches!(self.side, Some(Side::Artefacts | Side::Context))
                && matches!(self.view, View::Place(_)))
        {
            self.side = None;
        }
        self.settle_boxes(cx);
        self.note_seen();
        let spot = self.spot();
        self.history.seen(&spot);
        let ws = &self.ws;
        self.history.prune(|p| spot_is_live(ws, p));
    }
}

impl Render for Hoomate {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        window.set_rem_size(cx.global::<DeviceSettings>().rem());
        // A page's webview covers whatever the window draws: hide it before this frame. Its own
        // paint places and shows it again, unless something is open over it.
        let covered = self.org.is_open()
            || self.ask.open
            || self.now_open
            || self.pane_drag.is_some()
            || cx.has_active_drag();
        let notices = self.notices_bottom();
        if let Some(v) = &self.viewer {
            v.view.update(cx, |v, cx| {
                v.hide_page(cx);
                v.cover_page(covered, notices, cx);
            });
        }
        let needs_pairing = self.client.is_none()
            || (matches!(self.status, Status::Refused { .. })
                && self.ws.workstation.is_none()
                && !(self.own && self.updating()));
        self.settle(cx);
        self.set_hints(cx);
        let (own_buttons, floating) = chrome::decorations(window);
        self.own_buttons = own_buttons;
        let side = self.side.is_some() && self.viewer.is_none();
        let full = self.viewer.is_some() || (side && self.alone == Some(Alone::Side));
        let show_side = (side || self.viewer.is_some()) && self.alone != Some(Alone::Main);
        let sidebar = self.show_sidebar && self.alone.is_none();
        self.left_pane = if sidebar {
            Pane::Sidebar
        } else if full {
            Pane::Side
        } else {
            Pane::Main
        };
        self.right_pane = if show_side { Pane::Side } else { Pane::Main };
        if !floating {
            self.edge = None;
        }
        let edge = self.edge;
        self.fit_panes(window, !full, show_side, cx);
        let root = div()
            .key_context("Hoomate")
            .relative()
            .size_full()
            .flex()
            // A click in the window takes the keyboard back from a page.
            .capture_any_mouse_down(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
                if let Some(v) = &this.viewer {
                    v.view.read(cx).release_keys(cx);
                }
            }))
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
            .font_family(sans());
        // Once, after the first setup, with the laptop's list there.
        let offer = if self.offering.is_some() && !needs_pairing && self.status.is_connected() {
            self.open_needs(cx)
        } else {
            Vec::new()
        };
        if !offer.is_empty() || needs_pairing {
            if needs_pairing
                && self.client.is_none()
                && !self.pair_field.focus_handle(cx).is_focused(window)
            {
                let f = self.pair_field.focus_handle(cx);
                window.focus(&f, cx);
            }
            return root
                .map(|d| {
                    if needs_pairing {
                        d.child(self.render_pairing(cx))
                    } else {
                        d.child(self.render_offer(offer, cx))
                    }
                })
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
        let organise = self.render_organise(window, cx);
        let notices = self.render_notices(cx);
        let resize_side = side && show_side && !full;
        self.with_keys(root, cx)
            .child(self.keys(cx))
            .when(sidebar, |d| d.child(self.render_sidebar(cx)))
            .when(!full, |d| d.child(self.render_main(cx)))
            .when(show_side, |d| d.child(self.render_side(full, cx)))
            // The edges are drawn over the panes, so neither a band nor a scroll bar takes them.
            .when(sidebar, |d| {
                d.child(self.pane_handle(PaneEdge::Sidebar, self.sidebar_w, cx))
            })
            .when(resize_side, |d| {
                let x = f32::from(window.viewport_size().width) - self.pane_w;
                d.child(self.pane_handle(PaneEdge::SidePane, x, cx))
            })
            .when(own_buttons, |d| d.child(chrome::window_controls(window, t)))
            .when(self.now_open, |d| d.child(self.render_now(cx)))
            .when(self.ask.open, |d| d.child(self.render_ask(window, cx)))
            .when_some(organise, |d, o| d.child(o))
            .when_some(notices, |d, n| d.child(n))
            .when(self.pane_drag.is_some(), |d| d.child(self.drag_cover(cx)))
    }
}

impl Hoomate {
    /// The window's own keys, while no text is typed: they need a focused element of their own.
    fn keys(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .size_0()
            .key_context("Keys")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &AnswerFirst, _, cx| this.answer_key(0, cx)))
            .on_action(cx.listener(|this, _: &AnswerSecond, _, cx| this.answer_key(1, cx)))
            .on_action(cx.listener(|this, _: &AnswerThird, _, cx| this.answer_key(2, cx)))
            .on_action(
                cx.listener(|this, _: &PreviousThing, window, cx| {
                    this.neighbour(false, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &NextThing, window, cx| this.neighbour(true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &ScrollUp, _, cx| this.scroll_by(0., -60., cx)))
            .on_action(cx.listener(|this, _: &ScrollDown, _, cx| this.scroll_by(0., 60., cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.scroll_by(-0.9, 0., cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.scroll_by(0.9, 0., cx)))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.escape(window, cx)))
            .on_action(cx.listener(|this, _: &crate::document::ZoomIn, _, cx| {
                this.zoom_picture(crate::document::Zoom::In, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::document::ZoomOut, _, cx| {
                this.zoom_picture(crate::document::Zoom::Out, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::document::ZoomFit, _, cx| {
                this.zoom_picture(crate::document::Zoom::Fit, cx)
            }))
    }

    /// Sizes the open picture; with none open the keys go on and size the text.
    fn zoom_picture(&self, step: crate::document::Zoom, cx: &mut Context<Self>) {
        match &self.viewer {
            Some(v) => v.view.update(cx, |v, cx| v.zoom(step, cx)),
            None => cx.propagate(),
        }
    }

    /// The keys that work everywhere in the window.
    fn with_keys(&self, root: Div, cx: &mut Context<Self>) -> Div {
        let place = |p: PlaceId| {
            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.show_place(p);
                window.focus(&this.focus, cx);
                cx.notify();
            }
        };
        let [home, chat, channels, arts, scheduled] = PLACES.map(place);
        root.on_action(cx.listener(move |this, _: &GoHome, w, cx| home(this, w, cx)))
            .on_action(cx.listener(move |this, _: &GoChat, w, cx| chat(this, w, cx)))
            .on_action(cx.listener(move |this, _: &GoChannels, w, cx| channels(this, w, cx)))
            .on_action(cx.listener(move |this, _: &GoArtefacts, w, cx| arts(this, w, cx)))
            .on_action(cx.listener(move |this, _: &GoScheduled, w, cx| scheduled(this, w, cx)))
            .on_action(cx.listener(|this, _: &ShowNow, window, cx| {
                this.toggle_now();
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &AskOrFind, window, cx| this.ask_open(window, cx)))
            .on_action(cx.listener(|this, _: &HomeAndBack, window, cx| {
                this.home_and_back();
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NewChat, window, cx| {
                this.show_place(PlaceId::Chat);
                this.settle_boxes(cx);
                this.focus_composer(window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Write, window, cx| {
                if this.side_box().is_some() {
                    let f = this.reply.focus_handle(cx);
                    window.focus(&f, cx);
                } else if this.main_box().is_some() {
                    this.focus_composer(window, cx);
                } else {
                    this.ask_open(window, cx);
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.go(false, window, cx)))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| this.go(true, window, cx)))
            .on_action(cx.listener(|this, _: &FocusPane, _, cx| {
                this.toggle_alone(this.main_or_side());
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.alone = None;
                this.show_sidebar = !this.show_sidebar;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ClosePane, window, cx| this.close_pane(window, cx)))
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

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

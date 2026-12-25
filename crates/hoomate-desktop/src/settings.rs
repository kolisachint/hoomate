//! The Settings window (⌘, on macOS, Ctrl+, on Linux): sections on the left, one page on the
//! right. Channels, Agents and Approvals are the host's (every device sees the same);
//! Notifications and Appearance belong to this machine ([`DeviceSettings`]), apart from the
//! iPhone alerts, which the host sends.

use crate::device::zpx;
use std::sync::Mutex;
use std::time::Duration;

use gpui::{
    App, AppContext, Bounds, ClickEvent, Context, Entity, FontWeight, Global, Hsla, KeyBinding,
    ScrollHandle, SharedString, Window, WindowBounds, WindowHandle, WindowOptions, actions, div,
    prelude::*, px, size,
};
use hoomate_client::{Client, Event, Status};
use hoomate_core::Workspace;
use hoomate_core::choices::{
    ASK, FILES, IDLE, KEEP_CHATS, KEYS, MISSED, OPEN_TO, SECTIONS, ask_help,
};
use hoomate_protocol::{
    AgentSettings, Channel, ClientMessage, Group, ModelChoice, PostToChannel, QuietHours, Settings,
};

use crate::device::{Density, DeviceSettings, TextSize, ThemeChoice};
use crate::field::{Field, FieldEvent};
use crate::theme::Theme;

actions!(hoomate_settings, [OpenSettings, CloseSettings]);

pub fn bindings() -> Vec<KeyBinding> {
    let w = |mac: &'static str, other: &'static str| {
        if cfg!(target_os = "macos") {
            mac
        } else {
            other
        }
    };
    vec![
        KeyBinding::new(w("cmd-,", "ctrl-,"), OpenSettings, None),
        KeyBinding::new("escape", CloseSettings, Some("Settings")),
        KeyBinding::new(w("cmd-w", "ctrl-w"), CloseSettings, Some("Settings")),
    ]
}

// ---- the connection the window uses ------------------------------------------------------------

/// The main window's connection, for the Settings window (set on every connect).
static CLIENT: Mutex<Option<Client>> = Mutex::new(None);
/// Answers meant for the Settings window: refusals and channel instructions.
static INBOX: Mutex<Vec<Event>> = Mutex::new(Vec::new());
/// Refusals for the main window, which shows one after its own sidebar requests.
static REFUSALS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The channel the next Settings window (or the open one) shows in Channels.
static WANT_CHANNEL: Mutex<Option<String>> = Mutex::new(None);

pub fn set_client(c: Option<Client>) {
    if let Ok(mut slot) = CLIENT.lock() {
        *slot = c;
    }
}

fn client() -> Option<Client> {
    CLIENT.lock().ok().and_then(|c| c.clone())
}

/// The client's listener: keeps what the Settings window needs (the last few).
pub fn listener() -> hoomate_client::Listener {
    Box::new(|e| {
        if let Event::Refused(reason) = &e
            && let Ok(mut r) = REFUSALS.lock()
        {
            if r.len() >= 4 {
                r.remove(0);
            }
            r.push(reason.clone());
        }
        if matches!(e, Event::Refused(_) | Event::Instructions { .. })
            && let Ok(mut inbox) = INBOX.lock()
        {
            if inbox.len() >= 16 {
                inbox.remove(0);
            }
            inbox.push(e);
        }
    })
}

/// What the host refused since the last look, for the main window.
pub fn take_refusals() -> Vec<String> {
    REFUSALS
        .lock()
        .map(|mut r| std::mem::take(&mut *r))
        .unwrap_or_default()
}

/// The page the next Settings window (or the open one) shows.
static WANT_SECTION: Mutex<Option<Section>> = Mutex::new(None);

/// Opens Settings on a page, by its id in `hoomate_core::choices::SECTIONS`.
pub fn open_section(cx: &mut App, id: &str) {
    if let (Some(s), Ok(mut w)) = (Section::by_id(id), WANT_SECTION.lock()) {
        *w = Some(s);
    }
    open(cx);
}

/// Opens Settings › Channels on a channel (the sidebar's "Channel settings").
pub fn open_channel(cx: &mut App, channel_id: String) {
    if let Ok(mut w) = WANT_CHANNEL.lock() {
        *w = Some(channel_id);
    }
    open(cx);
}

fn take_inbox() -> Vec<Event> {
    INBOX
        .lock()
        .map(|mut i| std::mem::take(&mut *i))
        .unwrap_or_default()
}

/// The window, once open: ⌘, brings it forward instead of opening another.
struct Open(WindowHandle<SettingsView>);
impl Global for Open {}

/// Opens the Settings window, or brings it forward.
pub fn open(cx: &mut App) {
    if let Some(Open(h)) = cx.try_global::<Open>() {
        let h = *h;
        if h.update(cx, |_, window, _| window.activate_window())
            .is_ok()
        {
            return;
        }
    }
    let bounds = Bounds::centered(None, size(px(900.), px(640.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("Settings".into()),
            ..Default::default()
        }),
        app_id: Some("dev.hoomate.Hoomate".into()),
        window_min_size: Some(size(px(640.), px(420.))),
        ..Default::default()
    };
    let opening = cx.open_window(options, |window, cx| {
        cx.new(|cx| SettingsView::new(window, cx))
    });
    cx.spawn(async move |cx| match opening.await {
        Ok(h) => cx.update(|cx| cx.set_global(Open(h))),
        Err(e) => eprintln!("hoomate-desktop: could not open Settings: {e}"),
    })
    .detach();
}

// ---- the page ----------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    General,
    Workstation,
    Permissions,
    Channels,
    Agents,
    Approvals,
    Notifications,
    Appearance,
    Keyboard,
    About,
}

impl Section {
    /// In the order of `hoomate_core::choices::SECTIONS`.
    const ALL: [Section; 10] = [
        Section::General,
        Section::Workstation,
        Section::Permissions,
        Section::Channels,
        Section::Agents,
        Section::Approvals,
        Section::Notifications,
        Section::Appearance,
        Section::Keyboard,
        Section::About,
    ];

    fn id(self) -> &'static str {
        match self {
            Section::General => "general",
            Section::Workstation => "workstation",
            Section::Permissions => "permissions",
            Section::Channels => "channels",
            Section::Agents => "agents",
            Section::Approvals => "approvals",
            Section::Notifications => "notifications",
            Section::Appearance => "appearance",
            Section::Keyboard => "keyboard",
            Section::About => "about",
        }
    }

    fn by_id(id: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.id() == id)
    }

    /// Emoji and name, from the core's list.
    fn title(self) -> (&'static str, &'static str) {
        SECTIONS
            .iter()
            .find(|s| s.0 == self.id())
            .map(|s| (s.1, s.2))
            .unwrap_or(("", ""))
    }
}

/// Emoji offered for groups and channels.
const EMOJI: [&str; 24] = [
    "🏠", "💼", "🏡", "🌱", "📚", "🧪", "🛠️", "💡", "🎨", "🎵", "✈️", "🧾", "💰", "❤️", "📦", "🗂️",
    "🤖", "📝", "🚀", "🔒", "🧠", "📈", "🎮", "🍳",
];

/// What the emoji picker is for.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Picking {
    Group(String),
    Channel(String),
}

pub struct SettingsView {
    theme: Theme,
    ws: Workspace,
    status: Status,
    connected: bool,
    section: Section,
    /// The channel whose page is open in Channels.
    channel: Option<String>,
    /// The group being renamed, or that a new channel is being added to.
    renaming: Option<String>,
    adding_to: Option<String>,
    picking: Option<Picking>,
    /// An open drop-down list, by name.
    menu: Option<&'static str>,
    /// A line at the top: what the host refused, or what was saved.
    notice: Option<(bool, String)>,
    name: Entity<Field>,
    description: Entity<Field>,
    folder: Entity<Field>,
    instructions: Entity<Field>,
    /// The channel agent's session line was copied (reset when another channel opens).
    session_copied: bool,
    instructions_path: String,
    instructions_dirty: bool,
    new_group: Entity<Field>,
    new_channel: Entity<Field>,
    group_name: Entity<Field>,
    ntfy_server: Entity<Field>,
    ntfy_topic: Entity<Field>,
    scroll: ScrollHandle,
    focus: gpui::FocusHandle,
}

impl SettingsView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = crate::theme::current(window, cx);
        let field = |cx: &mut Context<Self>, ph: &'static str| {
            cx.new(|cx| Field::new("", theme, cx).scrolling().placeholder(ph))
        };
        let name = field(cx, "Channel name");
        let description = field(cx, "What this channel is for");
        let folder = field(cx, "~/hoomate/channels/…");
        let instructions = cx.new(|cx| {
            Field::new("", theme, cx)
                .multiline()
                .placeholder("Every task in this channel reads these.")
        });
        let new_group = field(cx, "New group name");
        let new_channel = field(cx, "New channel name");
        let group_name = field(cx, "Group name");
        let ntfy_server = field(cx, "https://ntfy.sh");
        let ntfy_topic = field(cx, "Topic (your phone subscribes to it)");

        cx.subscribe_in(&name, window, |this, _, e: &FieldEvent, _, cx| {
            if let FieldEvent::Done = e {
                this.save_channel(cx);
            }
        })
        .detach();
        cx.subscribe_in(&description, window, |this, _, e: &FieldEvent, _, cx| {
            if let FieldEvent::Done = e {
                this.save_channel(cx);
            }
        })
        .detach();
        cx.subscribe_in(&folder, window, |this, _, e: &FieldEvent, _, cx| {
            if let FieldEvent::Done = e {
                this.save_channel(cx);
            }
        })
        .detach();
        cx.subscribe_in(&instructions, window, |this, _, e: &FieldEvent, _, cx| {
            if let FieldEvent::Changed = e {
                this.instructions_dirty = true;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&new_group, window, |this, _, e: &FieldEvent, _, cx| {
            if let FieldEvent::Done = e {
                this.add_group(cx);
            }
        })
        .detach();
        cx.subscribe_in(
            &new_channel,
            window,
            |this, _, e: &FieldEvent, _, cx| match e {
                FieldEvent::Done => this.add_channel(cx),
                FieldEvent::Cancel => {
                    this.adding_to = None;
                    cx.notify();
                }
                FieldEvent::Changed => {}
            },
        )
        .detach();
        cx.subscribe_in(
            &group_name,
            window,
            |this, _, e: &FieldEvent, _, cx| match e {
                FieldEvent::Done => this.rename_group(cx),
                FieldEvent::Cancel => {
                    this.renaming = None;
                    cx.notify();
                }
                FieldEvent::Changed => {}
            },
        )
        .detach();
        for f in [&ntfy_server, &ntfy_topic] {
            cx.subscribe_in(f, window, |this, _, e: &FieldEvent, _, cx| {
                if let FieldEvent::Done = e {
                    this.save_alerts(cx);
                }
            })
            .detach();
        }
        cx.observe_window_appearance(window, |this, window, cx| {
            this.set_theme(crate::theme::current(window, cx), cx);
        })
        .detach();
        cx.observe_global_in::<DeviceSettings>(window, |this, window, cx| {
            this.set_theme(crate::theme::current(window, cx), cx);
        })
        .detach();
        cx.on_release(|_, cx| {
            if cx.has_global::<Open>() {
                cx.remove_global::<Open>();
            }
        })
        .detach();

        let mut this = SettingsView {
            theme,
            ws: Workspace::default(),
            status: Status::Connecting,
            connected: false,
            section: Section::Channels,
            channel: None,
            renaming: None,
            adding_to: None,
            picking: None,
            menu: None,
            notice: None,
            name,
            description,
            folder,
            instructions,
            session_copied: false,
            instructions_path: String::new(),
            instructions_dirty: false,
            new_group,
            new_channel,
            group_name,
            ntfy_server,
            ntfy_topic,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
        };
        // Drop answers meant for an earlier window.
        take_inbox();
        this.poll(cx);
        this.fill_alerts(cx);
        window.focus(&this.focus, cx);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                // As in the main window: a changed poll also refreshes the window itself.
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
        for f in [
            &self.name,
            &self.description,
            &self.folder,
            &self.instructions,
            &self.new_group,
            &self.new_channel,
            &self.group_name,
            &self.ntfy_server,
            &self.ntfy_topic,
        ] {
            f.update(cx, |f, cx| f.set_theme(theme, cx));
        }
        cx.notify();
    }

    /// Looks at the client; `true` when anything changed and the window should be drawn again.
    fn poll(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        match client() {
            Some(c) => {
                let status = c.status();
                if status != self.status {
                    self.status = status;
                    changed = true;
                }
                let rev = c.with_workspace(|ws| ws.rev);
                if rev != self.ws.rev || !self.connected {
                    self.ws = c.workspace();
                    self.ws.at_laptop = crate::permissions::at_laptop();
                    self.connected = self.ws.workstation.is_some();
                    changed = true;
                }
                let away = c.with_workspace(|ws| ws.away);
                changed |= away != self.ws.away;
                self.ws.away = away;
            }
            None => {
                if self.connected {
                    self.connected = false;
                    changed = true;
                }
            }
        }
        if self.connected
            && let Some(id) = WANT_CHANNEL.lock().ok().and_then(|mut w| w.take())
        {
            self.section = Section::Channels;
            self.open_channel(&id, cx);
            changed = true;
        }
        if let Some(section) = WANT_SECTION.lock().ok().and_then(|mut w| w.take()) {
            self.section = section;
            self.channel = None;
            changed = true;
        }
        for e in take_inbox() {
            match e {
                Event::Refused(reason) => self.notice = Some((false, reason)),
                Event::Instructions {
                    channel_id,
                    path,
                    text,
                } if self.channel.as_deref() == Some(channel_id.as_str()) => {
                    self.instructions_path = path;
                    self.instructions_dirty = false;
                    self.instructions.update(cx, |f, cx| f.set_text(&text, cx));
                }
                _ => {}
            }
            changed = true;
        }
        if changed {
            cx.notify();
        }
        changed
    }

    fn send(&mut self, m: ClientMessage) -> bool {
        let sent = client().map(|c| c.send(&m));
        match sent {
            Some(Ok(())) => {
                self.notice = None;
                true
            }
            _ => {
                self.notice = Some((false, "Not connected to the host; nothing changed.".into()));
                false
            }
        }
    }

    fn settings(&self) -> Settings {
        self.ws.settings.clone()
    }

    fn set_settings(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Settings)) {
        let mut s = self.settings();
        f(&mut s);
        self.menu = None;
        if self.send(ClientMessage::SetSettings {
            settings: s.clone(),
        }) {
            // Shown at once; the host's change confirms it.
            self.ws.settings = s;
        }
        cx.notify();
    }

    // ---- channels ----

    fn open_channel(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(c) = self.ws.channel(id).cloned() else {
            return;
        };
        self.channel = Some(c.id.clone());
        self.picking = None;
        self.menu = None;
        self.instructions_path.clear();
        self.instructions_dirty = false;
        self.session_copied = false;
        self.name.update(cx, |f, cx| f.set_text(&c.name, cx));
        self.description
            .update(cx, |f, cx| f.set_text(&c.description, cx));
        self.folder.update(cx, |f, cx| f.set_text(&c.folder, cx));
        self.instructions.update(cx, |f, cx| f.set_text("", cx));
        self.send(ClientMessage::ReadInstructions {
            channel_id: c.id.clone(),
        });
        self.scroll.set_offset(gpui::point(zpx(0.), zpx(0.)));
        cx.notify();
    }

    fn edit_channel(&mut self, id: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut Channel)) {
        let Some(mut c) = self.ws.channel(id).cloned() else {
            return;
        };
        f(&mut c);
        self.menu = None;
        self.picking = None;
        self.send(ClientMessage::EditChannel {
            channel: Box::new(c),
        });
        cx.notify();
    }

    fn save_channel(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.channel.clone() else {
            return;
        };
        let name = self.name.read(cx).text().trim().to_string();
        let description = self.description.read(cx).text().trim().to_string();
        let folder = self.folder.read(cx).text().trim().to_string();
        self.edit_channel(&id, cx, |c| {
            c.name = name;
            c.description = description;
            c.folder = folder;
        });
        self.notice = Some((true, "Saved.".into()));
    }

    fn save_instructions(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.channel.clone() else {
            return;
        };
        let text = self.instructions.read(cx).text().to_string();
        if self.send(ClientMessage::WriteInstructions {
            channel_id: id,
            text,
        }) {
            self.notice = Some((true, "Instructions saved.".into()));
        }
        cx.notify();
    }

    fn edit_group(&mut self, id: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut Group)) {
        let Some(mut g) = self.ws.group(id).cloned() else {
            return;
        };
        f(&mut g);
        self.picking = None;
        self.send(ClientMessage::EditGroup { group: g });
        cx.notify();
    }

    fn rename_group(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.renaming.take() else {
            return;
        };
        let name = self.group_name.read(cx).text().trim().to_string();
        self.edit_group(&id, cx, |g| g.name = name);
    }

    fn add_group(&mut self, cx: &mut Context<Self>) {
        let name = self.new_group.read(cx).text().trim().to_string();
        if name.is_empty() {
            return;
        }
        if self.send(ClientMessage::AddGroup {
            name,
            emoji: String::new(),
        }) {
            self.new_group.update(cx, |f, cx| f.set_text("", cx));
        }
        cx.notify();
    }

    fn add_channel(&mut self, cx: &mut Context<Self>) {
        let Some(gid) = self.adding_to.clone() else {
            return;
        };
        let Some(group) = self.ws.group(&gid).map(|g| g.name.clone()) else {
            return;
        };
        let name = self.new_channel.read(cx).text().trim().to_string();
        if name.is_empty() {
            return;
        }
        if self.send(ClientMessage::AddChannel {
            group,
            name,
            folder: None,
            emoji: String::new(),
            description: String::new(),
            group_emoji: String::new(),
            group_id: None,
        }) {
            self.new_channel.update(cx, |f, cx| f.set_text("", cx));
            self.adding_to = None;
        }
        cx.notify();
    }

    // ---- alerts ----

    fn fill_alerts(&mut self, cx: &mut Context<Self>) {
        let a = self.ws.settings.alerts.clone();
        self.ntfy_server
            .update(cx, |f, cx| f.set_text(&a.ntfy_server, cx));
        self.ntfy_topic
            .update(cx, |f, cx| f.set_text(&a.ntfy_topic, cx));
    }

    fn save_alerts(&mut self, cx: &mut Context<Self>) {
        let server = self.ntfy_server.read(cx).text().trim().to_string();
        let topic = self.ntfy_topic.read(cx).text().trim().to_string();
        self.set_settings(cx, |s| {
            s.alerts.ntfy_server = server;
            s.alerts.ntfy_topic = topic;
        });
        self.notice = Some((true, "iPhone alerts saved.".into()));
    }
}

// ---- controls -----------------------------------------------------------------------------------

impl SettingsView {
    fn heading(&self, text: &str) -> gpui::Div {
        div()
            .pt(zpx(14.))
            .pb(zpx(6.))
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.theme.muted)
            .child(text.to_uppercase())
    }

    fn group_box(&self) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .rounded(zpx(8.))
            .border_1()
            .border_color(self.theme.border)
            .mb(zpx(10.))
    }

    /// A row: the label (and a small help line) on the left, the control on the right.
    fn row(
        &self,
        label: impl Into<SharedString>,
        help: Option<&str>,
        control: impl IntoElement,
    ) -> gpui::Div {
        let t = self.theme;
        div()
            .px(zpx(12.))
            .py(zpx(9.))
            .flex()
            .items_center()
            .gap(zpx(12.))
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(zpx(2.))
                    .child(div().text_sm().text_color(t.text).child(label.into()))
                    .children(
                        help.map(|h| div().text_xs().text_color(t.muted).child(h.to_string())),
                    ),
            )
            .child(control)
    }

    fn toggle(
        &self,
        id: impl Into<SharedString>,
        on: bool,
        cx: &mut Context<Self>,
        flip: impl Fn(&mut Self, bool, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(gpui::ElementId::Name(id.into()))
            .w(zpx(36.))
            .h(zpx(20.))
            .flex_none()
            .rounded_full()
            .p(zpx(2.))
            .flex()
            .when(on, |d| d.justify_end())
            .bg(if on { t.accent } else { t.hover })
            .border_1()
            .border_color(if on { t.accent } else { t.border })
            .cursor_pointer()
            .child(
                div()
                    .size(zpx(14.))
                    .rounded_full()
                    .bg(if on { t.on_accent } else { t.muted }),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                flip(this, !on, cx);
                cx.notify();
            }))
    }

    /// A segmented control: `pick` gets the chosen index.
    fn segments(
        &self,
        id: &'static str,
        labels: Vec<String>,
        chosen: Option<usize>,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let pick = std::rc::Rc::new(pick);
        div()
            .flex()
            .flex_none()
            .p(zpx(2.))
            .rounded(zpx(7.))
            .bg(t.hover)
            .children(labels.into_iter().enumerate().map(|(i, l)| {
                let on = chosen == Some(i);
                let pick = pick.clone();
                div()
                    .id((id, i))
                    .px(zpx(9.))
                    .py(zpx(3.))
                    .rounded(zpx(5.))
                    .text_xs()
                    .cursor_pointer()
                    .when(on, |d| {
                        d.bg(t.bg)
                            .text_color(t.text)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!on, |d| {
                        d.text_color(t.muted).hover(|s| s.text_color(t.text))
                    })
                    .child(l)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        pick(this, i, cx);
                        cx.notify();
                    }))
            }))
    }

    /// A drop-down: the chosen label, and the list under it while open.
    fn dropdown(
        &self,
        name: &'static str,
        labels: Vec<String>,
        chosen: usize,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let open = self.menu == Some(name);
        let pick = std::rc::Rc::new(pick);
        let current = labels.get(chosen).cloned().unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .items_end()
            .flex_none()
            .child(
                div()
                    .id(name)
                    .min_w(zpx(160.))
                    .px(zpx(10.))
                    .py(zpx(4.))
                    .rounded(zpx(6.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.bg)
                    .text_sm()
                    .text_color(t.text)
                    .cursor_pointer()
                    .flex()
                    .justify_between()
                    .gap(zpx(8.))
                    .child(current)
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(if open { "▴" } else { "▾" }),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.menu = if this.menu == Some(name) {
                            None
                        } else {
                            Some(name)
                        };
                        cx.notify();
                    })),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .mt(zpx(4.))
                        .min_w(zpx(220.))
                        .flex()
                        .flex_col()
                        .rounded(zpx(6.))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.surface)
                        .p(zpx(4.))
                        .children(labels.into_iter().enumerate().map(|(i, l)| {
                            let pick = pick.clone();
                            div()
                                .id((name, i))
                                .px(zpx(8.))
                                .py(zpx(4.))
                                .rounded(zpx(4.))
                                .text_sm()
                                .cursor_pointer()
                                .text_color(t.text)
                                .when(i == chosen, |d| d.bg(t.selection))
                                .hover(|s| s.bg(t.hover))
                                .child(l)
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.menu = None;
                                    pick(this, i, cx);
                                    cx.notify();
                                }))
                        })),
                )
            })
    }

    fn button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        danger: bool,
        enabled: bool,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(gpui::ElementId::Name(id.into()))
            .flex_none()
            .px(zpx(10.))
            .py(zpx(4.))
            .rounded(zpx(6.))
            .border_1()
            .border_color(t.border)
            .bg(t.bg)
            .text_sm()
            .text_color(if danger { t.red } else { t.text })
            .child(label.into())
            .when(!enabled, |d| d.opacity(0.4))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        on(this, cx);
                        cx.notify();
                    }))
            })
    }

    fn input(&self, field: &Entity<Field>, width: f32) -> impl IntoElement {
        let t = self.theme;
        div()
            .w(zpx(width))
            .flex_none()
            .px(zpx(8.))
            .py(zpx(4.))
            .rounded(zpx(6.))
            .border_1()
            .border_color(t.border)
            .bg(t.bg)
            .text_sm()
            .child(field.clone())
    }

    fn note(&self, text: &str) -> gpui::Div {
        let t = self.theme;
        div()
            .px(zpx(12.))
            .py(zpx(8.))
            .text_xs()
            .text_color(t.amber)
            .bg(t.amber_soft)
            .rounded(zpx(6.))
            .mb(zpx(10.))
            .child(text.to_string())
    }

    fn emoji_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div()
            .p(zpx(8.))
            .m(zpx(8.))
            .rounded(zpx(8.))
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .flex()
            .flex_wrap()
            .gap(zpx(4.))
            .children(
                EMOJI
                    .iter()
                    .copied()
                    .chain(std::iter::once(""))
                    .enumerate()
                    .map(|(i, e)| {
                        div()
                            .id(("emoji", i))
                            .size(zpx(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(zpx(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .when(e.is_empty(), |d| {
                                d.w(zpx(52.)).text_xs().text_color(t.muted)
                            })
                            .child(if e.is_empty() { "None" } else { e })
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                let emoji = e.to_string();
                                match this.picking.clone() {
                                    Some(Picking::Group(id)) => {
                                        this.edit_group(&id, cx, |g| g.emoji = emoji)
                                    }
                                    Some(Picking::Channel(id)) => {
                                        this.edit_channel(&id, cx, |c| c.emoji = emoji)
                                    }
                                    None => {}
                                }
                            }))
                    }),
            )
    }

    fn emoji_button(
        &self,
        id: impl Into<SharedString>,
        emoji: &str,
        what: Picking,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(gpui::ElementId::Name(id.into()))
            .size(zpx(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(zpx(6.))
            .border_1()
            .border_color(t.border)
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .text_color(t.muted)
            .child(if emoji.is_empty() {
                "＋".to_string()
            } else {
                emoji.to_string()
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.picking = if this.picking.as_ref() == Some(&what) {
                    None
                } else {
                    Some(what.clone())
                };
                cx.notify();
            }))
    }
}

// ---- sections -----------------------------------------------------------------------------------

fn effort_label(e: &str) -> String {
    let mut c = e.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// The efforts to offer for `model` (its own, or the usual three).
fn efforts_for(models: &[ModelChoice], model: Option<&str>) -> Vec<String> {
    let listed = model
        .and_then(|m| models.iter().find(|c| c.id == m))
        .or_else(|| models.first())
        .map(|m| m.efforts.clone())
        .unwrap_or_default();
    if listed.is_empty() {
        vec!["low".into(), "medium".into(), "high".into()]
    } else {
        listed
    }
}

fn model_name(models: &[ModelChoice], id: &str) -> String {
    models
        .iter()
        .find(|m| m.id == id)
        .map(|m| m.name.clone())
        .unwrap_or_else(|| id.to_string())
}

/// One of the notification toggles: id, label, now, and how to set it.
type NotifyToggle = (
    &'static str,
    &'static str,
    bool,
    fn(&mut crate::device::Notify, bool),
);

const QUIET: [Option<QuietHours>; 3] = [
    None,
    Some(QuietHours {
        from: 22 * 60,
        to: 7 * 60,
    }),
    Some(QuietHours {
        from: 23 * 60,
        to: 8 * 60,
    }),
];

fn quiet_label(q: Option<QuietHours>) -> String {
    match q {
        None => "Off".into(),
        Some(q) => format!(
            "{} to {}",
            hoomate_protocol::clock(q.from),
            hoomate_protocol::clock(q.to)
        ),
    }
}

impl SettingsView {
    fn agents(&self, cx: &mut Context<Self>) -> gpui::Div {
        let s = self.settings();
        let a: AgentSettings = s.agents.clone();
        let models = self.ws.models.clone();
        let mut model_labels = vec!["Host default".to_string()];
        model_labels.extend(models.iter().map(|m| m.name.clone()));
        let model_at = a
            .model
            .as_deref()
            .and_then(|m| models.iter().position(|c| c.id == m).map(|i| i + 1))
            .unwrap_or(0);
        if model_at == 0
            && let Some(m) = &a.model
        {
            // A model the host no longer lists: still show it.
            model_labels[0] = format!("{} (not listed)", m);
        }
        let efforts = efforts_for(&models, a.model.as_deref());
        let effort_at = a
            .effort
            .as_deref()
            .and_then(|e| efforts.iter().position(|x| x == e));
        let idle_at = IDLE.iter().position(|(m, _)| *m == a.idle_minutes);
        let running = a.max_running;
        let models_for_pick = models.clone();
        let efforts_for_pick = efforts.clone();
        let box_ = self
            .group_box()
            .child(self.row(
                "Channel agent starts tasks without asking",
                Some("Off: it offers to start a task or just answer first."),
                self.toggle("start", a.start_without_asking, cx, |this, on, cx| {
                    this.set_settings(cx, |s| s.agents.start_without_asking = on)
                }),
            ))
            .child(self.row(
                "Show",
                Some("Final answer: each turn's last words, no code or commands."),
                self.segments(
                    "post",
                    vec!["Final answer".into(), "Every step".into()],
                    Some(match a.post {
                        PostToChannel::ResultsAndAsks => 0,
                        PostToChannel::Everything => 1,
                    }),
                    cx,
                    |this, i, cx| {
                        this.set_settings(cx, |s| {
                            s.agents.post = if i == 0 {
                                PostToChannel::ResultsAndAsks
                            } else {
                                PostToChannel::Everything
                            }
                        })
                    },
                ),
            ))
            .child(self.row(
                "Default model",
                (models.is_empty()).then_some("hoocode has not listed its models yet."),
                self.dropdown("model", model_labels, model_at, cx, move |this, i, cx| {
                    let m = if i == 0 {
                        None
                    } else {
                        models_for_pick.get(i - 1).map(|m| m.id.clone())
                    };
                    this.set_settings(cx, |s| s.agents.model = m)
                }),
            ))
            .child(self.row(
                "Reasoning effort",
                None,
                self.segments(
                    "effort",
                    efforts.iter().map(|e| effort_label(e)).collect(),
                    effort_at,
                    cx,
                    move |this, i, cx| {
                        let e = efforts_for_pick.get(i).cloned();
                        this.set_settings(cx, |s| s.agents.effort = e)
                    },
                ),
            ))
            .child(self.row(
                "Tasks running at once on this machine",
                Some("No limit per channel. Tasks waiting on you or stopped free their place; the rest queue."),
                div()
                    .flex()
                    .items_center()
                    .gap(zpx(6.))
                    .child(self.button("run-less", "−", false, running > 1, cx, move |this, cx| {
                        this.set_settings(cx, |s| s.agents.max_running = running - 1)
                    }))
                    .child(
                        div()
                            .w(zpx(28.))
                            .text_center()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(self.theme.text)
                            .child(running.to_string()),
                    )
                    .child(self.button("run-more", "+", false, running < 16, cx, move |this, cx| {
                        this.set_settings(cx, |s| s.agents.max_running = running + 1)
                    })),
            ))
            .child(self.row(
                "Close idle sessions after",
                Some("A closed session resumes when the task gets a message."),
                self.segments(
                    "idle",
                    IDLE.iter().map(|(_, l)| l.to_string()).collect(),
                    idle_at,
                    cx,
                    |this, i, cx| this.set_settings(cx, |s| s.agents.idle_minutes = IDLE[i].0),
                ),
            ))
            .child(self.row(
                "A chat archives itself after",
                Some("Counted from its last message. Pinned chats and channels stay."),
                self.segments(
                    "keep-chats",
                    KEEP_CHATS.iter().map(|(_, l)| l.to_string()).collect(),
                    KEEP_CHATS.iter().position(|(k, _)| *k == a.keep_chats),
                    cx,
                    |this, i, cx| {
                        this.set_settings(cx, |s| s.agents.keep_chats = KEEP_CHATS[i].0)
                    },
                ),
            ))
            .child(self.row(
                "When the laptop was asleep at a schedule's time",
                None,
                self.segments(
                    "missed",
                    MISSED.iter().map(|(_, l)| l.to_string()).collect(),
                    MISSED.iter().position(|(m, _)| *m == a.missed),
                    cx,
                    |this, i, cx| this.set_settings(cx, |s| s.agents.missed = MISSED[i].0),
                ),
            ));
        div().child(box_)
    }

    fn approvals(&self, cx: &mut Context<Self>) -> gpui::Div {
        let s = self.settings();
        let ap = s.approvals.clone();
        let t = self.theme;
        let checks = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(zpx(6.))
            .max_w(zpx(380.))
            .children(
                ap.always_ask
                    .items()
                    .into_iter()
                    .enumerate()
                    .map(|(i, (label, on))| {
                        div()
                            .id(("always", i))
                            .px(zpx(8.))
                            .py(zpx(3.))
                            .rounded(zpx(6.))
                            .border_1()
                            .border_color(if on { t.accent } else { t.border })
                            .bg(if on { t.selection } else { t.bg })
                            .text_xs()
                            .text_color(t.text)
                            .cursor_pointer()
                            .child(format!("{} {label}", if on { "☑" } else { "☐" }))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.set_settings(cx, |s| s.approvals.always_ask.set(i, !on))
                            }))
                    }),
            );
        div()
            .child(
                self.group_box()
                    .child(self.row(
                        "When a task wants to run a command or change files",
                        Some(ask_help(ap.ask)),
                        self.segments(
                            "ask",
                            ASK.iter().map(|(_, l)| l.to_string()).collect(),
                            ASK.iter().position(|(a, _)| *a == ap.ask),
                            cx,
                            |this, i, cx| this.set_settings(cx, |s| s.approvals.ask = ASK[i].0),
                        ),
                    ))
                    .child(self.row("Always ask before", None, checks))
                    .child(self.row(
                        "File access",
                        Some("Channel folder only: edits stay in the folder; reading is not limited."),
                        self.segments(
                            "files",
                            FILES.iter().map(|(_, l)| l.to_string()).collect(),
                            FILES.iter().position(|(f, _)| *f == ap.files),
                            cx,
                            |this, i, cx| {
                                this.set_settings(cx, |s| s.approvals.files = FILES[i].0)
                            },
                        ),
                    )),
            )
            .child(self.note(
                "The agent is told to ask first before the steps ticked above. hoocode doesn't enforce this.",
            ))
            .child(self.note(
                "File access limits what hoocode's own file edits can change. It does not limit shell commands: a command a task runs can still reach outside the channel folder.",
            ))
            .child(
                div()
                    .text_xs()
                    .text_color(t.muted)
                    .child("Channels can set their own approvals in Channels › Edit."),
            )
    }

    fn notifications(&self, cx: &mut Context<Self>) -> gpui::Div {
        let d = cx.global::<DeviceSettings>().notify.clone();
        let alerts = self.settings().alerts;
        let toggles: [NotifyToggle; 4] = [
            ("n-needs", "🙋 Needs you", d.needs_you, |n, on| {
                n.needs_you = on
            }),
            ("n-done", "✅ Done", d.done, |n, on| n.done = on),
            ("n-stopped", "⏸️ Stopped", d.stopped, |n, on| {
                n.stopped = on
            }),
            ("n-started", "🔄 Started", d.started, |n, on| {
                n.started = on
            }),
        ];
        let mut box_ = self.group_box();
        for (id, label, on, set) in toggles {
            box_ = box_.child(self.row(
                label,
                None,
                self.toggle(id, on, cx, move |_, on, cx| {
                    DeviceSettings::update(cx, |s| set(&mut s.notify, on))
                }),
            ));
        }
        let mornings: [Option<u16>; 4] = [None, Some(7 * 60), Some(8 * 60), Some(9 * 60)];
        box_ = box_
            .child(self.row(
                "Quiet hours",
                Some("No notifications on this machine in these hours."),
                self.segments(
                    "quiet",
                    QUIET.iter().map(|q| quiet_label(*q)).collect(),
                    QUIET.iter().position(|q| *q == d.quiet),
                    cx,
                    |_, i, cx| DeviceSettings::update(cx, |s| s.notify.quiet = QUIET[i]),
                ),
            ))
            .child(self.row(
                "Morning line in Home",
                Some("From this hour until noon, Home starts with a line on how your tasks stand."),
                self.segments(
                    "morning",
                    mornings
                        .iter()
                        .map(|m| m.map(hoomate_protocol::clock).unwrap_or_else(|| "Off".into()))
                        .collect(),
                    mornings.iter().position(|m| *m == d.morning),
                    cx,
                    move |_, i, cx| DeviceSettings::update(cx, |s| s.notify.morning = mornings[i]),
                ),
            ));
        let phone = self
            .group_box()
            .child(self.row(
                "ntfy server",
                Some("Sent by the host. Needs you only."),
                self.input(&self.ntfy_server, 260.),
            ))
            .child(self.row("ntfy topic", None, self.input(&self.ntfy_topic, 260.)))
            .child(self.row(
                "Phone quiet hours",
                None,
                self.segments(
                    "pquiet",
                    QUIET.iter().map(|q| quiet_label(*q)).collect(),
                    QUIET.iter().position(|q| *q == alerts.quiet),
                    cx,
                    |this, i, cx| this.set_settings(cx, |s| s.alerts.quiet = QUIET[i]),
                ),
            ))
            .child(self.row(
                if alerts.is_on() {
                    "iPhone alerts are on"
                } else {
                    "iPhone alerts are off"
                },
                Some("Press Enter in a box, or Save."),
                self.button("save-alerts", "Save", false, true, cx, |this, cx| {
                    this.save_alerts(cx)
                }),
            ));
        div()
            .child(self.heading("On this machine"))
            .child(box_)
            .child(self.heading("iPhone alerts (ntfy)"))
            .child(phone)
    }

    fn appearance(&self, cx: &mut Context<Self>) -> gpui::Div {
        let d = cx.global::<DeviceSettings>().clone();
        const THEMES: [(ThemeChoice, &str); 3] = [
            (ThemeChoice::System, "System"),
            (ThemeChoice::Light, "Light"),
            (ThemeChoice::Dark, "Dark"),
        ];
        const DENSITY: [(Density, &str); 2] = [
            (Density::Comfortable, "Comfortable"),
            (Density::Compact, "Compact"),
        ];
        const SIZES: [(TextSize, &str); 3] = [
            (TextSize::Small, "Small"),
            (TextSize::Default, "Default"),
            (TextSize::Large, "Large"),
        ];
        div().child(
            self.group_box()
                .child(self.row(
                    "Theme",
                    None,
                    self.segments(
                        "theme",
                        THEMES.iter().map(|(_, l)| l.to_string()).collect(),
                        THEMES.iter().position(|(c, _)| *c == d.theme),
                        cx,
                        |_, i, cx| DeviceSettings::update(cx, |s| s.theme = THEMES[i].0),
                    ),
                ))
                .child(self.row(
                    "Use emoji for states",
                    Some("Off: coloured dots."),
                    self.toggle("emoji-states", d.emoji_states, cx, |_, on, cx| {
                        DeviceSettings::update(cx, |s| s.emoji_states = on)
                    }),
                ))
                .child(self.row(
                    "Show tasks in the sidebar",
                    Some("Off: channels show how many tasks need you."),
                    self.toggle("tree-tasks", d.show_tasks_in_sidebar, cx, |_, on, cx| {
                        DeviceSettings::update(cx, |s| s.show_tasks_in_sidebar = on)
                    }),
                ))
                .child(self.row(
                    "Density",
                    None,
                    self.segments(
                        "density",
                        DENSITY.iter().map(|(_, l)| l.to_string()).collect(),
                        DENSITY.iter().position(|(c, _)| *c == d.density),
                        cx,
                        |_, i, cx| DeviceSettings::update(cx, |s| s.density = DENSITY[i].0),
                    ),
                ))
                .child(self.row(
                    "Text size",
                    None,
                    self.segments(
                        "text-size",
                        SIZES.iter().map(|(_, l)| l.to_string()).collect(),
                        SIZES.iter().position(|(c, _)| *c == d.text_size),
                        cx,
                        |_, i, cx| DeviceSettings::update(cx, |s| s.text_size = SIZES[i].0),
                    ),
                )),
        )
    }

    fn general(&self, cx: &mut Context<Self>) -> gpui::Div {
        let d = cx.global::<DeviceSettings>().clone();
        div().child(self.group_box().child(self.row(
            "On open, show",
            Some("Where you were opens the last channel or chat you had open, else Home."),
            self.segments(
                "open-to",
                OPEN_TO.iter().map(|o| o.to_string()).collect(),
                Some(d.open_to.min(OPEN_TO.len() - 1)),
                cx,
                |_, i, cx| DeviceSettings::update(cx, |s| s.open_to = i),
            ),
        )))
    }

    fn workstation(&self) -> gpui::Div {
        let w = self.ws.workstation.as_ref();
        let name = w
            .map(|w| w.name.clone())
            .unwrap_or_else(|| "Not known yet".into());
        let known = |v: Option<&String>| {
            v.filter(|v| !v.is_empty())
                .cloned()
                .unwrap_or_else(|| "Not known yet".into())
        };
        let host = known(w.map(|w| &w.host_version));
        let info = |s: String| div().text_sm().text_color(self.theme.muted).child(s);
        // The page of a machine that the app looks after says how its background service stands.
        let own = crate::own_host::watched();
        let mut page = self
            .group_box()
            .child(self.row("Name", None, info(name)))
            .children(
                hoomate_core::health::rows(&self.ws, own.as_ref(), crate::app::now_ms())
                    .into_iter()
                    .map(|(name, line)| self.row(name, None, info(line))),
            );
        if let Some(why) = self.status_line() {
            page = page.child(self.row("Connection", None, info(why)));
        }
        div().child(
            page.child(self.row(
                "Version",
                Some("\"Ask once per task\" needs hoocode 1.0.14 or newer."),
                info(format!("hoomate {host}")),
            ))
            .child(self.row("Data folder", None, info("~/.hoomate".into()))),
        )
    }

    /// What the system still has to allow, each with the one button that helps.
    fn permissions(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme;
        let needs = crate::permissions::list(&self.ws);
        if needs.is_empty() {
            return div().child(
                div()
                    .text_sm()
                    .text_color(t.muted)
                    .child("hoomate needs nothing from this computer."),
            );
        }
        let rows = needs.into_iter().map(|n| {
            let about = n.about.clone();
            let state = div()
                .text_sm()
                .text_color(if n.allowed { t.green } else { t.amber })
                .child(n.stands);
            let mut side = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(zpx(10.))
                .child(state);
            if let Some(fix) = n.fix {
                side = side.child(self.button(
                    format!("fix-{}", n.about.key()),
                    fix.label(),
                    false,
                    true,
                    cx,
                    move |this, _| {
                        if let Some(m) = crate::permissions::fix(&about, fix) {
                            this.send(m);
                        }
                    },
                ));
            }
            self.row(n.name.clone(), Some(&n.words), side)
        });
        div().child(self.group_box().children(rows))
    }

    /// Why there is no connection, in words.
    fn status_line(&self) -> Option<String> {
        (!self.status.is_connected()).then(|| self.status.line())
    }

    fn keyboard(&self) -> gpui::Div {
        let t = self.theme;
        let mac = cfg!(target_os = "macos");
        div().child(
            self.group_box()
                .children(KEYS.iter().map(|(on_mac, other, words)| {
                    div()
                        .px(zpx(14.))
                        .py(zpx(8.))
                        .flex()
                        .items_center()
                        .gap(zpx(12.))
                        .border_b_1()
                        .border_color(t.border)
                        .child(div().flex_1().text_sm().child(*words))
                        .child(
                            div()
                                .px(zpx(6.))
                                .py(zpx(1.))
                                .rounded(zpx(4.))
                                .border_1()
                                .border_color(t.border)
                                .bg(t.surface)
                                .text_xs()
                                .text_color(t.muted)
                                .child(if mac { *on_mac } else { *other }),
                        )
                })),
        )
    }

    fn about(&self) -> gpui::Div {
        let host = self
            .ws
            .workstation
            .as_ref()
            .map(|w| w.name.clone())
            .unwrap_or_else(|| "—".into());
        let status = self.status.line();
        let info = |s: String| div().text_sm().text_color(self.theme.muted).child(s);
        div().child(
            self.group_box()
                .child(self.row("Host", None, info(host)))
                .child(self.row("Connection", None, info(status)))
                .child(self.row(
                    "hoomate",
                    None,
                    info(format!(
                        "{} · protocol {}",
                        env!("CARGO_PKG_VERSION"),
                        hoomate_protocol::PROTOCOL_VERSION
                    )),
                ))
                .child(self.row(
                    "Settings files",
                    None,
                    info("Host: ~/.hoomate/settings.json · this machine: device.json".into()),
                )),
        )
    }

    // ---- Channels ----

    fn channels(&self, cx: &mut Context<Self>) -> gpui::Div {
        if let Some(c) = self
            .channel
            .as_ref()
            .and_then(|id| self.ws.channel(id))
            .cloned()
            && !c.archived
        {
            return self.channel_page(c, cx);
        }
        let t = self.theme;
        let mut page = div().child(
            div()
                .flex()
                .items_center()
                .gap(zpx(8.))
                .mb(zpx(12.))
                .child(self.input(&self.new_group, 220.))
                .child(
                    self.button("add-group", "＋ New group", false, true, cx, |this, cx| {
                        this.add_group(cx)
                    }),
                ),
        );
        if let Some(home) = self.ws.home().cloned() {
            page = page.child(self.group_box().child(self.channel_row(&home, cx)));
        }
        for g in self.ws.live_groups().cloned().collect::<Vec<_>>() {
            let gid = g.id.clone();
            let live: Vec<Channel> = self.ws.channels_in(&g.id).cloned().collect();
            let renaming = self.renaming.as_deref() == Some(g.id.as_str());
            let head = div()
                .px(zpx(12.))
                .py(zpx(7.))
                .flex()
                .items_center()
                .gap(zpx(8.))
                .bg(t.panel)
                .rounded_t(zpx(8.))
                .border_b_1()
                .border_color(t.border)
                .child(self.emoji_button(
                    format!("g-emoji-{gid}"),
                    &g.emoji,
                    Picking::Group(gid.clone()),
                    cx,
                ))
                .child(if renaming {
                    div().flex_1().child(self.input(&self.group_name, 240.))
                } else {
                    div()
                        .flex_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text)
                        .child(g.name.clone())
                })
                .child({
                    let (gid, name) = (gid.clone(), g.name.clone());
                    self.button(
                        format!("g-rename-{gid}"),
                        if renaming { "Save" } else { "Rename" },
                        false,
                        true,
                        cx,
                        move |this, cx| {
                            if this.renaming.as_deref() == Some(gid.as_str()) {
                                this.rename_group(cx);
                            } else {
                                this.renaming = Some(gid.clone());
                                this.group_name.update(cx, |f, cx| f.set_text(&name, cx));
                            }
                        },
                    )
                })
                .child({
                    let gid = gid.clone();
                    self.button(
                        format!("g-add-{gid}"),
                        "＋ Channel",
                        false,
                        true,
                        cx,
                        move |this, _| {
                            this.adding_to = Some(gid.clone());
                        },
                    )
                })
                .child({
                    let gid = gid.clone();
                    self.button(
                        format!("g-archive-{gid}"),
                        "Archive",
                        true,
                        live.is_empty(),
                        cx,
                        move |this, cx| this.edit_group(&gid, cx, |g| g.archived = true),
                    )
                });
            let mut gbox = self.group_box().child(head);
            if self.picking == Some(Picking::Group(gid.clone())) {
                gbox = gbox.child(self.emoji_picker(cx));
            }
            if self.adding_to.as_deref() == Some(gid.as_str()) {
                gbox = gbox.child(self.row(
                    "New channel",
                    Some("It gets its own folder. Press Enter to add it."),
                    self.input(&self.new_channel, 240.),
                ));
            }
            if live.is_empty() {
                gbox = gbox.child(
                    div()
                        .px(zpx(12.))
                        .py(zpx(9.))
                        .text_sm()
                        .text_color(t.muted)
                        .child("No channels. A group with none can be archived."),
                );
            }
            for c in &live {
                gbox = gbox.child(self.channel_row(c, cx));
            }
            page = page.child(gbox);
        }
        let groups: Vec<Group> = self
            .ws
            .groups
            .iter()
            .filter(|g| g.archived)
            .cloned()
            .collect();
        let chans: Vec<Channel> = self
            .ws
            .channels
            .iter()
            .filter(|c| c.archived)
            .cloned()
            .collect();
        if !groups.is_empty() || !chans.is_empty() {
            let mut abox = self.group_box();
            for g in groups {
                let gid = g.id.clone();
                abox = abox.child(self.row(
                    format!("{} {}", g.emoji, g.name).trim().to_string(),
                    Some("Group"),
                    self.button(
                        format!("g-restore-{gid}"),
                        "Restore",
                        false,
                        true,
                        cx,
                        move |this, cx| this.edit_group(&gid, cx, |g| g.archived = false),
                    ),
                ));
            }
            for c in chans {
                let cid = c.id.clone();
                let group_live = self.ws.group(&c.group_id).is_some_and(|g| !g.archived);
                abox = abox.child(self.row(
                    format!("{} {}", c.emoji, c.name).trim().to_string(),
                    Some(if group_live {
                        "Channel. Its folder, tasks and history are kept."
                    } else {
                        "Channel. Restore its group first."
                    }),
                    self.button(
                        format!("c-restore-{cid}"),
                        "Restore",
                        false,
                        group_live,
                        cx,
                        move |this, cx| this.edit_channel(&cid, cx, |c| c.archived = false),
                    ),
                ));
            }
            page = page.child(self.heading("Archived")).child(abox);
        }
        page
    }

    fn channel_row(&self, c: &Channel, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let id = c.id.clone();
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(zpx(12.))
                    .py(zpx(7.))
                    .flex()
                    .items_center()
                    .gap(zpx(8.))
                    .border_b_1()
                    .border_color(t.border)
                    .child(self.emoji_button(
                        format!("c-emoji-{id}"),
                        &c.emoji,
                        Picking::Channel(id.clone()),
                        cx,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().text_color(t.text).child(c.name.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.muted)
                                    .truncate()
                                    .child(c.folder.clone()),
                            ),
                    )
                    .child({
                        let id = id.clone();
                        self.button(
                            format!("c-edit-{id}"),
                            "Edit",
                            false,
                            true,
                            cx,
                            move |this, cx| this.open_channel(&id, cx),
                        )
                    }),
            )
            .when(self.picking == Some(Picking::Channel(id.clone())), |d| {
                d.child(self.emoji_picker(cx))
            })
    }

    fn channel_page(&self, c: Channel, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme;
        let id = c.id.clone();
        let host = self.settings();
        let models = self.ws.models.clone();
        let groups: Vec<Group> = self.ws.live_groups().cloned().collect();

        let mut model_labels = vec![format!(
            "Use default ({})",
            host.agents
                .model
                .as_deref()
                .map(|m| model_name(&models, m))
                .unwrap_or_else(|| "host default".into())
        )];
        model_labels.extend(models.iter().map(|m| m.name.clone()));
        let model_at = c
            .model
            .as_deref()
            .and_then(|m| models.iter().position(|x| x.id == m).map(|i| i + 1))
            .unwrap_or(0);
        let efforts = efforts_for(&models, c.model.as_deref().or(host.agents.model.as_deref()));
        let mut effort_labels = vec!["Default".to_string()];
        effort_labels.extend(efforts.iter().map(|e| effort_label(e)));
        let effort_at = match c.effort.as_deref() {
            None => Some(0),
            Some(e) => efforts.iter().position(|x| x == e).map(|i| i + 1),
        };
        let approvals = c.approvals.clone();
        let mut page = div().child(div().mb(zpx(12.)).child(self.button(
            "back",
            "‹ All channels",
            false,
            true,
            cx,
            |this, _| {
                this.channel = None;
                this.picking = None;
                this.menu = None;
            },
        )));
        let mut main = self.group_box().child(
            self.row(
                "Emoji and name",
                Some("Press Enter to save."),
                div()
                    .flex()
                    .gap(zpx(8.))
                    .child(self.emoji_button(
                        "page-emoji",
                        &c.emoji,
                        Picking::Channel(id.clone()),
                        cx,
                    ))
                    .child(self.input(&self.name, 260.)),
            ),
        );
        if self.picking == Some(Picking::Channel(id.clone())) {
            main = main.child(self.emoji_picker(cx));
        }
        main = main.child(self.row(
            "Description",
            Some("Shown under the channel name. Press Enter to save."),
            self.input(&self.description, 340.),
        ));
        if !c.home {
            let gids: Vec<String> = groups.iter().map(|g| g.id.clone()).collect();
            let at = gids.iter().position(|g| *g == c.group_id).unwrap_or(0);
            let id2 = id.clone();
            main = main.child(
                self.row(
                    "Group",
                    None,
                    self.dropdown(
                        "group",
                        groups
                            .iter()
                            .map(|g| format!("{} {}", g.emoji, g.name).trim().to_string())
                            .collect(),
                        at,
                        cx,
                        move |this, i, cx| {
                            if let Some(g) = gids.get(i).cloned() {
                                this.edit_channel(&id2, cx, |c| c.group_id = g)
                            }
                        },
                    ),
                ),
            );
        }
        main = main.child(self.row(
            "Folder",
            Some("The channel agent and its tasks work here. A new folder is made if it is missing; press Enter to save."),
            self.input(&self.folder, 320.),
        ));
        let instructions = div()
            .px(zpx(12.))
            .py(zpx(9.))
            .flex()
            .flex_col()
            .gap(zpx(6.))
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().text_color(t.text).child("Standing instructions"))
                            .child(div().text_xs().text_color(t.muted).child(if self.instructions_path.is_empty() {
                                "The folder's AGENTS.md: hoocode reads it in every session here.".to_string()
                            } else {
                                format!("{} · hoocode reads it in every session here.", self.instructions_path)
                            })),
                    )
                    .child(self.button(
                        "save-instructions",
                        if self.instructions_dirty { "Save" } else { "Saved" },
                        false,
                        self.instructions_dirty,
                        cx,
                        |this, cx| this.save_instructions(cx),
                    )),
            )
            .child(
                div()
                    .min_h(zpx(120.))
                    .px(zpx(8.))
                    .py(zpx(6.))
                    .rounded(zpx(6.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.bg)
                    .text_sm()
                    .child(self.instructions.clone()),
            );
        main = main.child(instructions);
        let id_m = id.clone();
        let models_m = models.clone();
        main = main.child(self.row(
            "Model",
            None,
            self.dropdown(
                "ch-model",
                model_labels,
                model_at,
                cx,
                move |this, i, cx| {
                    let m = if i == 0 {
                        None
                    } else {
                        models_m.get(i - 1).map(|m| m.id.clone())
                    };
                    this.edit_channel(&id_m, cx, |c| c.model = m)
                },
            ),
        ));
        let id_e = id.clone();
        main = main.child(self.row(
            "Reasoning effort",
            None,
            self.segments(
                "ch-effort",
                effort_labels,
                effort_at,
                cx,
                move |this, i, cx| {
                    let e = if i == 0 {
                        None
                    } else {
                        efforts.get(i - 1).cloned()
                    };
                    this.edit_channel(&id_e, cx, |c| c.effort = e)
                },
            ),
        ));
        let id_a = id.clone();
        let host_ap = host.approvals.clone();
        main = main.child(self.row(
            "Approvals",
            Some("Default follows Settings › Approvals."),
            self.segments(
                "ch-approvals",
                vec!["Use default".into(), "Custom".into()],
                Some(if approvals.is_some() { 1 } else { 0 }),
                cx,
                move |this, i, cx| {
                    let ap = (i == 1).then(|| host_ap.clone());
                    this.edit_channel(&id_a, cx, |c| c.approvals = ap)
                },
            ),
        ));
        if let Some(ap) = approvals {
            let (id_1, ap_1) = (id.clone(), ap.clone());
            main = main.child(self.row(
                "When a task wants to run a command or change files",
                Some(ask_help(ap.ask)),
                self.segments(
                    "ch-ask",
                    ASK.iter().map(|(_, l)| l.to_string()).collect(),
                    ASK.iter().position(|(a, _)| *a == ap.ask),
                    cx,
                    move |this, i, cx| {
                        let mut ap = ap_1.clone();
                        ap.ask = ASK[i].0;
                        this.edit_channel(&id_1, cx, |c| c.approvals = Some(ap))
                    },
                ),
            ));
            let (id_2, ap_2) = (id.clone(), ap.clone());
            main = main.child(self.row(
                "File access",
                Some("Channel folder only: edits stay in the folder; reading is not limited."),
                self.segments(
                    "ch-files",
                    FILES.iter().map(|(_, l)| l.to_string()).collect(),
                    FILES.iter().position(|(f, _)| *f == ap.files),
                    cx,
                    move |this, i, cx| {
                        let mut ap = ap_2.clone();
                        ap.files = FILES[i].0;
                        this.edit_channel(&id_2, cx, |c| c.approvals = Some(ap))
                    },
                ),
            ));
        }
        let session = c.session.as_ref().map(|s| s.open_command());
        let copied = self.session_copied;
        main = main.child(
            self.row(
                "Open in hoocode",
                Some("For people who use hoocode in a terminal."),
                match session {
                    Some(cmd) => div()
                        .flex()
                        .items_center()
                        .gap(zpx(8.))
                        .child(
                            div()
                                .max_w(zpx(260.))
                                .truncate()
                                .text_xs()
                                .font_family(crate::app::mono())
                                .text_color(t.muted)
                                .child(cmd.clone()),
                        )
                        .child(self.button(
                            "copy-session",
                            if copied { "Copied" } else { "Copy" },
                            false,
                            true,
                            cx,
                            move |this, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(cmd.clone()));
                                this.session_copied = true;
                            },
                        )),
                    None => div()
                        .max_w(zpx(320.))
                        .text_xs()
                        .text_color(t.muted)
                        .child("Not started yet. It starts with the first ask in the channel."),
                },
            ),
        );
        page = page.child(main);
        if !c.home {
            let id_x = id.clone();
            page = page.child(
                self.group_box().child(self.row(
                    "Archive channel",
                    Some("It leaves the sidebar. Its folder, tasks and history are kept; restore it here. A channel with a running task can't be archived."),
                    self.button("archive", "Archive", true, true, cx, move |this, cx| {
                        this.edit_channel(&id_x, cx, |c| c.archived = true);
                        this.channel = None;
                    }),
                )),
            );
        }
        page
    }
}

impl gpui::Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        window.set_rem_size(cx.global::<DeviceSettings>().rem());
        let nav = div()
            .w(zpx(200.))
            .flex_none()
            .h_full()
            .bg(t.panel)
            .border_r_1()
            .border_color(t.border)
            .pt(zpx(if cfg!(target_os = "macos") { 12. } else { 8. }))
            .px(zpx(8.))
            .flex()
            .flex_col()
            .gap(zpx(2.))
            .children(Section::ALL.into_iter().map(|s| {
                let (emoji, name) = s.title();
                let on = s == self.section;
                div()
                    .id(name)
                    .h(zpx(30.))
                    .px(zpx(8.))
                    .flex()
                    .items_center()
                    .gap(zpx(8.))
                    .rounded(zpx(6.))
                    .cursor_pointer()
                    .text_sm()
                    .text_color(t.text)
                    .when(on, |d| d.bg(t.selection).font_weight(FontWeight::MEDIUM))
                    .when(!on, |d| d.hover(|h| h.bg(t.hover)))
                    .child(emoji)
                    .child(name)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.section = s;
                        this.channel = None;
                        this.picking = None;
                        this.menu = None;
                        this.notice = None;
                        if s == Section::Notifications {
                            this.fill_alerts(cx);
                        }
                        this.scroll.set_offset(gpui::point(zpx(0.), zpx(0.)));
                        cx.notify();
                    }))
            }));
        let (emoji, name) = self.section.title();
        let host_owned = matches!(
            self.section,
            Section::Channels | Section::Agents | Section::Approvals
        );
        let body = if host_owned && !self.connected {
            div().child(self.note(
                "Not connected to the host. These settings live on the host; connect to change them.",
            ))
        } else {
            match self.section {
                Section::Channels => self.channels(cx),
                Section::Agents => self.agents(cx),
                Section::Approvals => self.approvals(cx),
                Section::Notifications => self.notifications(cx),
                Section::Appearance => self.appearance(cx),
                Section::General => self.general(cx),
                Section::Workstation => self.workstation(),
                Section::Permissions => self.permissions(cx),
                Section::Keyboard => self.keyboard(),
                Section::About => self.about(),
            }
        };
        let notice = self.notice.clone().map(|(ok, text)| {
            div()
                .mb(zpx(10.))
                .px(zpx(12.))
                .py(zpx(8.))
                .rounded(zpx(6.))
                .text_sm()
                .bg(if ok { t.surface } else { t.amber_soft })
                .text_color(if ok { t.green } else { t.red })
                .child(text)
        });
        let scope: Hsla = t.muted;
        div()
            .key_context("Settings")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseSettings, window, cx| {
                if this.menu.is_some() || this.picking.is_some() {
                    this.menu = None;
                    this.picking = None;
                    cx.notify();
                } else {
                    window.remove_window();
                }
            }))
            .size_full()
            .flex()
            .bg(t.bg)
            .font_family(crate::app::sans())
            .text_color(t.text)
            .child(nav)
            .child(
                div()
                    .id("settings-body")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(zpx(26.))
                    .pt(zpx(18.))
                    .pb(zpx(30.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(zpx(8.))
                            .mb(zpx(4.))
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(emoji)
                            .child(name),
                    )
                    .child(div().mb(zpx(14.)).text_xs().text_color(scope).child(if host_owned {
                        "Saved on the host: every device you pair sees the same."
                    } else if self.section == Section::Notifications {
                        "Notifications are kept on this machine; iPhone alerts are sent by the host."
                    } else if matches!(self.section, Section::Appearance | Section::General) {
                        "Kept on this machine."
                    } else {
                        ""
                    }))
                    .children(notice)
                    .child(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn efforts_and_labels() {
        assert_eq!(efforts_for(&[], None), vec!["low", "medium", "high"]);
        let models = vec![ModelChoice {
            id: "m".into(),
            name: "M".into(),
            efforts: vec!["minimal".into(), "high".into()],
            default_effort: None,
        }];
        assert_eq!(efforts_for(&models, Some("m")), vec!["minimal", "high"]);
        assert_eq!(effort_label("medium"), "Medium");
        assert_eq!(model_name(&models, "m"), "M");
        assert_eq!(model_name(&models, "x"), "x");
        assert_eq!(quiet_label(QUIET[1]), "22:00 to 07:00");
        assert_eq!(quiet_label(None), "Off");
    }

    #[test]
    fn key_bindings_parse() {
        assert_eq!(bindings().len(), 3);
    }
}

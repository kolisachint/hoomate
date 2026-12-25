//! What stands over the window: the menus (a right click, ⋯, Options, the box's ＋ and clock),
//! the forms (a new channel or group, a schedule, a name, an emoji, a place to move to), rename
//! in place, drag and drop in the sidebar, and the notices at the top with their Undo.
//!
//! The rules and the requests come from `hoomate_core::reorganise`, which the iPhone app uses
//! too: this file only draws them.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, Div, Entity, Focusable, FontWeight,
    IntoElement, MouseButton, PathPromptOptions, Pixels, Point, Render, SharedString, Stateful,
    Window, div, prelude::*,
};
use hoomate_core::board::{HOW_OFTEN, ScheduleForm, quick_times};
use hoomate_core::choices::WHO_DECIDES;
use hoomate_core::document::{is_html, page_for_browser};
use hoomate_core::nav::ComingChannel;
use hoomate_core::places::PlaceId;
use hoomate_core::reorganise::{self as rules, Action, MenuItem, Node};
use hoomate_core::sidebar::NodeId;
use hoomate_core::{Workspace, ask, attach, sidebar, when, zoom};
use hoomate_protocol::{AskMode, ClientMessage, Place, Rule};

use super::parts::{Look, fs, icon, key_cap};
use super::{Alone, Composer, Full, Hoomate, Side, View, When, key, zoom_text};
use crate::device::zpx;
use crate::field::{Field, FieldEvent};
use crate::theme::Theme;

/// How long after a request a refusal from the host is shown as its answer.
const ANSWER_WINDOW: Duration = Duration::from_secs(10);
/// How long a notice stays: longer with Undo.
const NOTICE: Duration = Duration::from_secs(4);
const NOTICE_WITH_UNDO: Duration = Duration::from_secs(9);
const LINE: f32 = 30.;
const MENU_WIDTH: f32 = 250.;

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
            .bg(t.card)
            .shadow_lg()
            .text_size(fs(13.))
            .text_color(t.text)
            .child(self.label.clone())
    }
}

/// What a menu's line does.
#[derive(Clone)]
enum Run {
    /// A line of the thing's own menu.
    Item(Node, MenuItem),
    Cmd(Cmd),
}

/// What the window's own menus do.
#[derive(Clone, PartialEq)]
enum Cmd {
    NewChannel,
    NewGroup,
    /// Settings, on this page.
    Settings(&'static str),
    Bigger,
    Smaller,
    Focus,
    Sidebar,
    Attach,
    Mode(AskMode),
    SendNow,
    At(Rule),
    PickTime,
    /// The open page in the browser, with nothing from the network.
    Browser,
    Reload,
    InFolder,
}

struct MenuLine {
    label: String,
    cap: Option<String>,
    checked: bool,
    enabled: bool,
    why: Option<String>,
    danger: bool,
    line_above: bool,
    /// Small words over the lines that follow; it does nothing.
    head: bool,
    run: Run,
}

impl MenuLine {
    fn cmd(label: impl Into<String>, cmd: Cmd) -> MenuLine {
        MenuLine {
            label: label.into(),
            cap: None,
            checked: false,
            enabled: true,
            why: None,
            danger: false,
            line_above: false,
            head: false,
            run: Run::Cmd(cmd),
        }
    }

    fn of(node: &Node, m: MenuItem) -> MenuLine {
        MenuLine {
            label: m.label.clone(),
            cap: None,
            checked: false,
            enabled: m.enabled,
            why: m.why.clone(),
            danger: m.danger,
            line_above: m.line_above,
            head: false,
            run: Run::Item(node.clone(), m),
        }
    }

    fn cap(mut self, k: &str) -> Self {
        self.cap = Some(key(k));
        self
    }

    fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }

    fn above(mut self) -> Self {
        self.line_above = true;
        self
    }
}

struct Menu {
    at: Point<Pixels>,
    caption: String,
    lines: Vec<MenuLine>,
}

/// Where a name is changed in place. One field: it shows in one spot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Spot {
    /// The header, for the open channel or chat.
    Header,
    Tree,
    /// The Chat or Channels place.
    Page,
    /// The open task or artefact.
    Pane,
}

/// A form over the window.
enum Modal {
    Emoji(Node),
    /// A name that has no place of its own on screen.
    Name(Node),
    /// Where to move a channel or an artefact.
    Move {
        node: Node,
        places: Vec<(String, String, bool)>,
    },
    /// Which channel takes on what a chat can't do.
    HandOver {
        chat: String,
        message: String,
        places: Vec<(String, String, bool)>,
    },
    New {
        channel: bool,
        /// The chat that becomes a channel.
        chat: Option<String>,
        group: Option<String>,
        emoji: String,
        /// The list of groups is open.
        groups_open: bool,
    },
    Schedule {
        form: ScheduleForm,
        /// The list of channels is open.
        places_open: bool,
        /// The words came from the box: it empties once they are scheduled.
        from_box: bool,
    },
}

struct Notice {
    text: String,
    undo: Option<ClientMessage>,
    until: Instant,
}

pub(super) struct Organise {
    menu: Option<Menu>,
    renaming: Option<(Node, Spot)>,
    modal: Option<Modal>,
    notices: Vec<Notice>,
    sent_at: Option<Instant>,
    /// Groups and channels alone, for the rows' drop rules.
    shape: Rc<Workspace>,
    /// An artefact whose text goes to the clipboard once the host sends it.
    copy_next: Option<(String, String)>,
    /// A new channel asked for: it opens when it is there.
    coming: Option<ComingChannel>,
    rename: Entity<Field>,
    name: Entity<Field>,
    about: Entity<Field>,
    emoji: Entity<Field>,
    what: Entity<Field>,
    time: Entity<Field>,
}

impl Organise {
    pub(super) fn new(theme: Theme, window: &mut Window, cx: &mut Context<Hoomate>) -> Self {
        // Return saves the form the field is in, Esc closes it.
        let mut field =
            |hint: &'static str,
             wraps: bool,
             done: fn(&mut Hoomate, &mut Window, &mut Context<Hoomate>)| {
                let f = cx.new(|cx| {
                    let f = Field::new("", theme, cx).placeholder(hint);
                    if wraps { f } else { f.scrolling() }
                });
                cx.subscribe_in(
                    &f,
                    window,
                    move |this, _, e: &FieldEvent, window, cx| match e {
                        FieldEvent::Done => done(this, window, cx),
                        FieldEvent::Cancel => this.organise_close(window, cx),
                        FieldEvent::Changed => {}
                    },
                )
                .detach();
                f
            };
        Organise {
            menu: None,
            renaming: None,
            modal: None,
            notices: Vec::new(),
            sent_at: None,
            shape: Rc::new(Workspace::default()),
            copy_next: None,
            coming: None,
            rename: field("Name", false, Hoomate::rename_done),
            name: field("Name", false, Hoomate::save_form),
            about: field(
                "e.g. Beds, seeds and the watering plan",
                false,
                Hoomate::save_form,
            ),
            emoji: field("Or type any emoji", false, |this, window, cx| {
                let typed = this.org.emoji.read(cx).text().to_string();
                this.emoji_picked(typed, window, cx);
            }),
            what: field(
                "e.g. Make a morning tech digest as a page",
                true,
                Hoomate::save_form,
            ),
            time: field("9:00 AM", false, Hoomate::save_form),
        }
    }

    pub(super) fn fields(&self) -> [&Entity<Field>; 6] {
        [
            &self.rename,
            &self.name,
            &self.about,
            &self.emoji,
            &self.what,
            &self.time,
        ]
    }

    pub(super) fn rename_field(&self) -> &Entity<Field> {
        &self.rename
    }

    pub(super) fn set_shape(&mut self, ws: &Workspace) {
        self.shape = Rc::new(ws.shape());
    }

    /// A menu, a form or a rename is open (Esc closes it first).
    pub(super) fn is_open(&self) -> bool {
        self.menu.is_some() || self.modal.is_some() || self.renaming.is_some()
    }

    pub(super) fn close_all(&mut self) {
        self.menu = None;
        self.modal = None;
        self.renaming = None;
    }

    // ---- notices ----------------------------------------------------------------------------

    /// Says something at the top of the window for a moment.
    pub(super) fn say(&mut self, text: impl Into<String>) {
        self.notice(text.into(), None, NOTICE);
    }

    pub(super) fn say_with_undo(&mut self, text: String, undo: ClientMessage) {
        self.notice(text, Some(undo), NOTICE_WITH_UNDO);
    }

    fn notice(&mut self, text: String, undo: Option<ClientMessage>, stays: Duration) {
        self.notices.retain(|n| n.text != text);
        self.notices.push(Notice {
            text,
            undo,
            until: Instant::now() + stays,
        });
        let over = self.notices.len().saturating_sub(3);
        self.notices.drain(..over);
    }

    /// A request went out: a refusal soon after is its answer.
    pub(super) fn sent(&mut self) {
        self.sent_at = Some(Instant::now());
    }

    pub(super) fn drop_old_notices(&mut self) -> bool {
        let n = self.notices.len();
        let now = Instant::now();
        self.notices.retain(|x| x.until > now);
        n != self.notices.len()
    }

    /// Takes the host's refusals: one that answers a recent request is shown, in place of what
    /// was said about it.
    pub(super) fn take_refusals(&mut self) -> bool {
        let mut changed = false;
        for reason in crate::settings::take_refusals() {
            if self.sent_at.is_some_and(|t| t.elapsed() < ANSWER_WINDOW) {
                self.notices.pop();
                self.notice(reason, None, NOTICE_WITH_UNDO);
                self.sent_at = None;
                self.coming = None;
                changed = true;
            }
        }
        changed
    }

    /// True when `channel` and `path` are of the text that goes to the clipboard.
    pub(super) fn copies(&mut self, channel: &str, path: &str) -> bool {
        let yes = self
            .copy_next
            .as_ref()
            .is_some_and(|(c, p)| c == channel && p == path);
        if yes {
            self.copy_next = None;
        }
        yes
    }
}

fn emoji_of(ws: &Workspace, node: &Node) -> String {
    match node {
        Node::Group(g) => ws.group(g).map(Workspace::group_emoji),
        Node::Channel(c) => ws.channel(c).map(Workspace::channel_emoji),
        _ => None,
    }
    .map(str::to_string)
    .unwrap_or_default()
}

fn focus_field(field: &Entity<Field>, window: &mut Window, cx: &mut Context<Hoomate>) {
    let f = field.focus_handle(cx);
    window.focus(&f, cx);
}

impl Hoomate {
    pub(super) fn organise_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.org.close_all();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn open_channel_id(&self) -> Option<&str> {
        match &self.view {
            View::Channel(c) => Some(c),
            View::Place(_) => None,
        }
    }

    // ---- the menus --------------------------------------------------------------------------

    pub(super) fn open_menu(&mut self, node: Node, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut lines: Vec<MenuLine> = rules::menu(&self.ws, &node)
            .into_iter()
            // Only the Mac has a Share menu to open.
            .filter(|m| cfg!(target_os = "macos") || m.action != Action::Share)
            .map(|m| MenuLine::of(&node, m))
            .collect();
        if lines.is_empty() {
            return;
        }
        if let (Node::Artefact(a), Some(v)) = (&node, &self.viewer)
            && v.what == Full::Artefact(a.clone())
        {
            let mut own = Vec::new();
            if is_html(&v.path) {
                own.push(MenuLine::cmd("Reload", Cmd::Reload));
                own.push(MenuLine::cmd("Open in the browser", Cmd::Browser));
            }
            if v.view.read(cx).file().is_some() {
                own.push(MenuLine::cmd("Show in its folder", Cmd::InFolder));
            }
            lines.splice(0..0, own);
        }
        let caption = rules::name_of(&self.ws, &node);
        self.show_menu(at, caption, lines, cx);
    }

    fn show_menu(
        &mut self,
        at: Point<Pixels>,
        caption: String,
        lines: Vec<MenuLine>,
        cx: &mut Context<Self>,
    ) {
        self.org.close_all();
        self.org.menu = Some(Menu { at, caption, lines });
        cx.notify();
    }

    pub(super) fn open_new_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let lines = vec![
            MenuLine::cmd("New channel…", Cmd::NewChannel),
            MenuLine::cmd("New group…", Cmd::NewGroup),
        ];
        self.show_menu(at, String::new(), lines, cx);
    }

    /// The ⋯ in the header: the open channel's or chat's own menu, or the place's, then the
    /// text size, focus and the sidebar.
    pub(super) fn open_options(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut caption = String::new();
        let mut lines: Vec<MenuLine> = match &self.view {
            View::Channel(c) => {
                let node = Node::Channel(c.clone());
                caption = rules::name_of(&self.ws, &node);
                rules::menu(&self.ws, &node)
                    .into_iter()
                    .map(|m| MenuLine::of(&node, m))
                    .collect()
            }
            View::Place(PlaceId::Home) => {
                vec![MenuLine::cmd(
                    "Notifications…",
                    Cmd::Settings("notifications"),
                )]
            }
            View::Place(PlaceId::Channels) => vec![
                MenuLine::cmd("New channel…", Cmd::NewChannel),
                MenuLine::cmd("New group…", Cmd::NewGroup),
                MenuLine::cmd("Arrange in Settings…", Cmd::Settings("channels")),
            ],
            View::Place(_) => Vec::new(),
        };
        let first = lines.is_empty();
        let bigger = MenuLine::cmd("Larger text", Cmd::Bigger).cap("⌘=");
        lines.push(if first { bigger } else { bigger.above() });
        lines.push(MenuLine::cmd("Smaller text", Cmd::Smaller).cap("⌘−"));
        let focus = if self.alone.is_some() {
            "Leave focus"
        } else {
            "Focus"
        };
        lines.push(MenuLine::cmd(focus, Cmd::Focus).cap("⌘."));
        if self.alone.is_none() {
            let word = if self.show_sidebar {
                "Hide the sidebar"
            } else {
                "Show the sidebar"
            };
            lines.push(MenuLine::cmd(word, Cmd::Sidebar).cap("⌘\\"));
        }
        self.show_menu(at, caption, lines, cx);
    }

    /// The box's ＋: a file, or who decides.
    pub(super) fn open_plus_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut lines = vec![MenuLine::cmd("Attach a file…", Cmd::Attach)];
        if self.reply_to.is_none() {
            let mut head = MenuLine::cmd("Who decides", Cmd::Attach).above();
            head.head = true;
            head.enabled = false;
            lines.push(head);
            lines.extend(
                WHO_DECIDES
                    .iter()
                    .map(|(m, l)| MenuLine::cmd(*l, Cmd::Mode(*m)).checked(self.mode == *m)),
            );
        }
        self.show_menu(at, String::new(), lines, cx);
    }

    /// The box's clock: when the words go out.
    pub(super) fn open_when_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut lines =
            vec![MenuLine::cmd("Send now", Cmd::SendNow).checked(self.box_time(cx).is_none())];
        lines.extend(
            quick_times(self.now(), &self.zone)
                .into_iter()
                .map(|(label, rule)| MenuLine::cmd(label, Cmd::At(rule))),
        );
        lines.push(MenuLine::cmd("Pick a time…", Cmd::PickTime));
        self.show_menu(at, String::new(), lines, cx);
    }

    fn run_line(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.org.menu.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        let Some(line) = menu.lines.into_iter().nth(i).filter(|l| l.enabled) else {
            cx.notify();
            return;
        };
        match line.run {
            Run::Item(node, item) => self.run_item(node, item, window, cx),
            Run::Cmd(cmd) => self.run_cmd(cmd, window, cx),
        }
        cx.notify();
    }

    fn run_cmd(&mut self, cmd: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            Cmd::NewChannel => self.open_new(true, None, window, cx),
            Cmd::NewGroup => self.open_new(false, None, window, cx),
            Cmd::Settings(page) => crate::settings::open_section(cx, page),
            Cmd::Bigger => zoom_text(cx, zoom::bigger),
            Cmd::Smaller => zoom_text(cx, zoom::smaller),
            Cmd::Focus => self.toggle_alone(Alone::Main),
            Cmd::Sidebar => self.show_sidebar = !self.show_sidebar,
            Cmd::Attach => self.pick_files(Composer::Channel, cx),
            Cmd::Mode(m) => {
                self.mode = m;
                self.focus_composer(window, cx);
            }
            Cmd::SendNow => {
                self.when.insert(self.composer_of.clone(), When::Now);
                self.focus_composer(window, cx);
            }
            Cmd::At(rule) => {
                self.when.insert(self.composer_of.clone(), When::At(rule));
                self.focus_composer(window, cx);
            }
            Cmd::PickTime => {
                let typed = self.composer.read(cx).text().trim().to_string();
                let words = self
                    .time_in_words(cx)
                    .map(|f| f.rest)
                    .filter(|r| !r.is_empty())
                    .unwrap_or(typed);
                let (to, rule) = (self.composer_of.clone(), self.box_time(cx));
                self.schedule_form(words, Some(to), rule, true, window, cx);
            }
            Cmd::Browser => self.open_in_browser(cx),
            Cmd::Reload => self.reload_page(cx),
            Cmd::InFolder => {
                if let Some(file) = self.viewer.as_ref().and_then(|v| v.view.read(cx).file()) {
                    cx.reveal_path(&file);
                }
            }
        }
    }

    fn run_item(
        &mut self,
        node: Node,
        item: MenuItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (item.action, &node) {
            (Action::Rename, _) => self.start_rename(node, window, cx),
            (Action::ChangeEmoji, _) => {
                self.org.emoji.update(cx, |f, cx| f.set_text("", cx));
                self.org.modal = Some(Modal::Emoji(node));
                let field = self.org.emoji.clone();
                focus_field(&field, window, cx);
            }
            (Action::NewChannel, Node::Group(g)) => {
                self.open_new(true, Some(g.clone()), window, cx)
            }
            (Action::Settings, Node::Channel(c)) => crate::settings::open_channel(cx, c.clone()),
            (Action::Context | Action::Artefacts, Node::Channel(c)) => {
                self.show_channel(c.clone());
                let side = if item.action == Action::Context {
                    Side::Context
                } else {
                    Side::Artefacts
                };
                if self.side.as_ref() != Some(&side) {
                    self.toggle_side(side);
                }
            }
            (Action::MakeChannel, Node::Channel(c)) => {
                let chat = c.clone();
                self.open_new(true, None, window, cx);
                let name = rules::name_of(&self.ws, &node);
                self.org.name.update(cx, |f, cx| f.set_text(&name, cx));
                if let Some(Modal::New { chat: from, .. }) = self.org.modal.as_mut() {
                    *from = Some(chat);
                }
            }
            (Action::MoveTo, _) => {
                let places = rules::move_targets(&self.ws, &node);
                self.org.modal = Some(Modal::Move { node, places });
            }
            (Action::Repeat, Node::Task(t)) => {
                let Some(task) = self.ws.task(t) else {
                    return;
                };
                // The person's own words for it, else its title.
                let words = self
                    .ws
                    .messages(&Place::Task(t.clone()))
                    .iter()
                    .find(|m| m.author == hoomate_protocol::Author::You && !m.text.is_empty())
                    .map_or_else(|| task.title.clone(), |m| m.text.clone());
                let channel = task.channel_id.clone();
                self.schedule_form(words, Some(channel), None, false, window, cx);
            }
            (Action::CopySession, Node::Task(t)) => {
                if let Some(s) = self.ws.task(t).and_then(|t| t.session.as_ref()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(s.open_command()));
                    self.org.say("Copied.");
                }
            }
            (Action::CopyText, Node::Talk { channel, id }) => {
                if let Some(text) = rules::answer_text(&self.ws, channel, id) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.org.say("Copied.");
                }
            }
            (Action::CopyText, Node::Artefact(a)) => self.copy_artefact(&a.clone(), cx),
            (Action::SaveCopy, Node::Artefact(a)) => self.save_copy(&a.clone(), cx),
            (Action::Share, Node::Artefact(a)) => self.share(&a.clone(), cx),
            (Action::OpenTask, Node::Artefact(a)) => {
                if let Some(t) = self.ws.artefact(a).and_then(|a| a.task_id.clone()) {
                    self.open_task(t, false, cx);
                }
            }
            (Action::Branch, Node::Checkpoint { channel, id }) => {
                let moment = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(1, |d| d.as_nanos());
                let chat_id = hoomate_core::nav::new_chat_id(moment);
                self.org.sent();
                self.send(ClientMessage::BranchChat {
                    chat_id: chat_id.clone(),
                    channel_id: channel.clone(),
                    checkpoint_id: id.clone(),
                });
                self.show_channel(chat_id);
            }
            _ => {
                if let Some(m) = rules::request(&self.ws, &node, &item) {
                    self.ask_host(m);
                }
            }
        }
    }

    /// The text of an artefact on the clipboard: from the open view, else read by the host first.
    fn copy_artefact(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(v) = &self.viewer
            && v.what == Full::Artefact(id.to_string())
            && v.view.update(cx, |v, cx| v.copy(cx))
        {
            self.org.say("Copied.");
            return;
        }
        let Some(a) = self.ws.artefact(id) else {
            return;
        };
        let at = (a.channel_id.clone(), hoomate_core::artefacts::open_path(a));
        if let Some(c) = &self.client
            && c.open_document(&at.0, &at.1).is_ok()
        {
            self.org.copy_next = Some(at);
        }
    }

    fn open_in_browser(&mut self, cx: &mut Context<Self>) {
        let Some(v) = &self.viewer else {
            return;
        };
        let hoomate_core::document::DocState::Ready { text } = &v.view.read(cx).doc.state else {
            return;
        };
        let name = attach::safe_name(&hoomate_core::document::file_name(&v.path));
        // Where its pictures and styles are, when this is the machine they are on.
        let beside = v
            .view
            .read(cx)
            .file()
            .and_then(|f| Some(f.parent()?.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let folder = std::env::temp_dir().join(format!("hoomate-pages-{}", std::process::id()));
        let file = folder.join(name);
        let written = std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&file, page_for_browser(text, &beside)));
        match written {
            Ok(()) => cx.open_with_system(&file),
            Err(e) => self
                .org
                .say(format!("Could not open it in the browser: {e}")),
        }
    }

    // ---- rename -----------------------------------------------------------------------------

    /// Whether `node` is renamed in the open header, in the tree, on a place or in the pane.
    pub(super) fn renames_in_header(&self, node: &Node) -> bool {
        self.org.renaming.as_ref() == Some(&(node.clone(), Spot::Header))
    }

    pub(super) fn renames_in_tree(&self, node: &Node) -> bool {
        self.org.renaming.as_ref() == Some(&(node.clone(), Spot::Tree))
    }

    pub(super) fn renames_on_page(&self, node: &Node) -> bool {
        self.org.renaming.as_ref() == Some(&(node.clone(), Spot::Page))
    }

    pub(super) fn renames_in_pane(&self, node: &Node) -> bool {
        self.org.renaming.as_ref() == Some(&(node.clone(), Spot::Pane))
    }

    /// The one spot on screen where this name is changed in place.
    fn rename_spot(&self, node: &Node) -> Option<Spot> {
        let in_tree = |id: NodeId| {
            (self.show_sidebar
                && self.alone.is_none()
                && sidebar::rows(&self.ws, &self.tree)
                    .iter()
                    .any(|r| r.id == id))
            .then_some(Spot::Tree)
        };
        match node {
            Node::Channel(c) if self.open_channel_id() == Some(c) && self.viewer.is_none() => {
                Some(Spot::Header)
            }
            Node::Channel(c) => match &self.view {
                View::Place(PlaceId::Chat) if self.ws.is_chat(c) => Some(Spot::Page),
                View::Place(PlaceId::Channels) if !self.ws.is_chat(c) => Some(Spot::Page),
                _ => in_tree(NodeId::Channel(c.clone())),
            },
            Node::Group(_) if self.view == View::Place(PlaceId::Channels) => Some(Spot::Page),
            Node::Group(g) => in_tree(NodeId::Group(g.clone())),
            Node::Task(t) if self.viewer.is_none() && self.side == Some(Side::Task(t.clone())) => {
                Some(Spot::Pane)
            }
            Node::Task(t) => in_tree(NodeId::Task(t.clone())),
            Node::Artefact(a) => self
                .viewer
                .as_ref()
                .is_some_and(|v| v.what == Full::Artefact(a.clone()))
                .then_some(Spot::Pane),
            Node::Checkpoint { .. } | Node::Talk { .. } => None,
        }
    }

    /// Changes a name where it stands, or in a small form when it stands nowhere on its own.
    pub(super) fn start_rename(&mut self, node: Node, window: &mut Window, cx: &mut Context<Self>) {
        self.org.close_all();
        let name = rules::name_of(&self.ws, &node);
        let field = match self.rename_spot(&node) {
            Some(spot) => {
                self.org.renaming = Some((node, spot));
                self.org.rename.clone()
            }
            None => {
                self.org.modal = Some(Modal::Name(node));
                self.org.name.clone()
            }
        };
        field.update(cx, |f, cx| {
            f.set_text(&name, cx);
            f.select_all(cx);
        });
        focus_field(&field, window, cx);
        cx.notify();
    }

    fn rename_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((node, _)) = self.org.renaming.take() {
            let name = self.org.rename.read(cx).text().to_string();
            self.rename_to(&node, &name);
        }
        self.organise_close(window, cx);
    }

    fn rename_to(&mut self, node: &Node, name: &str) -> bool {
        if rules::clean_name(name) == Some(rules::name_of(&self.ws, node)) {
            return true;
        }
        match rules::rename(&self.ws, node, name) {
            Some(m) => {
                self.ask_host(m);
                true
            }
            None => {
                self.org.say("Give it a name first.");
                false
            }
        }
    }

    fn emoji_picked(&mut self, emoji: String, window: &mut Window, cx: &mut Context<Self>) {
        match self.org.modal.as_mut() {
            Some(Modal::Emoji(node)) => {
                let node = node.clone();
                match rules::set_emoji(&self.ws, &node, &emoji) {
                    Some(m) => {
                        self.ask_host(m);
                        self.organise_close(window, cx);
                    }
                    None => self.org.say("That is not an emoji."),
                }
            }
            Some(Modal::New { emoji: e, .. }) => {
                if let Some(clean) = rules::clean_emoji(&emoji) {
                    *e = clean;
                }
            }
            _ => {}
        }
        cx.notify();
    }

    // ---- the forms --------------------------------------------------------------------------

    /// Opens New channel (`channel`) or New group.
    pub(super) fn open_new(
        &mut self,
        channel: bool,
        group: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group = group.or_else(|| {
            // The open channel's group, else the first.
            self.open_channel_id()
                .and_then(|c| self.ws.channel(c))
                .map(|c| c.group_id.clone())
                .filter(|g| self.ws.group(g).is_some_and(|g| !g.archived))
                .or_else(|| self.ws.live_groups().next().map(|g| g.id.clone()))
        });
        self.close_layers();
        for f in [&self.org.name, &self.org.about, &self.org.emoji] {
            f.update(cx, |f, cx| f.set_text("", cx));
        }
        self.org.modal = Some(Modal::New {
            channel,
            chat: None,
            group,
            emoji: if channel { "📁" } else { "🗂️" }.into(),
            groups_open: false,
        });
        let field = self.org.name.clone();
        focus_field(&field, window, cx);
        cx.notify();
    }

    pub(super) fn new_schedule(
        &mut self,
        words: String,
        channel: Option<String>,
        rule: Option<Rule>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.schedule_form(words, channel, rule, false, window, cx);
    }

    fn schedule_form(
        &mut self,
        words: String,
        channel: Option<String>,
        rule: Option<Rule>,
        from_box: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let channel = channel
            .filter(|c| self.ws.is_live(c) && !self.ws.is_chat(c))
            .or_else(|| ask::last_channel(&self.ws, &self.recent))
            .unwrap_or_default();
        let form = ScheduleForm::new(&words, &channel, rule, self.now(), &self.zone);
        self.show_schedule(form, from_box, window, cx);
    }

    pub(super) fn edit_schedule(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.ws.schedule(id) {
            let form = ScheduleForm::edit(s, self.now(), &self.zone);
            self.show_schedule(form, false, window, cx);
        }
    }

    fn show_schedule(
        &mut self,
        form: ScheduleForm,
        from_box: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_layers();
        self.org.what.update(cx, |f, cx| f.set_text(&form.text, cx));
        let time = when::minute_label(form.minute as u16);
        self.org.time.update(cx, |f, cx| f.set_text(&time, cx));
        self.org.modal = Some(Modal::Schedule {
            form,
            places_open: false,
            from_box,
        });
        let field = self.org.what.clone();
        focus_field(&field, window, cx);
        cx.notify();
    }

    /// Return, or the form's main button.
    fn save_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.org.name.read(cx).text().to_string();
        match self.org.modal.as_ref() {
            Some(Modal::Name(node)) => {
                let node = node.clone();
                if self.rename_to(&node, &name) {
                    self.organise_close(window, cx);
                }
            }
            Some(Modal::New { .. }) => self.create(&name, window, cx),
            Some(Modal::Schedule { .. }) => self.save_schedule(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn create(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::New {
            channel,
            chat,
            group,
            emoji,
            ..
        }) = self.org.modal.as_ref()
        else {
            return;
        };
        let Some(name) = rules::clean_name(name) else {
            self.org.say("Give it a name first.");
            return;
        };
        let typed = rules::clean_emoji(self.org.emoji.read(cx).text()).filter(|e| !e.is_empty());
        let emoji = typed.unwrap_or_else(|| emoji.clone());
        let description = self.org.about.read(cx).text().trim().to_string();
        let m = match (channel, chat, group.clone()) {
            (false, ..) => ClientMessage::AddGroup { name, emoji },
            (true, _, None) => {
                self.org.say("Add a group first.");
                return;
            }
            (true, Some(chat), Some(group_id)) => ClientMessage::MakeChannel {
                chat_id: chat.clone(),
                group_id,
                name,
                emoji,
                description,
            },
            (true, None, Some(group_id)) => ClientMessage::AddChannel {
                group: String::new(),
                name,
                folder: None,
                group_id: Some(group_id),
                emoji,
                description,
                group_emoji: String::new(),
            },
        };
        match &m {
            ClientMessage::AddChannel { name, .. } => {
                self.org.coming = Some(ComingChannel::new(&self.ws, name));
            }
            ClientMessage::MakeChannel { chat_id, .. } => self.show_channel(chat_id.clone()),
            _ => {}
        }
        self.ask_host(m);
        self.organise_close(window, cx);
    }

    /// Opens the channel that was just made.
    pub(super) fn open_coming(&mut self) {
        if let Some(id) = self.org.coming.as_ref().and_then(|c| c.found(&self.ws)) {
            self.org.coming = None;
            self.show_channel(id);
        }
    }

    fn save_schedule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.org.what.read(cx).text().trim().to_string();
        let minute = when::read_minute(self.org.time.read(cx).text());
        let (now, zone) = (self.now(), self.zone.clone());
        let Some(Modal::Schedule { form, from_box, .. }) = self.org.modal.as_mut() else {
            return;
        };
        form.text = words;
        let Some(minute) = minute else {
            self.org.say("Write a time like 9:00 AM.");
            return;
        };
        form.minute = minute.into();
        let (form, from_box) = (form.clone(), *from_box);
        match form.rule(now, &zone) {
            Err(why) => self.org.say(why),
            Ok(_) if self.client.is_none() || self.offline() => {
                self.org.say(hoomate_core::words::OFFLINE)
            }
            Ok(rule) => {
                self.organise_close(window, cx);
                if from_box {
                    self.composer.update(cx, |f, cx| f.take(cx));
                    self.when.remove(&self.composer_of);
                }
                self.schedule(form.schedule_id, form.channel_id, form.text, rule, from_box);
            }
        }
    }

    /// "Another channel" under what a chat can't do.
    pub(super) fn pick_offer(&mut self, chat: String, message: String) {
        let places = self
            .ws
            .work_channels()
            .into_iter()
            .map(|c| (c.id.clone(), hoomate_core::words::channel_name(c), false))
            .collect();
        self.org.modal = Some(Modal::HandOver {
            chat,
            message,
            places,
        });
    }

    fn place_picked(&mut self, to: String, window: &mut Window, cx: &mut Context<Self>) {
        match self.org.modal.take() {
            Some(Modal::Move { node, .. }) => {
                if let Some(m) = rules::move_to(&self.ws, &node, &to) {
                    self.ask_host(m);
                }
            }
            Some(Modal::HandOver { chat, message, .. }) => self.take_offer(&chat, &message, &to),
            _ => {}
        }
        self.organise_close(window, cx);
    }

    // ---- files into Artefacts ---------------------------------------------------------------

    /// ＋ Add: files from this computer become artefacts of the open channel, or of the channel
    /// used last.
    pub(super) fn add_files(&mut self, cx: &mut Context<Self>) {
        let to = self
            .open_channel_id()
            .map(str::to_string)
            .or_else(|| ask::last_channel(&self.ws, &self.recent));
        let Some(to) = to else {
            return;
        };
        let picking = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add".into()),
        });
        cx.spawn(async move |this, cx| {
            let paths = match picking.await {
                Ok(Ok(Some(paths))) => Ok(paths),
                Ok(Err(e)) => Err(format!("The file picker did not open: {e}")),
                _ => return,
            };
            let _ = this.update(cx, |this, cx| {
                match paths {
                    Ok(paths) => this.add_paths(to, paths),
                    Err(e) => this.org.say(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn add_paths(&mut self, channel_id: String, paths: Vec<PathBuf>) {
        match super::attach_view::read_all(paths) {
            Ok(files) if files.is_empty() => {}
            Ok(files) => self.ask_host(ClientMessage::AddArtefacts { channel_id, files }),
            Err(why) => self.org.say(why),
        }
    }

    // ---- drag and drop in the sidebar -------------------------------------------------------

    /// Groups and channels move with the pointer.
    pub(super) fn draggable(
        &self,
        el: Stateful<Div>,
        node: Node,
        label: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = self.theme;
        let mut el = el;
        if rules::can_drag(&self.ws, &node) {
            let dragged = Dragged {
                node: node.clone(),
                label: label.to_string().into(),
            };
            el = el.on_drag(dragged, move |d, _, _, cx| {
                cx.new(|_| Ghost {
                    label: d.label.clone(),
                    theme: t,
                })
            });
        }
        if !matches!(node, Node::Group(_) | Node::Channel(_)) {
            return el;
        }
        let (lands, lands_style) = (self.org.shape.clone(), self.org.shape.clone());
        let (onto, onto_style, onto_drop) = (node.clone(), node.clone(), node);
        el.can_drop(move |v, _, _| {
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
                this.ask_host(m);
            }
            cx.notify();
        }))
    }

    // ---- drawn over the window --------------------------------------------------------------

    /// Where the notices end, in window points; zero without any.
    pub(super) fn notices_bottom(&self) -> f32 {
        match self.org.notices.len() {
            0 => 0.,
            n => f32::from(zpx(54. + 44. * n as f32)),
        }
    }

    pub(super) fn render_notices(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.theme;
        if self.org.notices.is_empty() {
            return None;
        }
        let rows = self.org.notices.iter().enumerate().map(|(i, n)| {
            div()
                .id(("notice", i))
                .occlude()
                .min_h(zpx(36.))
                .max_w(zpx(460.))
                .pl(zpx(14.))
                .pr(zpx(if n.undo.is_some() { 8. } else { 14. }))
                .py(zpx(7.))
                .flex()
                .items_center()
                .gap(zpx(12.))
                .rounded(zpx(12.))
                .bg(t.text)
                .text_color(t.bg)
                .text_size(fs(13.))
                .shadow_lg()
                .child(div().min_w_0().child(n.text.clone()))
                .when_some(n.undo.clone(), |d, undo| {
                    d.child(
                        div()
                            .id(("undo", i))
                            .flex_none()
                            .px(zpx(11.))
                            .py(zpx(4.))
                            .rounded(zpx(8.))
                            .bg(t.bg.opacity(0.2))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.bg.opacity(0.32)))
                            .child("Undo")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.org.notices.remove(i);
                                this.org.sent();
                                this.send(undo.clone());
                                cx.notify();
                            })),
                    )
                })
        });
        let rows: Vec<_> = rows.collect();
        Some(
            div()
                .absolute()
                .top(zpx(54.))
                .left_0()
                .right_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(zpx(6.))
                .children(rows)
                .into_any_element(),
        )
    }

    pub(super) fn render_organise(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(menu) = &self.org.menu {
            return Some(self.render_menu(menu, window, cx).into_any_element());
        }
        let modal = self.org.modal.as_ref()?;
        let t = self.theme;
        let wide = matches!(modal, Modal::Schedule { .. });
        let body = match modal {
            Modal::Emoji(node) => self.emoji_form(&emoji_of(&self.ws, node), cx),
            Modal::Name(node) => self.name_form(node, cx),
            Modal::Move { node, places } => {
                let title = if matches!(node, Node::Channel(_)) {
                    "Move to a group"
                } else {
                    "Move to"
                };
                self.pick_form(title, places, cx)
            }
            Modal::HandOver { places, .. } => self.pick_form("Do it in", places, cx),
            Modal::New {
                channel,
                chat,
                group,
                emoji,
                groups_open,
            } => self.new_form(
                *channel,
                chat.is_some(),
                group.as_deref(),
                emoji,
                *groups_open,
                cx,
            ),
            Modal::Schedule {
                form, places_open, ..
            } => self.schedule_view(form, *places_open, cx),
        };
        Some(
            div()
                .id("form-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .flex()
                .justify_center()
                .items_center()
                .bg(gpui::black().opacity(if t.dark { 0.45 } else { 0.18 }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.organise_close(window, cx)),
                )
                .child(
                    div()
                        .id("form")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .w(zpx(if wide { 460. } else { 380. }))
                        .max_w(gpui::relative(0.92))
                        .max_h(gpui::relative(0.94))
                        .overflow_y_scroll()
                        .p(zpx(16.))
                        .flex()
                        .flex_col()
                        .gap(zpx(10.))
                        .rounded(zpx(14.))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.bg)
                        .shadow_lg()
                        .children(body),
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
        let height: f32 = menu
            .lines
            .iter()
            .map(|l| if l.head { 24. } else { LINE } + if l.line_above { 9. } else { 0. })
            .sum::<f32>()
            + if menu.caption.is_empty() { 12. } else { 36. };
        let left = menu
            .at
            .x
            .min(view.width - zpx(MENU_WIDTH + 8.))
            .max(zpx(4.));
        let below = menu.at.y + zpx(6.);
        // Near the bottom it opens upwards, so it never covers the box it belongs to.
        let top = if below + zpx(height + 8.) > view.height {
            (menu.at.y - zpx(height + 10.)).max(zpx(4.))
        } else {
            below
        };
        let mut list = div()
            .id("menu")
            .absolute()
            .left(left)
            .top(top)
            .w(zpx(MENU_WIDTH))
            .p(zpx(5.))
            .flex()
            .flex_col()
            .rounded(zpx(11.))
            .border_1()
            .border_color(t.border)
            .bg(t.bg)
            .shadow_lg()
            .text_size(fs(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .when(!menu.caption.is_empty(), |d| {
                d.child(
                    div()
                        .px(zpx(9.))
                        .pt(zpx(4.))
                        .pb(zpx(4.))
                        .text_size(fs(11.5))
                        .text_color(t.faint)
                        .truncate()
                        .child(menu.caption.clone()),
                )
            });
        for (i, line) in menu.lines.iter().enumerate() {
            if line.line_above {
                list = list.child(div().my(zpx(4.)).mx(zpx(2.)).h(zpx(1.)).bg(t.border));
            }
            if line.head {
                list = list.child(
                    div()
                        .h(zpx(24.))
                        .px(zpx(9.))
                        .flex()
                        .items_center()
                        .text_size(fs(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.faint)
                        .child(line.label.clone()),
                );
                continue;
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
                    .id(("menu-line", i))
                    .px(zpx(9.))
                    .h(zpx(LINE))
                    .flex()
                    .items_center()
                    .gap(zpx(8.))
                    .rounded(zpx(6.))
                    .text_color(color)
                    .when(line.checked, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(line.enabled, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(t.selection))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.run_line(i, window, cx);
                            }))
                    })
                    .when_some(why, Self::tip)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(line.label.clone()),
                    )
                    .when(line.checked, |d| {
                        d.child(icon("check-l.svg", 14., t.accent))
                    })
                    .when_some(line.cap.clone(), |d, k| d.child(key_cap(t, k, t.faint))),
            );
        }
        // A click anywhere else closes the menu.
        div()
            .id("menu-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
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

    fn form_title(&self, text: &'static str) -> AnyElement {
        div()
            .text_size(fs(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(text)
            .into_any_element()
    }

    fn labelled(&self, label: &'static str, el: impl IntoElement) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(zpx(4.))
            .child(
                div()
                    .text_size(fs(12.))
                    .text_color(self.theme.muted)
                    .child(label),
            )
            .child(el)
    }

    /// Cancel, then the form's main button.
    fn form_ends(&self, main: Option<&'static str>, cx: &mut Context<Self>) -> Div {
        div()
            .mt(zpx(4.))
            .flex()
            .justify_end()
            .gap(zpx(7.))
            .child(self.button(
                "form-cancel",
                "Cancel",
                Look::Plain,
                None,
                cx,
                |this, window, cx| this.organise_close(window, cx),
            ))
            .when_some(main, |d, main| {
                d.child(self.button(
                    "form-save",
                    main,
                    Look::Main,
                    None,
                    cx,
                    |this, window, cx| this.save_form(window, cx),
                ))
            })
    }

    fn emoji_grid(&self, current: &str, count: usize, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let cells: Vec<_> = rules::EMOJI
            .iter()
            .take(count)
            .enumerate()
            .map(|(i, e)| {
                let pick = e.to_string();
                div()
                    .id(("emoji", i))
                    .size(zpx(38.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(zpx(7.))
                    .text_size(zpx(18.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .when(*e == current, |d| {
                        d.bg(t.selection).border_1().border_color(t.accent)
                    })
                    .child(*e)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.emoji_picked(pick.clone(), window, cx);
                    }))
            })
            .collect();
        div().flex().flex_wrap().gap(zpx(4.)).children(cells)
    }

    fn emoji_form(&self, current: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.form_title("Pick an emoji"),
            self.emoji_grid(current, rules::EMOJI.len(), cx)
                .into_any_element(),
            self.field_box(&self.org.emoji).into_any_element(),
            self.form_ends(None, cx).into_any_element(),
        ]
    }

    fn name_form(&self, node: &Node, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.form_title(match node {
                Node::Checkpoint { .. } => "Rename the checkpoint",
                Node::Artefact(_) => "Rename the artefact",
                Node::Task(_) => "Rename the task",
                Node::Group(_) => "Rename the group",
                Node::Channel(_) | Node::Talk { .. } => "Rename",
            }),
            self.labelled("Name", self.field_box(&self.org.name))
                .into_any_element(),
            self.form_ends(Some("Save"), cx).into_any_element(),
        ]
    }

    fn pick_form(
        &self,
        title: &'static str,
        places: &[(String, String, bool)],
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        vec![
            self.form_title(title),
            self.places_list(places, cx, |this, id, window, cx| {
                this.place_picked(id, window, cx)
            })
            .into_any_element(),
            self.form_ends(None, cx).into_any_element(),
        ]
    }

    /// Rows to pick one place from.
    fn places_list(
        &self,
        places: &[(String, String, bool)],
        cx: &mut Context<Self>,
        pick: fn(&mut Self, String, &mut Window, &mut Context<Self>),
    ) -> Stateful<Div> {
        let t = self.theme;
        let rows: Vec<_> = places
            .iter()
            .enumerate()
            .map(|(i, (id, label, here))| {
                let id = id.clone();
                div()
                    .id(("place", i))
                    .px(zpx(10.))
                    .py(zpx(7.))
                    .flex()
                    .items_center()
                    .rounded(zpx(8.))
                    .text_size(fs(13.5))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .when(*here, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                    .when(*here, |d| d.child(icon("check-l.svg", 14., t.accent)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        pick(this, id.clone(), window, cx);
                    }))
            })
            .collect();
        div()
            .id("places")
            .max_h(zpx(320.))
            .overflow_y_scroll()
            .children(rows)
    }

    /// A closed list: what is picked, and a click shows the rest.
    fn picked_one(
        &self,
        id: &'static str,
        label: String,
        cx: &mut Context<Self>,
        flip: fn(&mut Self),
    ) -> Stateful<Div> {
        let t = self.theme;
        div()
            .id(id)
            .h(zpx(34.))
            .px(zpx(9.))
            .flex()
            .items_center()
            .rounded(zpx(7.))
            .border_1()
            .border_color(t.border)
            .bg(t.bg)
            .text_size(fs(13.5))
            .cursor_pointer()
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(icon("chevron.svg", 12., t.muted))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                flip(this);
                cx.notify();
            }))
    }

    fn new_form(
        &self,
        channel: bool,
        from_chat: bool,
        group: Option<&str>,
        emoji: &str,
        groups_open: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = self.theme;
        let mut out = vec![self.form_title(match (channel, from_chat) {
            (_, true) => "Make it a channel",
            (true, _) => "New channel",
            (false, _) => "New group",
        })];
        if from_chat {
            out.push(
                div()
                    .text_size(fs(13.))
                    .text_color(t.muted)
                    .child("Everything in this chat comes along: messages, artefacts and context.")
                    .into_any_element(),
            );
        }
        out.push(
            self.labelled("Name", self.field_box(&self.org.name))
                .into_any_element(),
        );
        out.push(
            self.labelled("Emoji", self.emoji_grid(emoji, 16, cx))
                .into_any_element(),
        );
        out.push(self.field_box(&self.org.emoji).into_any_element());
        if channel {
            out.push(
                self.labelled("What it is for (optional)", self.field_box(&self.org.about))
                    .into_any_element(),
            );
            let groups: Vec<(String, String, bool)> = self
                .ws
                .live_groups()
                .map(|g| {
                    (
                        g.id.clone(),
                        format!("{} {}", Workspace::group_emoji(g), g.name),
                        Some(g.id.as_str()) == group,
                    )
                })
                .collect();
            let label = groups
                .iter()
                .find(|g| g.2)
                .map_or("No group yet".to_string(), |g| g.1.clone());
            out.push(
                self.labelled(
                    "Group",
                    self.picked_one("form-group", label, cx, |this| {
                        if let Some(Modal::New { groups_open, .. }) = this.org.modal.as_mut() {
                            *groups_open = !*groups_open;
                        }
                    }),
                )
                .when(groups_open, |d| {
                    d.child(self.places_list(&groups, cx, |this, id, _, cx| {
                        if let Some(Modal::New {
                            group, groups_open, ..
                        }) = this.org.modal.as_mut()
                        {
                            *group = Some(id);
                            *groups_open = false;
                        }
                        cx.notify();
                    }))
                })
                .into_any_element(),
            );
        }
        out.push(
            self.form_ends(
                Some(if from_chat {
                    "Make it a channel"
                } else {
                    "Create"
                }),
                cx,
            )
            .into_any_element(),
        );
        out
    }

    /// Buttons of which one is on.
    fn segments(
        &self,
        id: &'static str,
        labels: &[&'static str],
        on: usize,
        cx: &mut Context<Self>,
        pick: fn(&mut ScheduleForm, usize),
    ) -> Div {
        let t = self.theme;
        let cells: Vec<_> = labels
            .iter()
            .enumerate()
            .map(|(i, l)| {
                div()
                    .id((id, i))
                    .flex_1()
                    .h(zpx(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(zpx(7.))
                    .text_size(fs(12.5))
                    .cursor_pointer()
                    .map(|d| {
                        if i == on {
                            d.bg(t.bg)
                                .text_color(t.text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .shadow_sm()
                        } else {
                            d.text_color(t.muted)
                        }
                    })
                    .child(*l)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(Modal::Schedule { form, .. }) = this.org.modal.as_mut() {
                            pick(form, i);
                        }
                        cx.notify();
                    }))
            })
            .collect();
        div()
            .p(zpx(3.))
            .flex()
            .rounded(zpx(9.))
            .bg(t.hover)
            .children(cells)
    }

    /// One day earlier or later, for a schedule that runs once.
    fn day_step(
        &self,
        id: &'static str,
        name: &'static str,
        days: i64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        crate::chrome::icon_button(
            id,
            name,
            false,
            if days < 0 {
                "A day earlier"
            } else {
                "A day later"
            },
            self.theme,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            let (now, zone) = (this.now(), this.zone.clone());
            if let Some(Modal::Schedule { form, .. }) = this.org.modal.as_mut()
                && let Some(noon) = zone.moment(&form.date, 12 * 60)
            {
                let next = noon + days * 24 * 60 * 60_000;
                if next >= zone.midnight(now) {
                    form.date = zone.date(next);
                }
            }
            cx.notify();
        }))
    }

    fn schedule_view(
        &self,
        form: &ScheduleForm,
        places_open: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        const SHORT_DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let t = self.theme;
        let mut out = vec![
            self.form_title(if form.schedule_id.is_some() {
                "Schedule"
            } else {
                "New schedule"
            }),
            self.labelled(
                "What should run",
                self.field_box(&self.org.what).min_h(zpx(56.)).items_start(),
            )
            .into_any_element(),
            self.labelled(
                "How often",
                self.segments("how-often", &HOW_OFTEN, form.how as usize, cx, |f, i| {
                    f.how = i as u32
                }),
            )
            .into_any_element(),
        ];
        if form.how == 3 {
            out.push(
                self.labelled(
                    "Day",
                    self.segments("week-day", &SHORT_DAYS, form.day as usize, cx, |f, i| {
                        f.day = i as u32
                    }),
                )
                .into_any_element(),
            );
        }
        let day = self
            .zone
            .moment(&form.date, 12 * 60)
            .map(|at| when::day_label(at, self.now(), &self.zone))
            .unwrap_or_else(|| form.date.clone());
        out.push(
            div()
                .flex()
                .gap(zpx(10.))
                .when(form.how == 0, |d| {
                    d.child(
                        self.labelled(
                            "Day",
                            div()
                                .h(zpx(34.))
                                .flex()
                                .items_center()
                                .rounded(zpx(7.))
                                .border_1()
                                .border_color(t.border)
                                .text_size(fs(13.5))
                                .child(self.day_step("day-before", "back.svg", -1, cx))
                                .child(div().flex_1().text_center().child(day))
                                .child(self.day_step("day-after", "forward.svg", 1, cx)),
                        )
                        .flex_1(),
                    )
                })
                .child(
                    self.labelled("Time", self.field_box(&self.org.time))
                        .flex_1(),
                )
                .into_any_element(),
        );
        let places: Vec<(String, String, bool)> = self
            .ws
            .work_channels()
            .into_iter()
            .map(|c| {
                (
                    c.id.clone(),
                    hoomate_core::words::channel_name(c),
                    c.id == form.channel_id,
                )
            })
            .collect();
        let label = places
            .iter()
            .find(|p| p.2)
            .map(|p| p.1.clone())
            .unwrap_or_default();
        out.push(
            self.labelled(
                "Where the result goes",
                self.picked_one("form-channel", label, cx, |this| {
                    if let Some(Modal::Schedule { places_open, .. }) = this.org.modal.as_mut() {
                        *places_open = !*places_open;
                    }
                }),
            )
            .when(places_open, |d| {
                d.child(self.places_list(&places, cx, |this, id, _, cx| {
                    if let Some(Modal::Schedule {
                        form, places_open, ..
                    }) = this.org.modal.as_mut()
                    {
                        form.channel_id = id;
                        *places_open = false;
                    }
                    cx.notify();
                }))
            })
            .into_any_element(),
        );
        let ends = self.form_ends(
            Some(if form.schedule_id.is_some() {
                "Save"
            } else {
                "Schedule"
            }),
            cx,
        );
        out.push(match form.schedule_id.clone() {
            None => ends.into_any_element(),
            Some(id) => {
                let run = id.clone();
                div()
                    .flex()
                    .items_end()
                    .gap(zpx(7.))
                    .child(self.button(
                        "schedule-remove",
                        "Remove",
                        Look::Danger,
                        None,
                        cx,
                        move |this, window, cx| {
                            this.ask_host(ClientMessage::DeleteSchedule {
                                schedule_id: id.clone(),
                            });
                            this.organise_close(window, cx);
                        },
                    ))
                    .child(self.button(
                        "schedule-run",
                        "Run now",
                        Look::Plain,
                        None,
                        cx,
                        move |this, window, cx| {
                            this.ask_host(ClientMessage::RunSchedule {
                                schedule_id: run.clone(),
                            });
                            this.organise_close(window, cx);
                        },
                    ))
                    .child(div().flex_1())
                    .child(ends)
                    .into_any_element()
            }
        });
        out
    }
}

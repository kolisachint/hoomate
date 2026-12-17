//! The command palette (Cmd/Ctrl+K): one box over the window that finds a channel, a task or a
//! command as you type. Up and Down move, Enter opens, Escape or a click outside closes. Its rows
//! come from `hoomate_core::palette`, which the iPhone app uses too.
//!
//! Shaped after Inkuno's palette (`crates/inkuno/src/views/palette.rs`; MIT, same author): a
//! search line on top, rows under section headings, the selected row filled.

use crate::device::zpx;
use gpui::{
    Action, ClickEvent, Context, Focusable, FontWeight, IntoElement, ScrollHandle, Window, div,
    prelude::*,
};
use hoomate_core::palette::{self, Command, Item, Pick};
use hoomate_core::sidebar::{NodeId, Open};

use super::organise_view::{NewChannel, NewGroup};
use super::{
    CloseTask, FocusComposer, FocusReply, FocusTree, GoBack, GoForward, Hoomate, ToggleChannel,
    ToggleNeedsYou, ToggleSidebar, ToggleTaskPane, mono,
};
use crate::field::FieldEvent;

gpui::actions!(palette, [OpenPalette, PaletteUp, PaletteDown]);

/// The rows shown at once; more scroll.
const SHOWN: f32 = 9.;
const ROW: f32 = 44.;

/// The desktop's commands, each with the action it runs and its key.
fn commands() -> Vec<(Command, Box<dyn Action>)> {
    let mac = cfg!(target_os = "macos");
    let key = |on_mac: &str, other: &str| if mac { on_mac } else { other }.to_string();
    let c = |id: &str, title: &str, key: String| Command {
        id: id.into(),
        title: title.into(),
        key,
    };
    vec![
        (
            c("needs-you", "Show what needs you", key("⌘J", "Ctrl+J")),
            Box::new(ToggleNeedsYou),
        ),
        (
            c("sidebar", "Toggle sidebar", key("⌘\\", "Ctrl+\\")),
            Box::new(ToggleSidebar),
        ),
        (
            c(
                "task-pane",
                "Toggle task pane",
                key("⇧⌘\\", "Ctrl+Shift+\\"),
            ),
            Box::new(ToggleTaskPane),
        ),
        (
            c(
                "channel",
                "Hide or show the channel",
                key("⌥⌘\\", "Ctrl+Alt+\\"),
            ),
            Box::new(ToggleChannel),
        ),
        (c("back", "Back", key("⌘[", "Alt+←")), Box::new(GoBack)),
        (
            c("forward", "Forward", key("⌘]", "Alt+→")),
            Box::new(GoForward),
        ),
        (
            c("ask", "Ask in this channel", key("⌘N", "Ctrl+N")),
            Box::new(FocusComposer),
        ),
        (
            c("reply", "Reply to this task", key("⌘R", "Ctrl+R")),
            Box::new(FocusReply),
        ),
        (
            c("tree", "Go to the tree", key("⌘1", "Ctrl+1")),
            Box::new(FocusTree),
        ),
        (
            c("close-task", "Close the task", key("⌘W", "Ctrl+W")),
            Box::new(CloseTask),
        ),
        (
            c("new-channel", "New channel", key("⇧⌘N", "Ctrl+Shift+N")),
            Box::new(NewChannel),
        ),
        (
            c("new-group", "New group", String::new()),
            Box::new(NewGroup),
        ),
    ]
}

pub fn bindings() -> Vec<gpui::KeyBinding> {
    let p = Some("Palette");
    let open = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    vec![
        gpui::KeyBinding::new(open, OpenPalette, None),
        gpui::KeyBinding::new("up", PaletteUp, p),
        gpui::KeyBinding::new("down", PaletteDown, p),
        gpui::KeyBinding::new("ctrl-p", PaletteUp, p),
        gpui::KeyBinding::new("ctrl-n", PaletteDown, p),
    ]
}

/// The palette's state inside the app.
pub struct PaletteState {
    pub open: bool,
    pub at: usize,
    pub scroll: ScrollHandle,
}

impl Default for PaletteState {
    fn default() -> Self {
        PaletteState {
            open: false,
            at: 0,
            scroll: ScrollHandle::new(),
        }
    }
}

impl Hoomate {
    pub(super) fn palette_event(
        &mut self,
        e: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match e {
            FieldEvent::Done => self.palette_run(self.palette.at, window, cx),
            FieldEvent::Cancel => self.palette_close(window, cx),
            FieldEvent::Changed => {
                self.palette.at = 0;
                self.palette.scroll.scroll_to_item(0);
                cx.notify();
            }
        }
    }

    pub(super) fn palette_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.open {
            return self.palette_close(window, cx);
        }
        self.palette_field.update(cx, |f, cx| {
            f.take(cx);
        });
        self.palette.open = true;
        self.palette.at = 0;
        let f = self.palette_field.focus_handle(cx);
        window.focus(&f, cx);
        cx.notify();
    }

    fn palette_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette.open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn palette_items(&self, cx: &Context<Self>) -> Vec<Item> {
        let cmds: Vec<Command> = commands().into_iter().map(|(c, _)| c).collect();
        palette::items(&self.ws, self.palette_field.read(cx).text(), &cmds)
    }

    /// Section headings show while nothing is typed; typed rows come best first, mixed.
    fn palette_headings(&self, cx: &Context<Self>) -> bool {
        palette::browsing(self.palette_field.read(cx).text())
    }

    fn palette_step(&mut self, down: bool, cx: &mut Context<Self>) {
        let n = self.palette_items(cx).len();
        if n == 0 {
            return;
        }
        self.palette.at = if down {
            (self.palette.at + 1) % n
        } else {
            (self.palette.at + n - 1) % n
        };
        let items = self.palette_items(cx);
        let headings = self.palette_headings(cx);
        self.palette
            .scroll
            .scroll_to_item(child_of(&items, self.palette.at, headings));
        cx.notify();
    }

    fn palette_run(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.palette_items(cx).into_iter().nth(at) else {
            return;
        };
        self.palette_close(window, cx);
        match item.pick {
            Pick::Channel(id) => {
                self.side.selected = Some(NodeId::Channel(id.clone()));
                self.opened(Open::Channel(id), cx);
            }
            Pick::Task(id) => {
                if self.ws.task(&id).is_some() {
                    self.show_channel = true;
                    self.open_task(id, true);
                    cx.notify();
                }
            }
            Pick::Command(id) => {
                if let Some((_, action)) = commands().into_iter().find(|(c, _)| c.id == id) {
                    window.dispatch_action(action, cx);
                }
            }
        }
    }

    /// The box over the window, when open.
    pub(super) fn render_palette(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let items = self.palette_items(cx);
        let headings = self.palette_headings(cx);
        let at = self.palette.at.min(items.len().saturating_sub(1));
        let mut list = div()
            .id("palette-list")
            .flex()
            .flex_col()
            .py(zpx(4.))
            .max_h(zpx(ROW * SHOWN + 40.))
            .overflow_y_scroll()
            .track_scroll(&self.palette.scroll);
        let mut section = "";
        for (i, item) in items.iter().enumerate() {
            if headings && item.section != section {
                section = item.section;
                list = list.child(
                    div()
                        .px(zpx(14.))
                        .pt(zpx(if i == 0 { 4. } else { 10. }))
                        .pb(zpx(4.))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.muted)
                        .child(section),
                );
            }
            let on = i == at;
            list = list.child(
                div()
                    .id(("palette-row", i))
                    .mx(zpx(6.))
                    .px(zpx(8.))
                    .h(zpx(ROW))
                    .flex()
                    .items_center()
                    .gap(zpx(10.))
                    .rounded(zpx(8.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(t.selection))
                    .hover(|s| s.bg(t.hover))
                    .when(!item.emoji.is_empty(), |d| {
                        d.child(div().flex_none().w(zpx(18.)).child(item.emoji.clone()))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(t.text)
                            .child(item.title.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(gpui::relative(0.45))
                            .truncate()
                            .text_xs()
                            .text_color(t.muted)
                            .when(item.section == palette::COMMANDS, |d| d.font_family(mono()))
                            .child(item.detail.clone()),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.palette_run(i, window, cx);
                    })),
            );
        }
        if items.is_empty() {
            list = list.child(
                div()
                    .px(zpx(14.))
                    .py(zpx(12.))
                    .text_sm()
                    .text_color(t.muted)
                    .child("Nothing matches. Type > for commands."),
            );
        }
        div()
            .id("palette-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .justify_center()
            .items_start()
            .pt(zpx(72.))
            .bg(gpui::black().opacity(if t.dark { 0.45 } else { 0.18 }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.palette_close(window, cx)),
            )
            .child(
                div()
                    .id("palette")
                    .key_context("Palette")
                    .on_action(
                        cx.listener(|this, _: &PaletteUp, _, cx| this.palette_step(false, cx)),
                    )
                    .on_action(
                        cx.listener(|this, _: &PaletteDown, _, cx| this.palette_step(true, cx)),
                    )
                    // A click inside the box stays inside.
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .w(zpx(560.))
                    .max_w(gpui::relative(0.9))
                    .h_auto()
                    .flex()
                    .flex_col()
                    .rounded(zpx(12.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.surface)
                    .shadow_lg()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .h(zpx(48.))
                            .px(zpx(14.))
                            .border_b_1()
                            .border_color(t.border)
                            .text_color(t.text)
                            .child(self.palette_field.clone()),
                    )
                    .child(list),
            )
    }
}

/// The list's child that shows row `at`: the rows sit among their section headings.
fn child_of(items: &[Item], at: usize, headings: bool) -> usize {
    let mut section = "";
    let mut child = 0;
    for (i, item) in items.iter().enumerate() {
        if headings && item.section != section {
            section = item.section;
            child += 1;
        }
        if i == at {
            return child;
        }
        child += 1;
    }
    child
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_found_among_its_headings() {
        let item = |section: &'static str| Item {
            pick: Pick::Command(String::new()),
            emoji: String::new(),
            title: String::new(),
            detail: String::new(),
            section,
        };
        let items = [item("A"), item("A"), item("B")];
        // A, row 0, row 1, B, row 2.
        assert_eq!(child_of(&items, 0, true), 1);
        assert_eq!(child_of(&items, 1, true), 2);
        assert_eq!(child_of(&items, 2, true), 4);
        // Without headings, a row is its own child.
        assert_eq!(child_of(&items, 2, false), 2);
    }

    #[test]
    fn every_command_has_a_unique_id() {
        let mut ids: Vec<String> = commands().into_iter().map(|(c, _)| c.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }
}

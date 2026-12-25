//! The window's own chrome, after Inkuno's: no system title bar, the window buttons, the sidebar
//! toggles, the resize margin on Linux, and the scroll thumbs of the panes.
//!
//! - macOS: the title bar is transparent and the content runs under it. The traffic lights float
//!   at the top left, so whatever top row is there leaves them [`LIGHTS_ROOM`]. The top rows are
//!   move handles: a drag moves the window, a double-click does what the system setting says
//!   (zoom or minimize).
//! - Linux: the app draws the bar (client decorations). The minimize, maximize and close buttons
//!   sit at the top right ([`window_controls`]); the top rows move the window, a double-click
//!   maximizes it, a right-click opens the system's window menu. A floating window gets a thin
//!   margin that resizes it.
//!
//! Adapted from Inkuno (`inkuno-ui` widgets, icon buttons and scroll areas, `inkuno` shell render).

use crate::device::zpx;
use std::borrow::Cow;

use gpui::{
    AssetSource, Bounds, CursorStyle, Decorations, DispatchPhase, Div, Entity, InteractiveElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ResizeEdge,
    ScrollHandle, SharedString, Size, Stateful, Window, canvas, div, fill, point, prelude::*, px,
    size, svg,
};

use crate::theme::Theme;

/// Height of the top row of every pane: the sidebar's band, the channel's header, the task's.
pub const BAND: f32 = 40.;
/// Room the macOS traffic lights take at the window's top left.
pub const LIGHTS_ROOM: f32 = 78.;
/// Room the Linux window buttons take at the window's top right.
pub const PILL_ROOM: f32 = 108.;
/// The invisible margin of a floating Linux window: it resizes the window.
pub const FRAME: Pixels = px(6.);

/// Whether this window's buttons are the app's to draw (Linux), and whether it floats freely
/// (not maximized, not tiled), so it needs a resize margin.
pub fn decorations(window: &Window) -> (bool, bool) {
    match window.window_decorations() {
        Decorations::Server => (false, false),
        Decorations::Client { tiling } => (
            true,
            !tiling.is_tiled() && !window.is_maximized() && !window.is_fullscreen(),
        ),
    }
}

/// hoomate's own mark, in its colours: draw it with `img`, not as a one-colour icon.
pub const BRAND_TILE: &str = "brand-tile.svg";

/// Icons embedded in the binary: 1.2 px strokes on a 16 px grid, as in Inkuno. Any other icon
/// (copy, check, and those the document viewer draws) comes from Inkuno's own set.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == BRAND_TILE {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../../../assets/brand/web/favicon.svg"
            ))));
        }
        // The places, the box and the rows: the design's own icons, most on a 24 px grid.
        let drawn: Option<(u8, &str)> = Some(match path {
            "home.svg" => (
                24,
                r#"<path d="M3.5 11 12 4l8.5 7"/><path d="M5.5 9.5V20h5v-5.5h3V20h5V9.5"/>"#,
            ),
            "chat.svg" => (
                24,
                r#"<path d="M5.5 5h13A2.5 2.5 0 0 1 21 7.5v7a2.5 2.5 0 0 1-2.5 2.5H11l-4.5 3.5V17h-1A2.5 2.5 0 0 1 3 14.5v-7A2.5 2.5 0 0 1 5.5 5z"/>"#,
            ),
            "channels.svg" => (
                24,
                r#"<rect x="4" y="4" width="7" height="7" rx="2"/><rect x="13" y="4" width="7" height="7" rx="2"/><rect x="4" y="13" width="7" height="7" rx="2"/><rect x="13" y="13" width="7" height="7" rx="2"/>"#,
            ),
            "artefacts.svg" => (
                24,
                r#"<rect x="3.5" y="4" width="10" height="12.5" rx="2"/><path d="M16.5 7.5h2a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2v-1.5M6.5 8h4M6.5 11h4"/>"#,
            ),
            "clock-l.svg" => (
                24,
                r#"<circle cx="12" cy="12" r="8.2"/><path d="M12 7.5V12l3 2"/>"#,
            ),
            "find.svg" => (
                24,
                r#"<circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 5 5"/>"#,
            ),
            "gear.svg" => (
                24,
                r#"<circle cx="12" cy="12" r="3"/><path d="M12 3.5v2.2M12 18.3v2.2M20.5 12h-2.2M5.7 12H3.5M18 6l-1.6 1.6M7.6 16.4 6 18M18 18l-1.6-1.6M7.6 7.6 6 6"/>"#,
            ),
            "context.svg" => (
                24,
                r#"<path d="m12 4 8.5 4.5L12 13 3.5 8.5z"/><path d="m3.5 12.5 8.5 4.5 8.5-4.5"/><path d="m3.5 16.5 8.5 4.5 8.5-4.5"/>"#,
            ),
            "pin.svg" => (
                24,
                r#"<path d="M9 4h6l-.8 6 3.3 3.5h-11L9.8 10z"/><path d="M12 13.5V20"/>"#,
            ),
            "reply.svg" => (
                24,
                r#"<path d="M9.5 7 4.5 12l5 5"/><path d="M5 12h9a5 5 0 0 1 5 5v1"/>"#,
            ),
            "plus.svg" => (
                16,
                r#"<path d="M8 3v10M3 8h10"/>"#,
            ),
            // Down into a tray: save a copy. Up out of one: share it.
            "save.svg" => (
                24,
                r#"<path d="M12 4v10.5M7.5 10.5 12 15l4.5-4.5"/><path d="M4.5 15.5V18a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-2.5"/>"#,
            ),
            "share.svg" => (
                24,
                r#"<path d="M12 14.5V4M7.5 8 12 3.5 16.5 8"/><path d="M8 11H6.5a2 2 0 0 0-2 2v5a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-5a2 2 0 0 0-2-2H16"/>"#,
            ),
            "play.svg" => (24, r#"<path d="M8 5.5v13l10.5-6.5z" fill="black"/>"#),
            "send.svg" => (
                16,
                r#"<path d="M8 13V3M4 7l4-4 4 4"/>"#,
            ),
            "check-l.svg" => (
                24,
                r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#,
            ),
            "more-l.svg" => (
                24,
                r#"<circle cx="5" cy="12" r="1.3" fill="black"/><circle cx="12" cy="12" r="1.3" fill="black"/><circle cx="19" cy="12" r="1.3" fill="black"/>"#,
            ),
            "chevron.svg" => (
                16,
                r#"<path d="m4 6 4 4 4-4"/>"#,
            ),
            "chevron-right.svg" => (
                16,
                r#"<path d="m6 3 5 5-5 5"/>"#,
            ),
            _ => (0, ""),
        })
        .filter(|(grid, _)| *grid > 0);
        if let Some((grid, shapes)) = drawn {
            let width = f32::from(grid) * 0.075;
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {grid} {grid}" fill="none" stroke="black" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round">{shapes}</svg>"#
            );
            return Ok(Some(Cow::Owned(svg.into_bytes())));
        }
        let shapes = match path {
            "minimize.svg" => r#"<path d="M4 8H12"/>"#,
            "maximize.svg" => r#"<path d="M4.5 4.5H11.5V11.5H4.5Z"/>"#,
            "restore.svg" => {
                r#"<path d="M3.5 6.5H9.5V12.5H3.5Z"/><path d="M10 8.5H12.5V3.5H7.5V6"/>"#
            }
            "close.svg" => r#"<path d="M4.5 4.5L11.5 11.5M11.5 4.5L4.5 11.5"/>"#,
            // A window with its left third set apart: the sidebar.
            "more.svg" => {
                r#"<circle cx="3.5" cy="8" r="0.6" fill="black"/><circle cx="8" cy="8" r="0.6" fill="black"/><circle cx="12.5" cy="8" r="0.6" fill="black"/>"#
            }
            // A paperclip: attach files to a message.
            "attach.svg" => {
                r#"<path d="M11.5 7.5L7.2 11.8A2.5 2.5 0 0 1 3.7 8.3L8.6 3.4A1.7 1.7 0 0 1 11 5.8L6.4 10.4A0.8 0.8 0 0 1 5.3 9.3L9.2 5.4"/>"#
            }
            // Back and Forward through the places seen.
            "back.svg" => r#"<path d="M10 3.5L5.5 8L10 12.5"/>"#,
            // Full size and back: arrows out to the corners, and in from them.
            "expand.svg" => {
                r#"<path d="M9.5 2.5H13.5V6.5M13.5 2.5L9 7M6.5 13.5H2.5V9.5M2.5 13.5L7 9"/>"#
            }
            "shrink.svg" => r#"<path d="M13 7H9V3M9 7L13.5 2.5M3 9H7V13M7 9L2.5 13.5"/>"#,
            "forward.svg" => r#"<path d="M6 3.5L10.5 8L6 12.5"/>"#,
            "sidebar-left.svg" => {
                r#"<rect x="2.5" y="3.5" width="11" height="9" rx="2"/><path d="M6 3.5V12.5"/>"#
            }
            // A window with its right third set apart: the task pane.
            "sidebar-right.svg" => {
                r#"<rect x="2.5" y="3.5" width="11" height="9" rx="2"/><path d="M10 3.5V12.5"/>"#
            }
            _ => return inkuno_ui::assets::Assets.load(path),
        };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round">{shapes}</svg>"#
        );
        Ok(Some(Cow::Owned(svg.into_bytes())))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// Makes an element a handle of the window: a drag moves it; a double-click zooms it (on macOS,
/// what the system setting says); a right-click opens the window menu where the app draws the bar.
pub fn drag_window<E: InteractiveElement>(element: E) -> E {
    element
        .on_mouse_down(MouseButton::Left, |e, window, _| {
            if e.click_count == 2 {
                if cfg!(target_os = "macos") {
                    window.titlebar_double_click();
                } else {
                    window.zoom_window();
                }
            } else {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |e, window, _| {
            if !cfg!(target_os = "macos") {
                window.show_window_menu(e.position);
            }
        })
}

/// A 28 px icon button with its tooltip; `on` lights it (the panel it toggles is shown).
pub fn icon_button(
    id: &'static str,
    icon: &'static str,
    on: bool,
    tip: impl Into<SharedString>,
    t: Theme,
) -> Stateful<Div> {
    styled_button(id, icon, on, tip, t, t.hover)
}

/// An icon button whose hover fill is `hover` (red for Close). gpui allows one hover style per
/// element, so the fill is chosen here, not added after.
fn styled_button(
    id: &'static str,
    icon: &'static str,
    on: bool,
    tip: impl Into<SharedString>,
    t: Theme,
    hover: gpui::Hsla,
) -> Stateful<Div> {
    let tip: SharedString = tip.into();
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .size(zpx(28.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(zpx(6.))
        .cursor_pointer()
        .when(on, |d| d.bg(t.hover))
        .hover(move |s| s.bg(hover))
        // A press on a button is not a press on the handle under it.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .tooltip(move |_, cx| cx.new(|_| Tip(tip.to_string())).into())
        .child(
            svg()
                .path(icon)
                .size(zpx(16.))
                .flex_none()
                .text_color(if on { t.text } else { t.muted }),
        )
}

/// The window's buttons where the app draws the bar (Linux): minimize, maximize or restore, and
/// close, at the window's top right, over the top row of the rightmost pane. Each shows only if
/// the system offers it.
pub fn window_controls(window: &Window, t: Theme) -> Div {
    let controls = window.window_controls();
    let maximized = window.is_maximized();
    div()
        .absolute()
        .top_0()
        .right_0()
        .h(zpx(BAND))
        .px(zpx(8.))
        .flex()
        .items_center()
        .gap(zpx(4.))
        .occlude()
        .debug_selector(|| "window-controls".into())
        .map(drag_window)
        .when(controls.minimize, |d| {
            d.child(
                icon_button("minimize", "minimize.svg", false, "Minimize", t)
                    .on_click(|_, window, _| window.minimize_window()),
            )
        })
        .when(controls.maximize, |d| {
            d.child(
                icon_button(
                    "maximize",
                    if maximized {
                        "restore.svg"
                    } else {
                        "maximize.svg"
                    },
                    false,
                    if maximized { "Restore" } else { "Maximize" },
                    t,
                )
                .on_click(|_, window, _| window.zoom_window()),
            )
        })
        .child(
            styled_button("close", "close.svg", false, "Close", t, t.red.opacity(0.18))
                .on_click(|_, window, _| window.remove_window()),
        )
}

/// The window edge or corner under the pointer, within the resize margin.
pub fn resize_edge(pos: Point<Pixels>, size: Size<Pixels>) -> Option<ResizeEdge> {
    let m = FRAME;
    let (left, right) = (pos.x < m, pos.x > size.width - m);
    let (top, bottom) = (pos.y < m, pos.y > size.height - m);
    Some(match (top, bottom, left, right) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Top,
        (_, true, ..) => ResizeEdge::Bottom,
        (_, _, true, _) => ResizeEdge::Left,
        (_, _, _, true) => ResizeEdge::Right,
        _ => return None,
    })
}

pub fn resize_cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

// ---- scroll thumbs ------------------------------------------------------------------------

const THUMB_W: f32 = 6.;
const THUMB_INSET: f32 = 2.;
const THUMB_MIN: f32 = 24.;
/// The lane at the right edge that takes presses: a press on the thumb grabs it, a press beside
/// it pages toward the press.
const LANE_W: f32 = 12.;

/// The scroll distance (from the top) while the thumb is dragged: the thumb's top follows the
/// pointer, `grab` below where the press took it, clamped to the track.
pub fn drag_distance(
    pointer: f32,
    grab: f32,
    lane_top: f32,
    track: f32,
    thumb: f32,
    max: f32,
) -> f32 {
    let room = track - thumb;
    if room <= 0. || max <= 0. {
        return 0.;
    }
    (pointer - grab - lane_top).clamp(0., room) / room * max
}

/// The scroll distance after a press on the track beside the thumb: one page toward the press.
pub fn page_distance(press: f32, thumb_top: f32, current: f32, track: f32, max: f32) -> f32 {
    let next = if press < thumb_top {
        current - track
    } else {
        current + track
    };
    next.clamp(0., max.max(0.))
}

#[derive(Default)]
struct Drag {
    grab: Option<Pixels>,
}

/// A scroll thumb over a pane that scrolls with `handle`: shown only while the content overflows,
/// draggable, and a press beside it pages. Put it as the last child of a `relative` box that
/// holds the scrolled element at the same size.
pub fn scroll_thumb(key: &'static str, handle: ScrollHandle, t: Theme) -> impl IntoElement {
    canvas(
        move |_, window, cx| window.use_keyed_state(key, cx, |_, _| Drag::default()),
        move |_, drag: Entity<Drag>, window, cx| {
            let view = handle.bounds();
            let overflow = handle.max_offset().y;
            if overflow <= zpx(0.) || view.size.height <= zpx(0.) {
                drag.update(cx, |d, _| d.grab = None);
                return;
            }
            let track = view.size.height;
            let content = track + overflow;
            let len = (track * (track / content)).max(zpx(THUMB_MIN)).min(track);
            let along = (-handle.offset().y / overflow).clamp(0., 1.);
            let top = view.top() + (track - len) * along;
            let bar = Bounds::new(
                point(view.right() - zpx(THUMB_W + THUMB_INSET), top),
                size(zpx(THUMB_W), len),
            );
            let lane = Bounds::new(
                point(view.right() - zpx(LANE_W), view.top()),
                size(zpx(LANE_W), track),
            );
            let grip = Bounds::new(
                point(view.right() - zpx(LANE_W), top),
                size(zpx(LANE_W), len),
            );
            let grab = drag.read(cx).grab;
            let alpha = if grab.is_some() {
                0.6
            } else if view.contains(&window.mouse_position()) {
                0.45
            } else {
                0.25
            };
            window.paint_quad(fill(bar, t.muted.opacity(alpha)).corner_radii(zpx(THUMB_W / 2.)));

            let (press_handle, press_drag) = (handle.clone(), drag.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble
                    || e.button != MouseButton::Left
                    || !lane.contains(&e.position)
                {
                    return;
                }
                if grip.contains(&e.position) {
                    let grab = e.position.y - bar.top();
                    press_drag.update(cx, |d, _| d.grab = Some(grab));
                } else {
                    let next = page_distance(
                        f32::from(e.position.y),
                        f32::from(bar.top()),
                        f32::from(-press_handle.offset().y),
                        f32::from(track),
                        f32::from(overflow),
                    );
                    press_handle.set_offset(point(press_handle.offset().x, px(-next)));
                }
                cx.stop_propagation();
                window.refresh();
            });

            let (move_handle, move_drag) = (handle.clone(), drag.clone());
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let Some(grab) = move_drag.read(cx).grab else {
                    return;
                };
                if e.pressed_button != Some(MouseButton::Left) {
                    move_drag.update(cx, |d, _| d.grab = None);
                    window.refresh();
                    return;
                }
                let next = drag_distance(
                    f32::from(e.position.y),
                    f32::from(grab),
                    f32::from(view.top()),
                    f32::from(track),
                    f32::from(len),
                    f32::from(overflow),
                );
                move_handle.set_offset(point(move_handle.offset().x, px(-next)));
                window.refresh();
            });

            let release = drag.clone();
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && e.button == MouseButton::Left
                    && release.read(cx).grab.is_some()
                {
                    release.update(cx, |d, _| d.grab = None);
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A tooltip with one line of text.
pub struct Tip(pub String);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px(zpx(8.))
            .py(zpx(4.))
            .rounded(zpx(4.))
            .bg(gpui::black().opacity(0.85))
            .text_color(gpui::white())
            .text_xs()
            .child(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window's buttons and the pane toggles, as the app draws them.
    struct Chrome(Theme);

    impl Render for Chrome {
        fn render(&mut self, window: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let t = self.0;
            div()
                .size_full()
                .relative()
                .child(icon_button("left", "sidebar-left.svg", true, "Sidebar", t))
                .child(icon_button(
                    "right",
                    "sidebar-right.svg",
                    false,
                    "Task pane",
                    t,
                ))
                .child(window_controls(window, t))
        }
    }

    /// The window buttons build and draw in both themes. Building them once panicked in gpui (a
    /// second hover style on Close), so the app crashed on start wherever it draws its own
    /// buttons, as on Hyprland. A test window offers every button.
    #[gpui::test]
    fn the_window_buttons_draw(cx: &mut gpui::TestAppContext) {
        for t in [Theme::light(), Theme::dark()] {
            let (_, cx) = cx.add_window_view(|_, _| Chrome(t));
            cx.run_until_parked();
            for id in ["minimize", "maximize", "close", "left", "right"] {
                assert!(cx.debug_bounds(id).is_some(), "no {id} button");
            }
        }
    }

    #[test]
    fn a_dragged_thumb_follows_the_pointer() {
        let at = |pointer: f32, grab: f32| drag_distance(pointer, grab, 0., 100., 40., 300.);
        assert_eq!(at(0., 0.), 0.);
        assert_eq!(at(30., 0.), 150.);
        assert_eq!(at(60., 0.), 300.);
        assert_eq!(at(500., 0.), 300.);
        assert_eq!(at(40., 10.), 150.);
        assert_eq!(drag_distance(10., 0., 0., 100., 100., 50.), 0.);
    }

    #[test]
    fn a_press_beside_the_thumb_pages() {
        assert_eq!(page_distance(10., 50., 200., 100., 1000.), 100.);
        assert_eq!(page_distance(90., 50., 200., 100., 1000.), 300.);
        assert_eq!(page_distance(10., 50., 30., 100., 1000.), 0.);
        assert_eq!(page_distance(90., 50., 950., 100., 1000.), 1000.);
    }

    #[test]
    fn edges_and_corners_resize() {
        let s = size(zpx(800.), zpx(600.));
        assert_eq!(
            resize_edge(point(zpx(2.), zpx(2.)), s),
            Some(ResizeEdge::TopLeft)
        );
        assert_eq!(
            resize_edge(point(zpx(400.), zpx(598.)), s),
            Some(ResizeEdge::Bottom)
        );
        assert_eq!(
            resize_edge(point(zpx(799.), zpx(300.)), s),
            Some(ResizeEdge::Right)
        );
        assert_eq!(resize_edge(point(zpx(400.), zpx(300.)), s), None);
    }

    #[test]
    fn every_icon_loads() {
        for name in [
            "minimize.svg",
            "maximize.svg",
            "restore.svg",
            "close.svg",
            "sidebar-left.svg",
            "sidebar-right.svg",
            "more.svg",
            "attach.svg",
            "copy.svg",
            "check.svg",
            "home.svg",
            "chat.svg",
            "channels.svg",
            "artefacts.svg",
            "clock-l.svg",
            "find.svg",
            "gear.svg",
            "context.svg",
            "pin.svg",
            "reply.svg",
            "plus.svg",
            "send.svg",
            "check-l.svg",
            "more-l.svg",
            "chevron.svg",
            "chevron-right.svg",
        ] {
            assert!(Assets.load(name).unwrap().is_some(), "{name}");
        }
        assert!(Assets.load("nope.svg").unwrap().is_none());
    }
}

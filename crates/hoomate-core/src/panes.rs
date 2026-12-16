//! The widths of the desktop's side panes: the sidebar on the left, and the task or file pane on
//! the right. The person drags their inner edges; these rules keep each pane usable and leave the
//! channel between them room to read. Widths are whole points, kept per machine.

/// The sidebar: its width when the person never dragged it, and its limits.
pub const SIDEBAR: Width = Width {
    default: 272,
    min: 200,
    max: 440,
};

/// The task or file pane beside the channel.
pub const SIDE_PANE: Width = Width {
    default: 440,
    min: 320,
    max: 760,
};

/// The channel between the two panes never gets narrower than this: room for its composer's
/// row (attach, ask mode, Send) without clipping.
pub const MIDDLE_MIN: u16 = 440;

/// One pane's width rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Width {
    pub default: u16,
    pub min: u16,
    pub max: u16,
}

impl Width {
    /// `want` (the saved width, or none for the default) within this pane's limits, and narrow
    /// enough that a window `window` wide still leaves `others` (the other panes) and the
    /// channel's [`MIDDLE_MIN`]. The pane's own minimum wins when the window is too small for all.
    pub fn fit(self, want: Option<u16>, window: f32, others: f32) -> f32 {
        let want = f32::from(want.unwrap_or(self.default));
        let room = window - others - f32::from(MIDDLE_MIN);
        want.min(f32::from(self.max))
            .min(room)
            .max(f32::from(self.min))
    }

    /// The width to save after a drag that moved the edge by `dx` from `start`: within the
    /// pane's own limits (the window's room is applied when it is drawn).
    pub fn dragged(self, start: f32, dx: f32) -> u16 {
        (start + dx)
            .round()
            .clamp(f32::from(self.min), f32::from(self.max)) as u16
    }
}

/// Which pane keeps its width first when the window is too narrow for both: the one being
/// dragged, so the edge stays under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum First {
    Sidebar,
    SidePane,
}

/// Both panes' widths for a window `window` wide: `sidebar` and `pane` are the saved widths
/// (none: the default), `show_sidebar` and `show_pane` say which are on screen beside the
/// channel. A pane that is not on screen takes no room and gets its own fitted width, so it
/// opens at a sane size. `first` keeps its width when there is not room for both.
pub fn fit_both(
    sidebar: Option<u16>,
    pane: Option<u16>,
    window: f32,
    show_sidebar: bool,
    show_pane: bool,
    first: First,
) -> (f32, f32) {
    let room = |shown: bool, w: f32| if shown { w } else { 0. };
    match first {
        First::SidePane => {
            let p = SIDE_PANE.fit(pane, window, 0.);
            let s = SIDEBAR.fit(sidebar, window, room(show_pane, p));
            (s, SIDE_PANE.fit(pane, window, room(show_sidebar, s)))
        }
        First::Sidebar => {
            let s = SIDEBAR.fit(sidebar, window, 0.);
            let p = SIDE_PANE.fit(pane, window, room(show_sidebar, s));
            (SIDEBAR.fit(sidebar, window, room(show_pane, p)), p)
        }
    }
}

/// The widths to save when a drag ends, so the layout stays as the person saw it:
/// `dragged` is where the drag reached, `shown` the (sidebar, pane) widths on screen at the end,
/// `saved` the widths saved before, `both` whether both panes were beside the channel. The
/// dragged pane keeps what was shown (a narrow window may have stopped it short); the other
/// keeps the narrower width it gave way to, so it does not spring back over the dragged one.
pub fn after_drag(
    first: First,
    dragged: u16,
    shown: (f32, f32),
    saved: (Option<u16>, Option<u16>),
    both: bool,
) -> (Option<u16>, Option<u16>) {
    let round = |w: f32| w.round() as u16;
    let gave_way = |shown: f32, saved: Option<u16>, rule: Width| {
        if both && round(shown) < saved.unwrap_or(rule.default) {
            Some(round(shown))
        } else {
            saved
        }
    };
    match first {
        First::Sidebar => (
            Some(dragged.min(round(shown.0))),
            gave_way(shown.1, saved.1, SIDE_PANE),
        ),
        First::SidePane => (
            gave_way(shown.0, saved.0, SIDEBAR),
            Some(dragged.min(round(shown.1))),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_saved_width_is_the_default() {
        assert_eq!(SIDEBAR.fit(None, 1440., 440.), 272.);
        assert_eq!(SIDE_PANE.fit(None, 1440., 272.), 440.);
    }

    #[test]
    fn a_saved_width_stays_within_the_limits() {
        assert_eq!(SIDEBAR.fit(Some(100), 1440., 0.), 200.);
        assert_eq!(SIDEBAR.fit(Some(900), 2000., 0.), 440.);
        assert_eq!(SIDEBAR.fit(Some(300), 1440., 0.), 300.);
    }

    #[test]
    fn a_narrow_window_keeps_the_channel_readable() {
        // 1200 wide, a 440 pane on the right: the sidebar may take 320 at most.
        assert_eq!(SIDEBAR.fit(Some(400), 1200., 440.), 320.);
        assert_eq!(SIDEBAR.fit(Some(400), 1000., 440.), 200.);
        // Too narrow even for that: the pane's own minimum wins.
        assert_eq!(SIDE_PANE.fit(Some(600), 700., 272.), 320.);
    }

    #[test]
    fn a_drag_moves_the_edge_and_stops_at_the_limits() {
        assert_eq!(SIDEBAR.dragged(272., 40.4), 312);
        assert_eq!(SIDEBAR.dragged(272., -200.), 200);
        // The right pane grows when its left edge moves left: the caller passes -dx.
        assert_eq!(SIDE_PANE.dragged(440., 1000.), 760);
    }

    #[test]
    fn both_panes_share_a_narrow_window() {
        // 1440 wide, both wide: the pane keeps 600, the sidebar gets what is left (400).
        assert_eq!(
            fit_both(Some(440), Some(600), 1440., true, true, First::SidePane),
            (400., 600.)
        );
        // Dragging the sidebar: it keeps 440, the pane gives way (560).
        assert_eq!(
            fit_both(Some(440), Some(600), 1440., true, true, First::Sidebar),
            (440., 560.)
        );
        // A hidden sidebar leaves the pane all its width.
        assert_eq!(
            fit_both(Some(440), Some(760), 1440., false, true, First::SidePane).1,
            760.
        );
        // No pane: the sidebar may grow to its maximum.
        assert_eq!(
            fit_both(Some(440), Some(760), 1200., true, false, First::SidePane).0,
            440.
        );
    }

    #[test]
    fn a_drag_saves_the_layout_as_seen() {
        // The sidebar was dragged to 417 and the pane gave way from 563 to 423: both are kept.
        assert_eq!(
            after_drag(
                First::Sidebar,
                417,
                (417., 423.),
                (Some(217), Some(563)),
                true
            ),
            (Some(417), Some(423))
        );
        // A narrow window stopped the pane at 500 though the drag reached 700.
        assert_eq!(
            after_drag(First::SidePane, 700, (272., 500.), (None, None), true),
            (None, Some(500))
        );
        // Without a pane beside the channel, nothing else changes.
        assert_eq!(
            after_drag(First::Sidebar, 300, (300., 440.), (None, Some(600)), false),
            (Some(300), Some(600))
        );
    }
}

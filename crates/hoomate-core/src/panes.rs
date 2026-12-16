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
}

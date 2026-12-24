//! When the phone's bottom bar makes room for what is read. It goes as the person reads on, and it
//! comes back at the end, or with a tap. A page, a task or a document is read from its top: there
//! the bar also comes back on the way up. A feed is read back from its newest line.

/// How far a finger has to take the words before the bar moves.
const FAR: f64 = 24.;
/// Closer to the end than the bar's own room and this, the bar stays. Its room goes to the words
/// when it goes, so nearer than that the words would already be at their end, and bring it back.
const NEAR_END: f64 = 40.;
const AT_END: f64 = 8.;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BarState {
    /// The bar has made room.
    pub away: bool,
    /// Where the finger last turned round.
    pub from: f64,
}

impl BarState {
    /// The words moved to `at`, of `length` that scroll. `room`: how high the bar is. `feed`: it is
    /// read from its end.
    pub fn moved(self, at: f64, length: f64, room: f64, feed: bool) -> BarState {
        let at = at.clamp(0., length.max(0.));
        let left = length - at;
        let here = |away| BarState { away, from: at };
        if left <= AT_END || (!feed && at <= AT_END) {
            return here(false);
        }
        // How far it was read on since the turn: down a page, or back up a feed.
        let read = if feed { self.from - at } else { at - self.from };
        match self.away {
            false if read > FAR && left > room + NEAR_END => here(true),
            true if read < -FAR && !feed => here(false),
            // The turn follows the finger while it goes the way that changes nothing.
            away if (read < 0.) != away => here(away),
            _ => self,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bar after each stop: `-` away, `B` there.
    fn walk(stops: &[f64], length: f64, feed: bool) -> String {
        let mut s = BarState::default();
        if feed {
            s.from = length;
        }
        stops
            .iter()
            .map(|at| {
                s = s.moved(*at, length, 90., feed);
                if s.away { '-' } else { 'B' }
            })
            .collect()
    }

    #[test]
    fn a_page_makes_room_as_it_is_read() {
        // Down, further, a little back, back more, down again, and to the end.
        let stops = [10., 40., 500., 490., 470., 480., 500., 800., 1000.];
        assert_eq!(walk(&stops, 1000., false), "B---BB--B");
        // Small steps add up, both ways.
        assert_eq!(walk(&[8., 16., 24., 32., 40.], 1000., false), "BBBB-");
        assert_eq!(walk(&[100., 90., 80., 70.], 1000., false), "---B");
        // Back at the top.
        assert_eq!(walk(&[300., 0.], 1000., false), "-B");
    }

    #[test]
    fn the_end_of_a_page_does_not_flicker() {
        // The bar comes back at the end, which makes the page longer; reading on to its new end
        // keeps the bar.
        let mut s = BarState::default().moved(700., 1000., 90., false);
        assert!(s.away);
        s = s.moved(1000., 1000., 90., false);
        assert!(!s.away);
        for at in [1030., 1060., 1100.] {
            s = s.moved(at, 1100., 90., false);
            assert!(!s.away, "{at}");
        }
    }

    #[test]
    fn a_feed_makes_room_for_older_lines() {
        // Up into older lines, down some, to the very top, and back to the newest.
        let stops = [990., 900., 700., 900., 0., 600., 1000.];
        assert_eq!(walk(&stops, 1000., true), "BB----B");
        // A tap brings it back until the next move up.
        let tapped = BarState {
            away: false,
            from: 500.,
        };
        assert!(!tapped.moved(490., 1000., 90., true).away);
        assert!(!tapped.moved(600., 1000., 90., true).away);
        assert!(
            tapped
                .moved(600., 1000., 90., true)
                .moved(570., 1000., 90., true)
                .away
        );
    }

    #[test]
    fn a_short_page_does_not_flicker() {
        // Too short for the bar's room: it stays.
        assert_eq!(walk(&[30., 60., 100.], 150., false), "BBB");
        assert_eq!(walk(&[0., -40.], -300., false), "BB");
        // Just long enough: the bar goes, its 90 go to the words, and it is still away.
        let s = BarState::default().moved(30., 200., 90., false);
        assert!(s.away);
        assert!(s.moved(30., 110., 90., false).away);
    }
}

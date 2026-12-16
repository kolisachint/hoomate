//! Where the apps open, and Back and Forward through the places seen. (The sidebar's keyboard
//! moves are in [`crate::sidebar`].)

use crate::Workspace;

/// Where the Mac app opens (Settings › General › On open, show), from
/// [`crate::choices::OPEN_TO`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Home,
    NeedsYou,
    Channel(String),
}

/// What to show when the app opens: `open_to` indexes [`crate::choices::OPEN_TO`]. "Last
/// channel" opens `last` while it is still live and not Home; anything else opens Home.
pub fn start(ws: &Workspace, open_to: usize, last: Option<&str>) -> Start {
    match crate::choices::OPEN_TO.get(open_to).copied() {
        Some("Needs you") => Start::NeedsYou,
        Some("Last channel") => match last {
            Some(c) if ws.is_live(c) && ws.home().is_none_or(|h| h.id != c) => {
                Start::Channel(c.to_string())
            }
            _ => Start::Home,
        },
        _ => Start::Home,
    }
}

/// Back and Forward through the places seen, as a browser does. The app says where it is now
/// with [`History::seen`] whenever that may have changed; a new place puts the old one on the
/// Back list and drops the Forward list. [`History::back`] and [`History::forward`] give the
/// place to show and keep the lists in step, so the app shows it without calling `seen` first.
/// The app skips a place that is gone (a closed or archived one) by going on.
#[derive(Debug, Clone)]
pub struct History<P> {
    here: Option<P>,
    back: Vec<P>,
    forward: Vec<P>,
}

impl<P> Default for History<P> {
    fn default() -> Self {
        History {
            here: None,
            back: Vec::new(),
            forward: Vec::new(),
        }
    }
}

impl<P: Clone + PartialEq> History<P> {
    /// Places kept on each list; the oldest goes first.
    pub const KEEP: usize = 50;

    /// The app shows `place` now. The same place again changes nothing.
    pub fn seen(&mut self, place: &P) {
        match &self.here {
            Some(h) if h == place => {}
            Some(_) => {
                let old = self.here.replace(place.clone());
                if let Some(old) = old {
                    self.back.push(old);
                    if self.back.len() > Self::KEEP {
                        self.back.remove(0);
                    }
                }
                self.forward.clear();
            }
            None => self.here = Some(place.clone()),
        }
    }

    /// The place before this one, if any.
    pub fn back(&mut self) -> Option<P> {
        let to = self.back.pop()?;
        if let Some(here) = self.here.replace(to.clone()) {
            self.forward.push(here);
        }
        Some(to)
    }

    /// The place Back left, if any.
    pub fn forward(&mut self) -> Option<P> {
        let to = self.forward.pop()?;
        if let Some(here) = self.here.replace(to.clone()) {
            self.back.push(here);
        }
        Some(to)
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_opens_where_settings_say() {
        let ws = crate::workspace::tests::sample();
        assert_eq!(start(&ws, 0, Some("garden")), Start::Home);
        assert_eq!(start(&ws, 2, None), Start::NeedsYou);
        let live = ws
            .channels
            .iter()
            .find(|c| !c.home)
            .map(|c| c.id.clone())
            .unwrap();
        assert_eq!(start(&ws, 1, Some(&live)), Start::Channel(live.clone()));
        assert_eq!(start(&ws, 1, Some("gone")), Start::Home);
        assert_eq!(start(&ws, 1, None), Start::Home);
        assert_eq!(start(&ws, 9, Some(&live)), Start::Home);
    }

    #[test]
    fn back_and_forward_walk_the_places_seen() {
        let mut h = History::default();
        assert_eq!(h.back(), None::<&str>);
        h.seen(&"home");
        h.seen(&"home");
        h.seen(&"garden");
        h.seen(&"task 1");
        assert!(h.can_go_back() && !h.can_go_forward());
        assert_eq!(h.back(), Some("garden"));
        assert_eq!(h.back(), Some("home"));
        assert_eq!(h.back(), None);
        assert_eq!(h.forward(), Some("garden"));
        // Seeing the place Back gave changes nothing; a new place drops Forward.
        h.seen(&"garden");
        assert!(h.can_go_forward());
        h.seen(&"kitchen");
        assert!(!h.can_go_forward());
        assert_eq!(h.back(), Some("garden"));
        assert_eq!(h.back(), Some("home"));
    }

    #[test]
    fn history_keeps_the_newest_places() {
        let mut h = History::default();
        for i in 0..(History::<usize>::KEEP + 10) {
            h.seen(&i);
        }
        let mut n = 0;
        while h.back().is_some() {
            n += 1;
        }
        assert_eq!(n, History::<usize>::KEEP);
    }
}

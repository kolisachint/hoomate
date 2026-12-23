//! Where the apps open, and Back and Forward through the places seen. (The tree's keyboard moves
//! are in [`crate::sidebar`].)

use crate::Workspace;
use crate::places::PlaceId;

/// Where an app opens (Settings › General), from [`crate::choices::OPEN_TO`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Place(PlaceId),
    /// The chat or channel that was open last.
    Channel(String),
}

/// What to show when the app opens: `open_to` indexes [`crate::choices::OPEN_TO`]. "Where you
/// were" opens `last` while it is still there; anything else opens Home.
pub fn start(ws: &Workspace, open_to: usize, last: Option<&str>) -> Start {
    match open_to {
        1 => Start::Place(PlaceId::Chat),
        2 => Start::Place(PlaceId::Channels),
        3 => Start::Place(PlaceId::Artefacts),
        4 => match last {
            Some(c) if ws.is_live(c) => Start::Channel(c.to_string()),
            _ => Start::Place(PlaceId::Home),
        },
        _ => Start::Place(PlaceId::Home),
    }
}

/// An id for a new chat, made by the app so that it can open the chat at once. `moment` is
/// anything that never comes twice, such as the clock's nanoseconds.
pub fn new_chat_id(mut moment: u128) -> String {
    let mut out = String::from("q");
    while moment > 0 && out.len() < 24 {
        let digit = (moment % 36) as u32;
        out.push(char::from_digit(digit, 36).unwrap_or('0'));
        moment /= 36;
    }
    out
}

/// A channel the app asked for: the host names it with an id of its own, so the app waits for
/// it here and opens it once it is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComingChannel {
    name: String,
    known: Vec<String>,
}

impl ComingChannel {
    /// Asked for as `name`, while the workspace holds these channels.
    pub fn new(ws: &Workspace, name: &str) -> Self {
        ComingChannel {
            name: name.to_string(),
            known: ws.channels.iter().map(|c| c.id.clone()).collect(),
        }
    }

    /// Its id, once it is there.
    pub fn found(&self, ws: &Workspace) -> Option<String> {
        ws.channels
            .iter()
            .find(|c| c.name == self.name && !self.known.contains(&c.id))
            .map(|c| c.id.clone())
    }
}

/// Back and Forward through the places seen, as a browser does. The app says where it is now
/// with [`History::seen`] whenever that may have changed; a new place puts the old one on the
/// Back list and drops the Forward list. [`History::back`] and [`History::forward`] give the
/// place to show and keep the lists in step, so the app shows it without calling `seen` first.
/// They drop places that are gone (a closed or archived one, as `live` says); with no live place
/// left, nothing moves. [`History::prune`] drops them ahead of time, so the buttons tell true.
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

    /// The newest live place before this one, if any.
    pub fn back(&mut self, live: impl Fn(&P) -> bool) -> Option<P> {
        let to = take_live(&mut self.back, &live)?;
        if let Some(here) = self.here.replace(to.clone()) {
            self.forward.push(here);
        }
        Some(to)
    }

    /// The newest live place that Back left, if any.
    pub fn forward(&mut self, live: impl Fn(&P) -> bool) -> Option<P> {
        let to = take_live(&mut self.forward, &live)?;
        if let Some(here) = self.here.replace(to.clone()) {
            self.back.push(here);
        }
        Some(to)
    }

    /// Drops the places that are gone from both lists.
    pub fn prune(&mut self, live: impl Fn(&P) -> bool) {
        self.back.retain(&live);
        self.forward.retain(&live);
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

/// Pops places off `list` until a live one; the dead ones go.
fn take_live<P>(list: &mut Vec<P>, live: &impl Fn(&P) -> bool) -> Option<P> {
    while let Some(p) = list.pop() {
        if live(&p) {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_opens_where_the_setting_says() {
        let ws = crate::workspace::tests::sample();
        let place = |i, last| start(&ws, i, last);
        assert_eq!(place(0, Some("garden")), Start::Place(PlaceId::Home));
        assert_eq!(place(1, None), Start::Place(PlaceId::Chat));
        assert_eq!(place(3, None), Start::Place(PlaceId::Artefacts));
        assert_eq!(place(4, Some("garden")), Start::Channel("garden".into()));
        assert_eq!(place(4, Some("gone")), Start::Place(PlaceId::Home));
        assert_eq!(place(9, Some("garden")), Start::Place(PlaceId::Home));
    }

    #[test]
    fn a_new_channel_is_found_once_it_is_there() {
        let mut ws = crate::workspace::tests::sample();
        let old = ws.channels[0].clone();
        let coming = ComingChannel::new(&ws, &old.name);
        assert_eq!(coming.found(&ws), None, "one of that name was there before");
        ws.channels.push(hoomate_protocol::Channel {
            id: "made".into(),
            ..old
        });
        assert_eq!(coming.found(&ws).as_deref(), Some("made"));
    }

    #[test]
    fn back_and_forward_walk_the_places_seen() {
        let mut h = History::default();
        assert_eq!(h.back(|_| true), None::<&str>);
        h.seen(&"home");
        h.seen(&"home");
        h.seen(&"garden");
        h.seen(&"task 1");
        assert!(h.can_go_back() && !h.can_go_forward());
        assert_eq!(h.back(|_| true), Some("garden"));
        assert_eq!(h.back(|_| true), Some("home"));
        assert_eq!(h.back(|_| true), None);
        assert_eq!(h.forward(|_| true), Some("garden"));
        // Seeing the place Back gave changes nothing; a new place drops Forward.
        h.seen(&"garden");
        assert!(h.can_go_forward());
        h.seen(&"kitchen");
        assert!(!h.can_go_forward());
        assert_eq!(h.back(|_| true), Some("garden"));
        assert_eq!(h.back(|_| true), Some("home"));
    }

    #[test]
    fn history_keeps_the_newest_places() {
        let mut h = History::default();
        for i in 0..(History::<usize>::KEEP + 10) {
            h.seen(&i);
        }
        let mut n = 0;
        while h.back(|_| true).is_some() {
            n += 1;
        }
        assert_eq!(n, History::<usize>::KEEP);
    }

    #[test]
    fn places_that_are_gone_are_passed_over_and_dropped() {
        let mut h = History::default();
        for p in ["home", "gone", "garden", "gone too"] {
            h.seen(&p);
        }
        // From "gone too", Back lands on garden, the newest live place.
        let live = |p: &&str| !p.starts_with("gone");
        assert_eq!(h.back(live), Some("garden"));
        assert_eq!(h.back(live), Some("home"));
        assert!(!h.can_go_back());
        // Forward from home: garden, then "gone too" is dropped and nothing moves.
        assert_eq!(h.forward(live), Some("garden"));
        assert_eq!(h.forward(live), None);
        assert!(!h.can_go_forward());
        // Nothing moved, so seeing garden again changes nothing and Back still works.
        h.seen(&"garden");
        assert_eq!(h.back(live), Some("home"));
        // prune drops gone places ahead of time.
        let mut h = History::default();
        for p in ["gone", "home", "garden"] {
            h.seen(&p);
        }
        h.prune(live);
        assert_eq!(h.back(live), Some("home"));
        assert!(!h.can_go_back());
    }
}

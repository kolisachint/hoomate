//! The places both apps have, in one order: Home, Chat, Channels, Artefacts, Scheduled. The
//! desktop lists all five and gives them the keys 1 to 5; the iPhone has the first four in its
//! bar, with Scheduled on Home.

/// A place that is always there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PlaceId {
    #[default]
    Home,
    Chat,
    Channels,
    Artefacts,
    Scheduled,
}

/// In the order the apps list them.
pub const PLACES: [PlaceId; 5] = [
    PlaceId::Home,
    PlaceId::Chat,
    PlaceId::Channels,
    PlaceId::Artefacts,
    PlaceId::Scheduled,
];

impl PlaceId {
    pub fn name(self) -> &'static str {
        match self {
            PlaceId::Home => "Home",
            PlaceId::Chat => "Chat",
            PlaceId::Channels => "Channels",
            PlaceId::Artefacts => "Artefacts",
            PlaceId::Scheduled => "Scheduled",
        }
    }

    /// The number on its key, from 1.
    pub fn number(self) -> usize {
        PLACES.iter().position(|p| *p == self).unwrap_or(0) + 1
    }

    /// The short name kept in settings and used in ids.
    pub fn key(self) -> &'static str {
        match self {
            PlaceId::Home => "home",
            PlaceId::Chat => "chat",
            PlaceId::Channels => "channels",
            PlaceId::Artefacts => "artefacts",
            PlaceId::Scheduled => "scheduled",
        }
    }

    pub fn from_key(key: &str) -> Option<PlaceId> {
        PLACES.into_iter().find(|p| p.key() == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_order_and_keys_that_round_trip() {
        assert_eq!(PlaceId::Home.number(), 1);
        assert_eq!(PlaceId::Scheduled.number(), 5);
        for p in PLACES {
            assert_eq!(PlaceId::from_key(p.key()), Some(p));
        }
        assert_eq!(PlaceId::from_key("files"), None);
    }
}

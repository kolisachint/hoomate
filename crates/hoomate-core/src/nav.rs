//! Where the apps open. (The sidebar's keyboard moves are in [`crate::sidebar`].)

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
}

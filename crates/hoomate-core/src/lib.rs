//! The client core, shared by the desktop app (GPUI) and the iOS app (SwiftUI through
//! `hoomate-ffi`), so both draw the same tree and move through it the same way.
//!
//! - [`Workspace`]: what a client knows, built from the host's snapshot and kept current by
//!   applying its changes in order.
//! - [`places`]: Home, Chat, Channels, Artefacts and Scheduled: their order, names and keys.
//! - [`bar`]: when the phone's bottom bar makes room for what is read.
//! - [`board`]: what waits on the person, what is new, what works now, and the schedules.
//! - [`feed`]: a channel's or chat's lines, and a task's page.
//! - [`artefacts`]: the files agents made and the person added: lists, names, links, tables.
//! - [`context`]: what an agent remembers: pins, fresh starts and checkpoints.
//! - [`ask`]: the rows of "Ask, find or schedule", and which channel words belong to.
//! - [`when`]: times a person types, the next run of a schedule, and how the apps say a time.
//! - [`sidebar`]: the tree of groups, channels and tasks, with the keyboard moves over it; the
//!   lists of the Channels and Chat places.
//! - [`reorganise`]: the menus: rename, move, archive and the rest, with Undo.
//! - [`choices`]: what the Settings pickers offer, and the keys.
//! - [`nav`]: where the apps open, and Back and Forward.
//! - [`panes`]: how wide the desktop's sidebar and side pane may be dragged.
//! - [`shown`]: what the person sees of the agents' work: final answers only, or every step.
//! - [`rich`]: an agent's words in a bubble: lists, bold, code and links.
//! - [`document`]: a document open in the viewer: its title and where its text stands.
//! - [`web_page`]: an HTML page in a web view: its address, its policy, where its links go.
//! - [`told`]: what a channel's agent hears about the channel's tasks.
//! - [`time`], [`words`]: short times, and the words both apps show for the same thing.
//!
//! Nothing here touches a window, a socket, a disk or a clock: times are passed in.

pub mod artefacts;
pub mod ask;
pub mod attach;
pub mod bar;
pub mod board;
pub mod choices;
pub mod context;
pub mod document;
pub mod feed;
pub mod health;
pub mod live;
pub mod nav;
pub mod needs;
pub mod panes;
pub mod places;
pub mod reorganise;
pub mod rich;
pub mod shown;
pub mod sidebar;
pub mod time;
pub mod told;
pub mod web_page;
pub mod when;
pub mod words;
mod workspace;
pub mod zoom;

pub use workspace::{ApplyError, Workspace, waits};

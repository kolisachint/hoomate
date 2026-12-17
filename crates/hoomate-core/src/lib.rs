//! The client core, shared by the desktop app (GPUI) and the iOS app (SwiftUI through
//! `hoomate-ffi`), so both draw the same tree and move through it the same way.
//!
//! - [`Workspace`]: what a client knows, built from the host's snapshot and kept current by
//!   applying its changes in order.
//! - [`sidebar`]: the sidebar both apps draw (the desktop's left pane, the iPhone's list):
//!   Home, Needs you, groups, channels and open tasks with their emoji and counts, and the
//!   keyboard moves over them.
//! - [`feed`]: feed items resolved for the channel, Home, Needs you and the task view.
//! - [`summary`]: the lines under the iPhone workspace rows (a channel's counts, Home's line).
//! - [`choices`]: what the Settings pickers offer (emoji, idle times, efforts).
//! - [`nav`]: where the apps open.
//! - [`palette`]: the command palette's rows for what you type.
//! - [`panes`]: how wide the desktop's sidebar and task pane may be dragged.
//! - [`reorganise`]: rename, move and remove rows: their menus, drag and drop, and the rules.
//! - [`shown`]: what the person sees of the agents' work: final answers only, or every step.
//! - [`time`]: short relative times ("now", "5m", "2h", "3d").
//! - [`document`]: a document open in the viewer: its title and where its text stands.
//! - [`words`]: the words both apps show for the same thing (item heads, task cards, hints).
//!
//! Nothing here touches a window, a socket, a disk or a clock: times are passed in.

pub mod attach;
pub mod bubble;
pub mod choices;
pub mod document;
pub mod feed;
pub mod files;
pub mod nav;
pub mod palette;
pub mod panes;
pub mod reorganise;
pub mod shown;
pub mod sidebar;
pub mod summary;
pub mod time;
pub mod words;
mod workspace;
pub mod zoom;

pub use workspace::{ApplyError, Workspace};

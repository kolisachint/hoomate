//! The client core, shared by the desktop app (GPUI) and the iOS app (SwiftUI through
//! `hoomate-ffi`), so both draw the same tree and move through it the same way.
//!
//! - [`Workspace`]: what a client knows, built from the host's snapshot and kept current by
//!   applying its changes in order.
//! - [`sidebar`]: the v2 sidebar (desktop): Home, Needs you, groups, channels and open tasks
//!   with their emoji and counts, and the keyboard moves over them.
//! - [`feed`]: feed items resolved for the channel, Home, Needs you and the task view.
//! - [`summary`]: the lines under the iPhone workspace rows (a channel's counts, Home's line).
//! - [`tree`]: the v1 sidebar as rows, still drawn by the iPhone app (workstation > group > channel > task), with folding, the
//!   "needs you" filter and the counts a folded branch shows.
//! - [`choices`]: what the Settings pickers offer (emoji, idle times, efforts).
//! - [`nav`]: the keyboard moves over those rows.
//! - [`palette`]: the command palette's rows for what you type.
//! - [`reorganise`]: rename, move and remove rows: their menus, drag and drop, and the rules.
//! - [`time`]: short relative times ("now", "5m", "2h", "3d").
//! - [`document`]: a document open in the viewer: its title and where its text stands.
//!
//! Nothing here touches a window, a socket, a disk or a clock: times are passed in.

pub mod attach;
pub mod choices;
pub mod document;
pub mod feed;
pub mod nav;
pub mod palette;
pub mod reorganise;
pub mod sidebar;
pub mod summary;
pub mod time;
pub mod tree;
mod workspace;

pub use workspace::{ApplyError, Workspace};

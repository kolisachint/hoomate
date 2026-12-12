//! The client core, shared by the desktop app (GPUI) and the iOS app (SwiftUI through
//! `hoomate-ffi`), so both draw the same tree and move through it the same way.
//!
//! - [`Workspace`]: what a client knows, built from the host's snapshot and kept current by
//!   applying its changes in order.
//! - [`tree`]: the sidebar as rows (workstation > group > channel > task), with folding, the
//!   "needs you" filter and the counts a folded branch shows.
//! - [`nav`]: the keyboard moves over those rows.
//! - [`palette`]: the command palette's rows for what you type.
//! - [`time`]: short relative times ("now", "5m", "2h", "3d").
//!
//! Nothing here touches a window, a socket, a disk or a clock: times are passed in.

pub mod nav;
pub mod palette;
pub mod time;
pub mod tree;
mod workspace;

pub use workspace::{ApplyError, Workspace};

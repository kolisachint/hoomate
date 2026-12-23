//! The hoomate model and the wire protocol between `hoomate host` and its clients.
//!
//! The model is a tree: one [`Workstation`] holds [`Group`]s, a group holds [`Channel`]s, and a
//! channel holds [`Task`]s. A group only groups. A channel is where the person works: its feed
//! has their asks and the coordinator's answers. A task is one piece of work done by one hoocode
//! session; the session itself is hidden behind [`SessionRef`] (v1 shows only the command that
//! opens it in the hoocode TUI). A chat is a [`Channel`] outside the groups that only answers and
//! writes [`Artefact`]s. A [`Schedule`] starts tasks by itself.
//!
//! The wire is LF-delimited JSON over TCP (see [`frame`]). The client sends [`ClientMessage`]s
//! and the host answers with [`HostMessage`]s. The first message on a connection is
//! [`ClientMessage::Hello`] with the pairing token; the host answers [`HostMessage::Welcome`]
//! with a full [`Snapshot`] and then streams [`Change`]s, each with the next revision number.

pub mod frame;
mod model;
mod settings;
mod wire;

pub use model::*;
pub use settings::*;
pub use wire::*;

/// Bumped when a message changes in a way an older peer cannot read.
pub const PROTOCOL_VERSION: u32 = 4;

/// The host's TCP port unless `--listen` says otherwise ("HOO" on a phone keypad is 466; 7466).
pub const DEFAULT_PORT: u16 = 7466;

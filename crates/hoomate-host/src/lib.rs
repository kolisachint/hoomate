//! The hoomate host.
//!
//! One process on the always-on laptop. It keeps the workspace (groups, channels, tasks and
//! their threads), turns what the person says into tasks, runs one worker per task through an
//! [`Engine`](hoomate_engine::Engine), and streams every change to the paired clients.
//!
//! ```text
//!  clients ──TCP──▶ server ──Input──▶ core thread (Host: store + coordinator) ──EngineCmd──▶ engine thread
//!     ▲                                   │  ▲                                                   │
//!     └────────── Changed{rev} ───────────┘  └──────────────── EngineEvent ──────────────────────┘
//! ```
//!
//! Everything that changes state happens on the core thread, one input at a time, so there are
//! no locks around the workspace and every change gets the next revision.

pub mod alert;
pub mod config;
pub mod coordinator;
pub mod documents;
pub mod mirror;
pub mod server;
pub mod service;
pub mod settings;
pub mod store;
pub mod token;

pub use config::{Config, Paths};
pub use coordinator::{EngineCmd, Host};
pub use server::{Input, Listen, MakeEngine, Workers, nobody_else, run};

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

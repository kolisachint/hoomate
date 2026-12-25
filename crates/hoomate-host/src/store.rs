//! The workspace on disk, and the log of changes waiting to go out.
//!
//! Every change goes through [`Store::commit`]: it gets the next revision, is applied to the
//! workspace, and waits in the outbox until the core thread sends it to the clients. The core
//! thread saves after each input it handles, so a crash loses at most that one input.

use std::io;
use std::path::PathBuf;

use hoomate_core::Workspace;
use hoomate_protocol::{Change, Snapshot};
use serde::{Deserialize, Serialize};

/// The state.json format this hoomate writes. Format 1 (v0.1) is read and brought up to date:
/// its done tasks are closed, since v0.1 had no open done tasks. State from before format 3
/// (v0.1.18 and older) has no artefacts, contexts or schedules: the host makes them from the
/// messages when it starts ([`Store::before_artefacts`]).
pub const FORMAT: u32 = 3;

/// The most messages kept per channel feed or task thread.
pub const KEEP: usize = 2000;
/// The most sent to a client in its first snapshot.
pub const SEND: usize = 200;

#[derive(Serialize, Deserialize)]
struct Saved {
    format: u32,
    rev: u64,
    next_id: u64,
    snapshot: Snapshot,
}

pub struct Store {
    pub ws: Workspace,
    next_id: u64,
    path: Option<PathBuf>,
    outbox: Vec<(u64, Change)>,
    dirty: bool,
    /// The file was from before format 3, and the host has not brought it up to date yet.
    pub before_artefacts: bool,
}

impl Store {
    /// A store that is never saved (tests).
    pub fn in_memory() -> Store {
        Store {
            ws: Workspace::default(),
            next_id: 1,
            path: None,
            outbox: Vec::new(),
            dirty: false,
            before_artefacts: false,
        }
    }

    /// Opens state.json, or starts empty if there is none.
    pub fn open(path: PathBuf) -> io::Result<Store> {
        let mut s = Store::in_memory();
        match std::fs::read(&path) {
            Ok(bytes) => {
                let mut saved: Saved = serde_json::from_slice(&bytes).map_err(|e| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("{} is not valid: {e}", path.display()),
                    )
                })?;
                if saved.format > FORMAT {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "{} was written by a newer hoomate (format {})",
                            path.display(),
                            saved.format
                        ),
                    ));
                }
                if saved.format < 2 {
                    for t in &mut saved.snapshot.tasks {
                        t.closed = t.state == hoomate_protocol::TaskState::Done;
                    }
                    s.dirty = true;
                }
                s.before_artefacts = saved.format < 3;
                s.ws = Workspace::from_snapshot(saved.rev, saved.snapshot);
                s.next_id = saved.next_id.max(1);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        s.path = Some(path);
        Ok(s)
    }

    /// A new id: a prefix and a number that is never reused.
    pub fn id(&mut self, prefix: &str) -> String {
        let n = self.next_id;
        self.next_id += 1;
        self.dirty = true;
        format!("{prefix}{n}")
    }

    pub fn commit(&mut self, change: Change) {
        // Long threads keep their tail.
        if let Change::Message { place, .. } = &change
            && self.ws.messages(place).len() >= KEEP
        {
            self.trim();
        }
        self.ws.rev += 1;
        self.ws.apply_unchecked(change.clone());
        self.outbox.push((self.ws.rev, change));
        self.dirty = true;
    }

    /// Keeps the newest messages of every feed and thread (clients keep what they have).
    fn trim(&mut self) {
        let rev = self.ws.rev;
        self.ws = Workspace::from_snapshot(rev, self.ws.to_snapshot(KEEP - KEEP / 4));
    }

    /// Leaves out entries made while old state is brought up to date (before any client joined).
    pub fn drop_artefacts(&mut self, ids: &[String]) {
        self.ws.artefacts.retain(|a| !ids.contains(&a.id));
        self.outbox.retain(
            |(_, c)| !matches!(c, Change::Artefact { artefact } if ids.contains(&artefact.id)),
        );
        self.dirty = true;
    }

    /// The changes since the last call.
    pub fn drain(&mut self) -> Vec<(u64, Change)> {
        std::mem::take(&mut self.outbox)
    }

    pub fn snapshot(&self) -> Snapshot {
        self.ws.to_snapshot(SEND)
    }

    pub fn save(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            self.dirty = false;
            return Ok(());
        };
        if !self.dirty {
            return Ok(());
        }
        let saved = Saved {
            format: FORMAT,
            rev: self.ws.rev,
            next_id: self.next_id,
            snapshot: self.ws.to_snapshot(usize::MAX),
        };
        let bytes = serde_json::to_vec(&saved).map_err(io::Error::other)?;
        crate::config::write_atomic(path, &bytes)?;
        self.dirty = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoomate_protocol::{Group, Workstation};

    #[test]
    fn commits_number_changes_and_survive_a_reopen() {
        let dir = std::env::temp_dir().join(format!("hoomate-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        let _ = std::fs::remove_file(&path);

        let mut s = Store::open(path.clone()).unwrap();
        assert_eq!(s.ws.rev, 0);
        let gid = s.id("g");
        s.commit(Change::Workstation {
            workstation: Workstation {
                id: "w".into(),
                name: "laptop".into(),
                host_version: String::new(),
                hoocode_version: String::new(),
                hoocode_trouble: String::new(),
                mac: false,
                folders: Vec::new(),
            },
        });
        s.commit(Change::Group {
            group: Group {
                id: gid.clone(),
                name: "Personal".into(),
                ..Default::default()
            },
        });
        let out = s.drain();
        assert_eq!(out.iter().map(|(r, _)| *r).collect::<Vec<_>>(), vec![1, 2]);
        assert!(s.drain().is_empty());
        s.save().unwrap();

        let mut again = Store::open(path).unwrap();
        assert_eq!(again.ws.rev, 2);
        assert_eq!(again.ws.groups[0].name, "Personal");
        assert_ne!(again.id("g"), gid, "ids are never reused");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn format_1_done_tasks_open_closed() {
        let dir = std::env::temp_dir().join(format!("hoomate-store-v1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        let task = |id: &str, state: &str| {
            serde_json::json!({"id": id, "channel_id": "c1", "title": id, "state": state,
                "summary": "", "steps": [], "created_at": 0, "updated_at": 0})
        };
        let v1 = serde_json::json!({"format": 1, "rev": 3, "next_id": 9, "snapshot": {
            "workstation": null, "groups": [], "channels": [], "messages": [],
            "tasks": [task("t1", "done"), task("t2", "stopped")]}});
        std::fs::write(&path, v1.to_string()).unwrap();
        let s = Store::open(path).unwrap();
        assert!(s.ws.task("t1").unwrap().closed);
        assert!(!s.ws.task("t2").unwrap().closed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

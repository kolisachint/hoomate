//! What a device keeps of its laptop, so that it is not empty-handed while the laptop is away: the
//! workspace as it was last seen, and copies of the artefacts. An artefact opens, saves and shares
//! from its copy; one that never came here can't.
//!
//! In the folder the app gives, per laptop:
//!
//! ```text
//! <laptop>/workspace.json                    the last snapshot
//! <laptop>/files/<artefact>/<version>/<name> its newest copy, under its own name
//! <laptop>/beside/<key>                      a file that an HTML page showed
//! ```

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hoomate_core::attach::safe_name;
use hoomate_core::document::file_name;
use hoomate_core::{Workspace, artefacts};
use hoomate_protocol::{Artefact, Snapshot};
use serde::{Deserialize, Serialize};

use crate::Pairing;

/// The most messages kept of each place.
const MESSAGES: usize = 50;
/// The most bytes of artefacts kept; the oldest go first.
pub(crate) const MOST: u64 = 1024 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Seen {
    rev: u64,
    snapshot: Snapshot,
}

pub(crate) struct Keep {
    dir: PathBuf,
}

impl Keep {
    pub fn new(root: &Path, laptop: &Pairing) -> Keep {
        // The laptop's address changes with the network; its token stays.
        Keep {
            dir: root.join(key(&[&laptop.token])),
        }
    }

    pub fn forget(&self) {
        let _ = fs::remove_dir_all(&self.dir);
    }

    pub fn workspace(&self) -> Option<Workspace> {
        let bytes = fs::read(self.dir.join("workspace.json")).ok()?;
        let seen: Seen = serde_json::from_slice(&bytes).ok()?;
        Some(Workspace::from_snapshot(seen.rev, seen.snapshot))
    }

    /// When the workspace was last saved.
    pub fn seen_at(&self) -> Option<i64> {
        let at = fs::metadata(self.dir.join("workspace.json")).ok()?;
        let at = at.modified().ok()?;
        let at = at.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(at.as_millis() as i64)
    }

    pub fn save_workspace(&self, ws: &Workspace) -> io::Result<()> {
        let seen = Seen {
            rev: ws.rev,
            snapshot: ws.to_snapshot(MESSAGES),
        };
        let bytes = serde_json::to_vec(&seen).map_err(io::Error::other)?;
        write(&self.dir.join("workspace.json"), &bytes)
    }

    /// The newest copy of an artefact, under the name it has now, and its version.
    pub fn file(&self, a: &Artefact) -> Option<(PathBuf, u32)> {
        let (version, dir) = self.versions(&a.id).into_iter().max_by_key(|(v, _)| *v)?;
        let there = fs::read_dir(&dir).ok()?.flatten().next()?.path();
        let named = dir.join(name_of(a));
        if there != named {
            // It was renamed since.
            fs::rename(&there, &named).ok()?;
        }
        Some((named, version))
    }

    /// Where a copy on its way goes. `n` tells two of the same artefact apart.
    pub fn half(&self, n: u64) -> io::Result<(PathBuf, fs::File)> {
        let path = self.dir.join(format!("half-{n}"));
        private_dir(&self.dir)?;
        let file = fs::File::create(&path)?;
        Ok((path, file))
    }

    /// Puts a whole copy in its place, instead of the older ones.
    pub fn put(&self, a: &Artefact, half: &Path) -> io::Result<PathBuf> {
        let old = self.versions(&a.id);
        let dir = self.artefact(&a.id).join(a.version.to_string());
        fs::create_dir_all(&dir)?;
        let to = dir.join(name_of(a));
        fs::rename(half, &to)?;
        for (version, dir) in old {
            if version < a.version {
                let _ = fs::remove_dir_all(dir);
            }
        }
        Ok(to)
    }

    pub fn beside(&self, asked: &[&str]) -> Option<Vec<u8>> {
        fs::read(self.dir.join("beside").join(key(asked))).ok()
    }

    pub fn put_beside(&self, asked: &[&str], bytes: &[u8]) {
        let file = self.dir.join("beside").join(key(asked));
        // A page asks for the same files each time it opens.
        if fs::metadata(&file).is_ok_and(|m| m.len() == bytes.len() as u64)
            && fs::read(&file).is_ok_and(|b| b == bytes)
        {
            return;
        }
        let _ = write(&file, bytes);
    }

    /// Lets go of the artefacts that were removed, and of the oldest ones over `most` bytes. Gives
    /// what the rest takes.
    pub fn tidy(&self, ws: &Workspace, most: u64) -> u64 {
        let mut all: Vec<&Artefact> = ws.artefacts.iter().collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.at));
        // The pages' own files are few and small; too many of them come again with their pages.
        let beside = self.dir.join("beside");
        let mut sum: u64 = fs::read_dir(&beside)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum();
        if sum > most / 4 {
            let _ = fs::remove_dir_all(&beside);
            sum = 0;
        }
        for a in &all {
            let Some((file, _)) = self.file(a) else {
                continue;
            };
            let size = fs::metadata(&file).map_or(0, |m| m.len());
            if a.removed_at.is_some() || sum + size > most {
                let _ = fs::remove_dir_all(self.artefact(&a.id));
            } else {
                sum += size;
            }
        }
        let known: std::collections::HashSet<String> = all.iter().map(|a| safe(&a.id)).collect();
        for dir in fs::read_dir(self.dir.join("files")).into_iter().flatten() {
            if let Ok(dir) = dir
                && !known.contains(&*dir.file_name().to_string_lossy())
            {
                let _ = fs::remove_dir_all(dir.path());
            }
        }
        sum
    }

    fn artefact(&self, id: &str) -> PathBuf {
        self.dir.join("files").join(safe(id))
    }

    fn versions(&self, id: &str) -> Vec<(u32, PathBuf)> {
        fs::read_dir(self.artefact(id))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
            .collect()
    }
}

fn name_of(a: &Artefact) -> String {
    safe_name(&file_name(&artefacts::open_path(a)))
}

/// An id as a folder's name.
fn safe(id: &str) -> String {
    id.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// A short name for `parts` that stays the same (FNV-1a).
fn key(parts: &[&str]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in parts.iter().flat_map(|p| p.bytes().chain([0])) {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// A folder that only the person can read.
fn private_dir(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Writes a whole file or none.
fn write(to: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = to.parent().unwrap_or(to);
    private_dir(dir)?;
    let half = to.with_extension("half");
    fs::File::create(&half)?.write_all(bytes)?;
    fs::rename(&half, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoomate_protocol::Change;

    fn keep(name: &str) -> Keep {
        let root = std::env::temp_dir().join(format!("hoomate-keep-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let laptop = Pairing::parse("hoomate://h?token=0123").unwrap();
        Keep::new(&root, &laptop)
    }

    fn artefact(id: &str, path: &str, version: u32, at: i64) -> Artefact {
        Artefact {
            id: id.into(),
            channel_id: "c".into(),
            path: path.into(),
            version,
            at,
            ..Default::default()
        }
    }

    fn put(k: &Keep, a: &Artefact, bytes: &[u8]) -> PathBuf {
        let (half, mut f) = k.half(1).unwrap();
        f.write_all(bytes).unwrap();
        k.put(a, &half).unwrap()
    }

    #[test]
    fn the_newest_copy_stays_under_its_name() {
        let k = keep("newest");
        let a = artefact("a1", "notes/plan.md", 1, 0);
        assert_eq!(k.file(&a), None);
        put(&k, &a, b"one");
        let two = artefact("a1", "notes/plan.md", 2, 0);
        let file = put(&k, &two, b"two");
        assert_eq!(file.file_name().unwrap(), "plan.md");
        assert_eq!(k.file(&two), Some((file.clone(), 2)));
        assert_eq!(fs::read(&file).unwrap(), b"two");
        // Renamed on the laptop: the copy follows.
        let renamed = artefact("a1", "notes/spring.md", 2, 0);
        let (file, _) = k.file(&renamed).unwrap();
        assert_eq!(file.file_name().unwrap(), "spring.md");
        // Another version is on its way: this one is what there is.
        assert_eq!(
            k.file(&artefact("a1", "notes/spring.md", 3, 0)).unwrap().1,
            2
        );
        k.forget();
    }

    #[test]
    fn what_is_removed_or_too_much_goes() {
        let k = keep("tidy");
        let mut ws = Workspace::default();
        let mut gone = artefact("a1", "a.md", 1, 1);
        let old = artefact("a2", "b.md", 1, 2);
        let new = artefact("a3", "c.md", 1, 3);
        for a in [&gone, &old, &new, &artefact("a9", "z.md", 1, 9)] {
            put(&k, a, b"12345");
        }
        gone.removed_at = Some(1);
        for a in [&gone, &old, &new] {
            ws.apply_unchecked(Change::Artefact {
                artefact: a.clone(),
            });
        }
        assert_eq!(k.tidy(&ws, 100), 10);
        assert!(k.file(&gone).is_none() && k.file(&artefact("a9", "z.md", 1, 9)).is_none());
        assert_eq!(k.tidy(&ws, 7), 5);
        assert!(k.file(&old).is_none() && k.file(&new).is_some());
        // What pages showed counts too, and goes when it is a lot.
        k.put_beside(&["c", "p", "x.css"], b"css");
        assert_eq!(k.tidy(&ws, 100), 8);
        assert_eq!(k.tidy(&ws, 10), 5);
        assert_eq!(k.beside(&["c", "p", "x.css"]), None);
        k.forget();
    }

    #[test]
    fn the_workspace_comes_back() {
        let k = keep("workspace");
        assert!(k.workspace().is_none());
        let mut ws = Workspace::default();
        ws.apply(
            1,
            Change::Artefact {
                artefact: artefact("a1", "a.md", 1, 1),
            },
        )
        .unwrap();
        k.save_workspace(&ws).unwrap();
        assert_eq!(k.workspace(), Some(ws));
        k.put_beside(&["c", "p", "x.css"], b"css");
        assert_eq!(k.beside(&["c", "p", "x.css"]).unwrap(), b"css");
        assert_eq!(k.beside(&["c", "px", ".css"]), None);
        k.forget();
        assert!(k.workspace().is_none());
    }
}

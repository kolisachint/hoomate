//! Artefacts: the files that agents made and the person sent, one entry per file.
//!
//! An entry is made when a turn ends. Rename, move and remove act on the real file: the messages
//! that name it and the links to it in the folder follow. A removed file waits in
//! `.hoomate/removed` of its folder, so it can come back.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use hoomate_core::artefacts::{self, FileKind};
use hoomate_core::{attach, document};
use hoomate_protocol::{
    Artefact, AskMode, Author, Change, ClientMessage, Document, Message, Millis, Note, Place,
};

use super::{Host, Made};

type Done = Result<(), String>;

/// Where removed files wait, inside their folder.
const REMOVED: &str = ".hoomate/removed";
/// The most files looked through for links to a renamed one.
const LOOK_AT: usize = 2_000;
const MAX_LINKED: u64 = 1024 * 1024;

impl Host {
    /// Handles a request about artefacts. `Err` is the refusal.
    pub(super) fn artefacts(&mut self, m: ClientMessage) -> Done {
        match m {
            ClientMessage::RenameArtefact { artefact_id, name } => {
                self.rename_artefact(&artefact_id, &name)
            }
            ClientMessage::MoveArtefact {
                artefact_id,
                channel_id,
            } => self.move_artefact(&artefact_id, &channel_id),
            ClientMessage::RemoveArtefact { artefact_id } => self.remove_artefact(&artefact_id),
            ClientMessage::RestoreArtefact { artefact_id } => self.restore_artefact(&artefact_id),
            ClientMessage::AddArtefacts { channel_id, files } => {
                self.channel_here(&channel_id)?;
                let saved = self.save_files(&channel_id, &files)?;
                self.sent_by_you(&channel_id, &saved);
                Ok(())
            }
            ClientMessage::AskArtefact { artefact_id, text } => {
                self.ask_artefact(&artefact_id, &text)
            }
            _ => Ok(()),
        }
    }

    fn artefact_here(&self, id: &str) -> Result<Artefact, String> {
        self.store
            .ws
            .artefact(id)
            .cloned()
            .ok_or_else(|| "That artefact is gone.".into())
    }

    // ---- made -----------------------------------------------------------------------------

    /// Keeps a file as an artefact: a new one, or the next version of the one at its path.
    fn keep(
        &mut self,
        channel_id: &str,
        path: &str,
        task_id: Option<&str>,
        by_you: bool,
        at: Millis,
    ) -> String {
        let artefact = match artefacts::by_path(&self.store.ws, channel_id, path) {
            Some(a) => Artefact {
                version: a.version + u32::from(!by_you),
                task_id: task_id.map(str::to_string).or(a.task_id.clone()),
                at,
                ..a.clone()
            },
            None => Artefact {
                id: self.store.id("a"),
                channel_id: channel_id.into(),
                path: path.into(),
                task_id: task_id.map(str::to_string),
                by_you,
                version: 1,
                at,
                ..Default::default()
            },
        };
        let id = artefact.id.clone();
        self.store.commit(Change::Artefact { artefact });
        id
    }

    /// The files a turn made. Returns the ones worth showing.
    pub(super) fn made(
        &mut self,
        channel_id: &str,
        task_id: Option<&str>,
        docs: Vec<Document>,
    ) -> Vec<Document> {
        let at = self.now();
        let docs: Vec<Document> = docs
            .into_iter()
            .filter_map(|d| self.copy_in(channel_id, d))
            .collect();
        for d in &docs {
            self.keep(channel_id, &d.path, task_id, false, at);
        }
        docs
    }

    /// The files of a turn that are results: what there is to read or look at, not the code and
    /// styles behind it. When code is all that a turn made, the code is the result. `own`: the
    /// channel's folder. In a project of the person's own (`None`) changed code is no result.
    pub(super) fn results(&self, key: &str, own: Option<&str>, made: Made) -> Vec<Document> {
        let mut docs = made.chosen;
        if let Some(folder) = own {
            // What a step wrote may be gone by now: hoocode's list has only what is still there.
            let listed = !docs.is_empty();
            for d in made.wrote {
                let there = !listed || Path::new(folder).join(&d.path).exists();
                if there && !docs.iter().any(|o| o.path == d.path) {
                    docs.push(d);
                }
            }
            docs = self.with_found(key, folder, docs);
        }
        let docs = once_each(docs, own);
        let (keep, code): (Vec<_>, Vec<_>) = docs
            .into_iter()
            .partition(|d| artefacts::worth_keeping(&d.path));
        if keep.is_empty() && own.is_some() {
            return code
                .into_iter()
                .filter(|d| artefacts::worth_naming(&d.path))
                .collect();
        }
        keep
    }

    /// `docs`, the files a turn said it wrote, and the ones it made without saying so: a script's
    /// picture, a page printed into a file. They are the ones in the folder that are newer than
    /// the turn. A folder under git changes for many reasons, and another turn in the same folder
    /// makes files too: then only what the turn said counts.
    fn with_found(&self, key: &str, folder: &str, mut docs: Vec<Document>) -> Vec<Document> {
        let Some(&began) = self.began.get(key) else {
            return docs;
        };
        let root = Path::new(folder);
        let shared = self.began.keys().any(|k| {
            k != key
                && match hoomate_engine::channel_of(k) {
                    Some(c) => self
                        .store
                        .ws
                        .channel(c)
                        .is_some_and(|c| c.chat && c.folder == folder),
                    None => self.store.ws.task(k).is_some_and(|t| {
                        t.folder.is_empty() && self.folder_of(&t.channel_id) == folder
                    }),
                }
        });
        if folder.is_empty() || shared || root.join(".git").exists() {
            return docs;
        }
        for path in newer_files(root, began) {
            if !docs.iter().any(|d| d.path == path) {
                docs.push(Document {
                    title: document::file_name(&path),
                    kind: String::new(),
                    path,
                });
            }
        }
        docs
    }

    /// A picture or video made outside the channel folder (the Image and Video tools save in the
    /// session's own folders) is copied into the folder, under `attachments/`, and named there, so it can be
    /// opened and kept like every other artefact. One already in the folder is left as it
    /// is; one that is no picture, or too big to keep, is left out altogether.
    fn copy_in(&self, channel_id: &str, doc: Document) -> Option<Document> {
        let most = match FileKind::of(&doc.path) {
            FileKind::Picture => attach::MAX_BYTES as u64,
            FileKind::Video => crate::documents::MAX_COPY,
            _ => return Some(doc),
        };
        let folder = self
            .store
            .ws
            .channel(channel_id)
            .map(|c| c.folder.clone())
            .unwrap_or_default();
        if folder.is_empty() {
            return Some(doc);
        }
        let root = Path::new(&folder);
        let src = if Path::new(&doc.path).is_absolute() {
            PathBuf::from(&doc.path)
        } else {
            root.join(&doc.path)
        };
        if let (Ok(inside_root), Ok(file)) =
            (std::fs::canonicalize(root), std::fs::canonicalize(&src))
            && file.starts_with(&inside_root)
        {
            return Some(doc);
        }
        if !Path::new(&doc.path).is_absolute() {
            // A relative path the folder does not hold: keep the row as it was kept before.
            return Some(doc);
        }
        let meta = std::fs::metadata(&src).ok()?;
        if !meta.is_file() || meta.len() > most {
            return None;
        }
        if attach::is_picture(&doc.path)
            && attach::picture_kind(&std::fs::read(&src).ok()?).is_none()
        {
            return None;
        }
        let rel = attach::place(&picture_name(&doc), |p| root.join(p).exists());
        let dir = root.join(attach::FOLDER);
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::copy(&src, root.join(&rel)).ok()?;
        Some(Document {
            path: rel.clone(),
            title: document::file_name(&rel),
            ..doc
        })
    }

    pub(super) fn sent_by_you(&mut self, channel_id: &str, files: &[String]) {
        let at = self.now();
        for f in files {
            self.keep(channel_id, f, None, true, at);
        }
    }

    /// The person's results so far, for state from before artefacts: each file once, with as
    /// many versions as there were results that named it.
    pub(super) fn collect_artefacts(&mut self) {
        let mut found: Vec<(Millis, String, Option<String>, bool, String)> = Vec::new();
        for c in &self.store.ws.channels {
            for m in self.store.ws.messages(&Place::Channel(c.id.clone())) {
                let docs = m.item.iter().flat_map(|i| &i.documents).chain(&m.documents);
                for d in docs.filter(|d| artefacts::worth_keeping(&d.path)) {
                    found.push((m.at, c.id.clone(), m.task_id.clone(), false, d.path.clone()));
                }
                for f in &m.attachments {
                    found.push((m.at, c.id.clone(), None, true, f.clone()));
                }
            }
        }
        for t in self.store.ws.tasks() {
            for m in self.store.ws.messages(&Place::Task(t.id.clone())) {
                for f in &m.attachments {
                    found.push((m.at, t.channel_id.clone(), None, true, f.clone()));
                }
            }
        }
        found.sort_by_key(|f| f.0);
        for (at, channel, task, by_you, path) in found {
            self.keep(&channel, &path, task.as_deref(), by_you, at);
        }
        // Files that are not on the disk any more have nothing to open.
        let missing: Vec<String> = self
            .store
            .ws
            .artefacts
            .iter()
            .filter(|a| !Path::new(&artefacts::full_path(&self.store.ws, a)).is_file())
            .map(|a| a.id.clone())
            .collect();
        self.store.drop_artefacts(&missing);
    }

    // ---- changed by the person --------------------------------------------------------------

    fn rename_artefact(&mut self, id: &str, name: &str) -> Done {
        let a = self.artefact_here(id)?;
        let name = artefacts::renamed(&a.path, name).ok_or("Give it a name first.")?;
        let old_name = document::file_name(&a.path);
        if name == old_name {
            return Ok(());
        }
        let path = with_name(&a.path, &name);
        self.may_open(&artefacts::folder_of(&self.store.ws, &a))?;
        let from = PathBuf::from(artefacts::full_path(&self.store.ws, &a));
        let to = with_name(&from.to_string_lossy(), &name);
        // A change of case only is the same file on a Mac.
        if Path::new(&to).exists() && !name.eq_ignore_ascii_case(&old_name) {
            return Err(format!("There is a file called {name} already."));
        }
        std::fs::rename(&from, &to).map_err(|e| file_error(&old_name, &e))?;
        let folder = artefacts::folder_of(&self.store.ws, &a);
        follow_links(Path::new(&folder), &a.path, &path);
        self.repath(&a, &path);
        self.store.commit(Change::Artefact {
            artefact: Artefact { path, ..a },
        });
        Ok(())
    }

    fn move_artefact(&mut self, id: &str, channel_id: &str) -> Done {
        let a = self.artefact_here(id)?;
        let to = self.channel_here(channel_id)?;
        if a.channel_id == to.id {
            return Ok(());
        }
        if to.folder.is_empty() {
            return Err(format!("{} has no folder to keep files in.", to.name));
        }
        self.may_open(&artefacts::folder_of(&self.store.ws, &a))?;
        self.may_open(&to.folder)?;
        let from = artefacts::full_path(&self.store.ws, &a);
        let name = document::file_name(&a.path);
        let root = PathBuf::from(&to.folder);
        std::fs::create_dir_all(&root).map_err(|e| file_error(&name, &e))?;
        let new = attach::free_name(&name, |n| root.join(n).exists());
        move_file(Path::new(&from), &root.join(&new)).map_err(|e| file_error(&name, &e))?;
        // The messages that named it still find it, by its full path.
        self.repath(&a, &root.join(&new).to_string_lossy());
        self.store.commit(Change::Artefact {
            artefact: Artefact {
                channel_id: to.id,
                path: new,
                folder: String::new(),
                ..a
            },
        });
        Ok(())
    }

    fn remove_artefact(&mut self, id: &str) -> Done {
        let a = self.artefact_here(id)?;
        if a.removed_at.is_some() {
            return Ok(());
        }
        self.may_open(&artefacts::folder_of(&self.store.ws, &a))?;
        let from = artefacts::full_path(&self.store.ws, &a);
        let to = self.removed_path(&a);
        // A file that is gone already leaves only its entry.
        if Path::new(&from).exists() {
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| file_error(&document::file_name(&a.path), &e))?;
            }
            move_file(Path::new(&from), &to)
                .map_err(|e| file_error(&document::file_name(&a.path), &e))?;
        }
        self.store.commit(Change::Artefact {
            artefact: Artefact {
                removed_at: Some(self.now()),
                ..a
            },
        });
        Ok(())
    }

    /// The channel gets another folder: what it has stays where it is, and says so.
    pub(crate) fn keep_in_folder(&mut self, channel_id: &str) {
        let Some(folder) = self.store.ws.channel(channel_id).map(|c| c.folder.clone()) else {
            return;
        };
        let own: Vec<Artefact> = self
            .store
            .ws
            .artefacts
            .iter()
            .filter(|a| a.channel_id == channel_id && a.folder.is_empty())
            .filter(|a| !a.path.starts_with('/'))
            .cloned()
            .collect();
        for a in own {
            // The messages that name it find it by its full path.
            let full = artefacts::full_path(&self.store.ws, &a);
            self.repath(&a, &full);
            self.store.commit(Change::Artefact {
                artefact: Artefact {
                    folder: folder.clone(),
                    ..a
                },
            });
        }
    }

    fn removed_path(&self, a: &Artefact) -> PathBuf {
        Path::new(&artefacts::folder_of(&self.store.ws, a))
            .join(REMOVED)
            .join(format!("{}-{}", a.id, document::file_name(&a.path)))
    }

    fn restore_artefact(&mut self, id: &str) -> Done {
        let a = self.artefact_here(id)?;
        if a.removed_at.is_none() {
            return Ok(());
        }
        self.may_open(&artefacts::folder_of(&self.store.ws, &a))?;
        let name = document::file_name(&a.path);
        let from = self.removed_path(&a);
        let full = PathBuf::from(artefacts::full_path(&self.store.ws, &a));
        let dir = full.parent().map(Path::to_path_buf).unwrap_or_default();
        let free = attach::free_name(&name, |n| dir.join(n).exists());
        std::fs::create_dir_all(&dir).map_err(|e| file_error(&name, &e))?;
        move_file(&from, &dir.join(&free)).map_err(|e| file_error(&name, &e))?;
        let path = with_name(&a.path, &free);
        self.store.commit(Change::Artefact {
            artefact: Artefact {
                path,
                removed_at: None,
                ..a
            },
        });
        Ok(())
    }

    /// Puts the new path in every message that names the file.
    fn repath(&mut self, a: &Artefact, new: &str) {
        let full = artefacts::full_path(&self.store.ws, a);
        let own: HashSet<Place> = std::iter::once(Place::Channel(a.channel_id.clone()))
            .chain(
                self.store
                    .ws
                    .tasks_in(&a.channel_id)
                    .map(|t| Place::Task(t.id.clone())),
            )
            .collect();
        let mut changed: Vec<(Place, Message)> = Vec::new();
        for (place, list) in self.store.ws.all_messages() {
            let here = own.contains(place);
            let is = |p: &str| p == full || (here && p == a.path);
            for m in list {
                let docs = || {
                    m.documents
                        .iter()
                        .chain(m.item.iter().flat_map(|i| &i.documents))
                };
                if !docs().any(|d| is(&d.path)) && !m.attachments.iter().any(|p| is(p)) {
                    continue;
                }
                let mut m = m.clone();
                for d in m
                    .documents
                    .iter_mut()
                    .chain(m.item.iter_mut().flat_map(|i| &mut i.documents))
                    .filter(|d| is(&d.path))
                {
                    d.path = new.to_string();
                    d.title = document::file_name(new);
                }
                for p in m.attachments.iter_mut().filter(|p| is(p)) {
                    *p = new.to_string();
                }
                changed.push((place.clone(), m));
            }
        }
        for (place, message) in changed {
            self.store.commit(Change::Message { place, message });
        }
    }

    // ---- asked about --------------------------------------------------------------------------

    /// A question or a change goes to the one that made it: its task, else its chat or channel.
    fn ask_artefact(&mut self, id: &str, text: &str) -> Done {
        let a = self.artefact_here(id)?;
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        if let Some(why) = self.store.ws.cant_ask_about(&a.id, text) {
            return Err(why);
        }
        let note = Note::About {
            artefact_id: a.id.clone(),
        };
        let task = a
            .task_id
            .as_deref()
            .and_then(|t| self.task(t))
            .filter(|t| self.store.ws.is_live(&t.channel_id));
        if let Some(t) = task {
            self.used(&t.channel_id);
            self.reply(&t.id, text, Author::You, &[], Some(note));
            return Ok(());
        }
        if !self.store.ws.is_live(&a.channel_id) {
            return Err("It has no channel now. Move it to one, then ask there.".into());
        }
        self.ask(&a.channel_id, text, AskMode::Auto, &[], Some(note));
        Ok(())
    }

    /// The person's words with the file they are about, for the agent.
    pub(super) fn words_about(&self, note: Option<&Note>, words: &str) -> String {
        match note {
            Some(Note::About { artefact_id }) => match self.store.ws.artefact(artefact_id) {
                Some(a) => format!(
                    "About the file {}: {words}\n\nWhen this asks for a change, change that file \
                     itself, under the same name.",
                    artefacts::full_path(&self.store.ws, a)
                ),
                None => words.to_string(),
            },
            _ => words.to_string(),
        }
    }
}

/// `path` with another file name.
/// The most files a turn makes without saying so that still read as results, and the most looked at.
const MOST_FOUND: usize = 20;

/// The name that a made picture gets: from what it shows, when that is known.
fn picture_name(doc: &Document) -> String {
    let file = document::file_name(&doc.path);
    let words: Vec<&str> = doc.title.split_whitespace().take(6).collect();
    let shows = words.join(" ");
    match attach::extension(&file) {
        Some(end) if doc.title != file && shows.contains(char::is_alphanumeric) => {
            format!("{}.{end}", super::slug(&shows))
        }
        _ => file,
    }
}

/// Without the Image and Video tools' files that the agent also put in the folder under a name of its own.
fn once_each(docs: Vec<Document>, own: Option<&str>) -> Vec<Document> {
    let pictures = |outside: bool| {
        docs.iter().filter(move |d| {
            matches!(FileKind::of(&d.path), FileKind::Picture | FileKind::Video)
                && Path::new(&d.path).is_absolute() == outside
        })
    };
    let Some(folder) = own.filter(|_| pictures(true).next().is_some()) else {
        return docs;
    };
    let kept: Vec<Vec<u8>> = pictures(false)
        .filter_map(|d| std::fs::read(Path::new(folder).join(&d.path)).ok())
        .collect();
    let twice: HashSet<String> = pictures(true)
        .filter(|d| std::fs::read(&d.path).is_ok_and(|b| kept.contains(&b)))
        .map(|d| d.path.clone())
        .collect();
    docs.into_iter()
        .filter(|d| !twice.contains(&d.path))
        .collect()
}

/// The pages, documents, tables, pictures and videos under `root` written since `began`, oldest first, by
/// their path in it. None when there are too many to be results.
fn newer_files(root: &Path, began: std::time::SystemTime) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![(root.to_path_buf(), 0)];
    let mut looked = 0;
    while let Some((folder, depth)) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            looked += 1;
            if looked > LOOK_AT {
                return Vec::new();
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = entry.metadata() else { continue };
            if name.starts_with('.') {
                continue;
            }
            if meta.is_dir() {
                let not_theirs = ["node_modules", "target", "venv", "__pycache__"];
                let sent = depth == 0 && name == attach::FOLDER;
                if depth < 5 && !sent && !not_theirs.contains(&name.as_str()) {
                    folders.push((entry.path(), depth + 1));
                }
                continue;
            }
            let result = match FileKind::of(&name) {
                FileKind::Page | FileKind::Table | FileKind::Picture | FileKind::Video => true,
                FileKind::Document => document::is_markdown(&name),
                FileKind::Other => false,
            };
            let at = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            if meta.is_file()
                && result
                && at >= began
                && let Ok(path) = entry.path().strip_prefix(root)
            {
                found.push((at, path.to_string_lossy().into_owned()));
            }
        }
    }
    if found.len() > MOST_FOUND {
        return Vec::new();
    }
    found.sort();
    found.into_iter().map(|(_, path)| path).collect()
}

fn with_name(path: &str, name: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{name}"),
        None => name.to_string(),
    }
}

fn file_error(name: &str, e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        format!("{name} is not on the laptop any more.")
    } else {
        format!("{name} could not be changed: {e}")
    }
}

/// A rename, or a copy and a delete when the two places are on different disks.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            std::fs::copy(from, to)?;
            std::fs::remove_file(from)
        }
        r => r,
    }
}

/// Points the links in the folder's documents and pages at a file's new name.
fn follow_links(folder: &Path, old: &str, new: &str) {
    if old.starts_with('/') || folder.as_os_str().is_empty() {
        return;
    }
    let mut dirs = vec![PathBuf::new()];
    let mut seen = 0;
    while let Some(rel) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(folder.join(&rel)) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(kind) = e.file_type() else { continue };
            if name.starts_with('.') || name == "node_modules" || name == "target" {
                continue;
            }
            let at = rel.join(&name);
            if kind.is_dir() {
                dirs.push(at);
                continue;
            }
            seen += 1;
            if seen > LOOK_AT {
                return;
            }
            let path = at.to_string_lossy();
            let html = match FileKind::of(&path) {
                FileKind::Page => true,
                FileKind::Document => false,
                _ => continue,
            };
            if !kind.is_file() || e.metadata().is_ok_and(|m| m.len() > MAX_LINKED) {
                continue;
            }
            // Links are written from the file's own folder.
            let up = at.components().count() - 1;
            let here = at.parent().map(|p| p.to_string_lossy().into_owned());
            let link = |to: &str| match here.as_deref() {
                None | Some("") => to.to_string(),
                Some(dir) => match to.strip_prefix(dir).and_then(|r| r.strip_prefix('/')) {
                    Some(rest) => rest.to_string(),
                    None => format!("{}{to}", "../".repeat(up)),
                },
            };
            let full = folder.join(&at);
            if let Ok(text) = std::fs::read_to_string(&full)
                && let Some(text) = artefacts::follow_links(&text, html, &link(old), &link(new))
            {
                let _ = crate::config::write_atomic(&full, text.as_bytes());
            }
        }
    }
}

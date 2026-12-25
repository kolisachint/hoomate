//! The folders the agents work in, and whether the system lets hoomate open them.
//!
//! macOS asks the person before an app opens Desktop, Documents, Downloads, iCloud Drive or another
//! disk, and the question waits on the Mac's screen. An agent that starts there at night would
//! cause it with nobody to answer. So the host never opens such a place before the person pressed
//! Allow: the work waits as a question of its task, and goes on by itself once the place opens.
//!
//! macOS has no way to ask "is it allowed?" that can't show the question itself, so the host keeps
//! what came of the last try (`access.json`). The approval belongs to this program's signature. A
//! signature without a certificate is another one in each version, so an update can lose it.
//!
//! Every system can refuse a folder (its owner, its mode). hoocode then can't start there, and the
//! work waits in the same way.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hoomate_engine::{TaskBrief, channel_of};
use hoomate_protocol::{
    Ask, AskKind, Change, FolderNeed, Place, Standing, Task, TaskState, Workstation, need_id,
};
use serde::{Deserialize, Serialize};

use super::{EngineCmd, Host};

/// What the host tells an agent whose folder opened again in the middle of its work.
const BACK: &str = "Your folder could not be opened for a while, so your last step was cut short. \
It opens again now: see what is there and go on.";

/// What came of the last try to open a place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Tried {
    allowed: bool,
    /// The version of hoomate that tried.
    version: String,
}

/// Where the places of this machine are, and what is known of them.
#[derive(Debug, Default)]
pub struct Access {
    /// macOS: these places wait for the person's Allow.
    guarded: bool,
    home: PathBuf,
    file: Option<PathBuf>,
    /// An approval holds for the next version too (hoomate is signed with a certificate).
    keeps: bool,
    tried: BTreeMap<String, Tried>,
    /// place -> work that waits for it.
    held: BTreeMap<String, Vec<TaskBrief>>,
}

impl Access {
    /// `file`: where what came of each try is kept. `guarded`: this is macOS. `keeps`: hoomate has a
    /// signature that stays the same from one version to the next.
    pub fn new(home: PathBuf, file: PathBuf, guarded: bool, keeps: bool) -> Access {
        let tried = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Access {
            guarded,
            home,
            file: Some(file),
            keeps,
            tried,
            held: BTreeMap::new(),
        }
    }

    /// The place the system guards that a folder is in, as the person knows it: "Documents".
    fn place_of(&self, folder: &str) -> Option<String> {
        if !self.guarded {
            return None;
        }
        let path = Path::new(folder);
        if let Ok(disk) = path.strip_prefix("/Volumes") {
            let name = disk.components().next()?;
            return Some(name.as_os_str().to_string_lossy().into_owned());
        }
        let inside = path.strip_prefix(&self.home).ok()?;
        if inside.starts_with("Library/Mobile Documents") {
            return Some("iCloud Drive".into());
        }
        ["Desktop", "Documents", "Downloads"]
            .into_iter()
            .find(|d| inside.starts_with(d))
            .map(str::to_string)
    }

    fn standing(&self, place: &str) -> Standing {
        match self.tried.get(place) {
            None => Standing::NotAsked,
            Some(t) if self.guarded && !self.keeps && t.version != super::HOST_VERSION => {
                Standing::Lost
            }
            Some(t) if t.allowed => Standing::Allowed,
            Some(_) => Standing::Refused,
        }
    }

    /// The place that keeps work in `folder` waiting.
    fn blocks(&self, folder: &str) -> Option<(String, Standing)> {
        let place = self
            .place_of(folder)
            .or_else(|| self.tried.contains_key(folder).then(|| folder.to_string()))?;
        let standing = self.standing(&place);
        (standing != Standing::Allowed).then_some((place, standing))
    }

    fn note(&mut self, place: &str, allowed: bool) {
        let tried = Tried {
            allowed,
            version: super::HOST_VERSION.into(),
        };
        if self.tried.insert(place.to_string(), tried.clone()) == Some(tried) {
            return;
        }
        if !self.guarded && allowed {
            // Only what the system refuses is worth keeping there.
            self.tried.remove(place);
        }
        if let Some(file) = &self.file
            && let Ok(text) = serde_json::to_vec_pretty(&self.tried)
            && let Err(e) = crate::config::write_atomic(file, &text)
        {
            crate::server::log(&format!("could not save {}: {e}", file.display()));
        }
    }
}

/// What a task or a channel asks while its folder doesn't open.
fn question(place: &str, standing: Standing, guarded: bool) -> (String, String) {
    if !guarded {
        return (
            format!("hoomate can't open {place}"),
            "The system refuses it. Let your user read and write there. The work goes on by itself \
             once it opens."
                .into(),
        );
    }
    let after = "The work goes on by itself once it opens.";
    match standing {
        Standing::Refused => (
            format!("Your Mac doesn't let hoomate open {place}"),
            format!(
                "Turn on {place} for hoomate in System Settings, Privacy & Security, Files & \
                 Folders. {after}"
            ),
        ),
        Standing::Lost => (
            format!("Your Mac has to let hoomate open {place} again"),
            format!(
                "hoomate was updated, so macOS may ask once more. Press Allow on the Mac. {after}"
            ),
        ),
        _ => (
            format!("Your Mac has to let hoomate open {place}"),
            format!(
                "This work is in that folder. Press Allow on the Mac, and macOS asks you. {after}"
            ),
        ),
    }
}

impl Host {
    pub fn with_access(mut self, access: Access) -> Host {
        self.access = access;
        self
    }

    /// Whether the host may open a folder now; otherwise what to tell who asks for a file in it.
    pub(crate) fn folder_refused(&self, folder: &str) -> Option<String> {
        let (place, standing) = self.access.blocks(folder)?;
        let (question, _) = question(&place, standing, self.access.guarded);
        Some(format!("{question}. Allow it in hoomate on the laptop."))
    }

    /// The same for something the person does to a file in it.
    pub(super) fn may_open(&self, folder: &str) -> Result<(), String> {
        self.folder_refused(folder).map_or(Ok(()), Err)
    }

    /// Keeps a turn back while its folder can't be opened. `None`: it was taken.
    pub(super) fn hold(&mut self, brief: TaskBrief) -> Option<TaskBrief> {
        let Some((place, standing)) = self.access.blocks(&brief.folder) else {
            return Some(brief);
        };
        self.wait_for(&place, standing, brief);
        None
    }

    fn wait_for(&mut self, place: &str, standing: Standing, brief: TaskBrief) {
        let key = brief.task_id.clone();
        let held = self.access.held.entry(place.to_string()).or_default();
        match held.iter_mut().find(|b| b.task_id == key) {
            // Words that came while it waits.
            Some(b) if b.prompt != brief.prompt => {
                b.prompt.push_str("\n\n");
                b.prompt.push_str(&brief.prompt);
            }
            Some(_) => {}
            None => held.push(brief),
        }
        let (question, detail) = question(place, standing, self.access.guarded);
        let ask = Ask {
            id: need_id(place),
            kind: AskKind::Approval,
            question,
            detail,
            options: Vec::new(),
        };
        if let Some(channel) = channel_of(&key) {
            self.answered_all(&key);
            if let Some(c) = self.store.ws.channel(channel).cloned()
                && c.ask.as_ref() != Some(&ask)
            {
                self.channel_waits(&c, ask);
            }
        } else if let Some(t) = self.task(&key)
            && t.ask.as_ref() != Some(&ask)
        {
            self.waits(t, ask);
        }
        self.show_folders();
    }

    /// Words for work that waits: they go with it.
    pub(super) fn add_to_held(&mut self, place: &str, key: &str, words: &str) {
        let held = self.access.held.get_mut(place);
        if let Some(b) = held.and_then(|h| h.iter_mut().find(|b| b.task_id == key)) {
            b.prompt.push_str("\n\n");
            b.prompt.push_str(words);
        }
    }

    /// The person pressed Allow, or changed something and wants it looked at: tries the place. On
    /// macOS this may show the system's question, so nothing but their press leads here for a place
    /// that was never allowed.
    pub(super) fn try_place(&mut self, place: &str) {
        let folder = self
            .folders()
            .into_iter()
            .find(|f| self.access.place_of(f).as_deref() == Some(place) || f == place)
            .unwrap_or_else(|| place.to_string());
        self.engine(EngineCmd::TryFolder {
            folder,
            place: place.into(),
        });
    }

    /// What came of it.
    pub fn place_tried(&mut self, place: &str, allowed: bool) {
        self.access.note(place, allowed);
        if allowed {
            for brief in self.access.held.remove(place).unwrap_or_default() {
                self.release(brief);
            }
            self.pump();
        } else {
            // The same work now waits for something else: System Settings.
            for brief in self.access.held.get(place).cloned().unwrap_or_default() {
                self.wait_for(place, Standing::Refused, brief);
            }
        }
        self.show_folders();
    }

    /// The host started again while a task waited for its folder.
    pub(super) fn keep_waiting(&mut self, t: &Task) {
        let mut brief = self.first_brief(t);
        if brief.resume.is_some() {
            brief.prompt = BACK.into();
        }
        if let Some(brief) = self.hold(brief) {
            self.release(brief);
        }
    }

    /// Work that waited for a folder goes on.
    fn release(&mut self, brief: TaskBrief) {
        if let Some(channel) = channel_of(&brief.task_id) {
            let place = Place::Channel(channel.to_string());
            self.change_channel(channel, |c| c.ask = None);
            self.settle(&place, None, "It opens now.");
            self.engine(EngineCmd::Turn(brief));
            return;
        }
        let Some(mut t) = self.task(&brief.task_id) else {
            return;
        };
        // Stopped or put away meanwhile: the work is not wanted now.
        if t.closed || t.state != TaskState::NeedsYou {
            return;
        }
        t.ask = None;
        t.state = TaskState::Working;
        self.settle_task_item(&t, "It opens now.");
        let resume = t.session.as_ref().map(|s| s.thread.clone());
        self.put(t);
        self.worker_turn(TaskBrief {
            resume: resume.filter(|r| !r.is_empty()),
            ..brief
        });
    }

    /// hoocode can't open the folder a turn works in: it was refused, or taken away meanwhile. `ran`:
    /// the turn was at work.
    pub(super) fn no_access(&mut self, key: &str, folder: &str, ran: bool) {
        let place = self
            .access
            .place_of(folder)
            .unwrap_or_else(|| folder.to_string());
        self.access.note(&place, false);
        let Some(mut brief) = self.turns_sent.get(key).cloned() else {
            return;
        };
        if ran {
            brief.prompt = BACK.into();
            brief.instead = false;
        }
        self.wait_for(&place, Standing::Refused, brief);
    }

    /// Looks again at the places that refuse, while something needs them: the person may have
    /// allowed one in System Settings. A refused place answers without a question.
    pub(super) fn look_at_places(&mut self) {
        let refused: Vec<String> = self
            .access
            .held
            .keys()
            .filter(|p| self.access.standing(p) == Standing::Refused)
            .cloned()
            .collect();
        for place in refused {
            self.try_place(&place);
        }
        // Work that was stopped waits no more.
        let ws = &self.store.ws;
        for held in self.access.held.values_mut() {
            held.retain(|b| match channel_of(&b.task_id) {
                Some(c) => ws.channel(c).is_some_and(|c| c.ask.is_some()),
                None => ws
                    .task(&b.task_id)
                    .is_some_and(|t: &Task| t.state == TaskState::NeedsYou && !t.closed),
            });
        }
        self.access.held.retain(|_, held| !held.is_empty());
        self.show_folders();
    }

    /// Every folder an agent works in.
    fn folders(&self) -> Vec<String> {
        let ws = &self.store.ws;
        let channels = ws
            .channels
            .iter()
            .filter(|c| ws.is_live(&c.id))
            .map(|c| c.folder.clone());
        let tasks = ws
            .tasks()
            .iter()
            .filter(|t| !t.is_finished() && !t.folder.is_empty())
            .map(|t| t.folder.clone());
        channels.chain(tasks).collect()
    }

    /// Tells the apps which places are needed and how each stands.
    pub(super) fn show_folders(&mut self) {
        let mut needs: Vec<FolderNeed> = Vec::new();
        for folder in self.folders() {
            let place = match self.access.place_of(&folder) {
                Some(p) => p,
                None if self.access.tried.contains_key(&folder) => folder,
                None => continue,
            };
            if needs.iter().any(|n| n.place == place) {
                continue;
            }
            needs.push(FolderNeed {
                standing: self.access.standing(&place),
                waits: self.access.held.contains_key(&place),
                place,
            });
        }
        let Some(w) = self.store.ws.workstation.clone() else {
            return;
        };
        if w.folders != needs || w.mac != self.access.guarded {
            let workstation = Workstation {
                folders: needs,
                mac: self.access.guarded,
                ..w
            };
            self.store.commit(Change::Workstation { workstation });
        }
    }
}

/// Whether a folder opens. On macOS it can wait there for the person's answer: never call it on the
/// host's own thread.
pub fn opens(folder: &str) -> bool {
    match std::fs::read_dir(folder) {
        Ok(_) => true,
        // Only a refusal counts: a folder that is gone is something else.
        Err(e) => e.kind() != std::io::ErrorKind::PermissionDenied,
    }
}

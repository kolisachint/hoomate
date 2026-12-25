//! Settings: what the apps change from their Settings window.
//!
//! The host's settings (agents, approvals, phone alerts) live in `settings.json` and travel to
//! every client as [`Change::Settings`]. Groups and channels are edited here too: rename, emoji,
//! move, archive and restore, and a channel's own folder, model, effort and approvals. A
//! channel's standing instructions are its folder's `AGENTS.md`, which hoocode reads itself; the
//! apps read and write that file through the host.

use std::io;
use std::path::{Path, PathBuf};

use hoomate_engine::channel_key;
use hoomate_protocol::{
    Change, Channel, ClientMessage, Group, HostMessage, ModelChoice, PhoneAlerts, Settings,
    TaskState, Workstation,
};

use crate::config::{Ntfy, write_atomic};
use crate::coordinator::{EngineCmd, Host};

/// The file a channel's standing instructions are in.
pub const INSTRUCTIONS: &str = "AGENTS.md";

/// The largest AGENTS.md the apps edit.
const MAX_INSTRUCTIONS: usize = 256 * 1024;

fn refused(reason: impl Into<String>) -> Option<HostMessage> {
    Some(HostMessage::Refused {
        reason: reason.into(),
    })
}

/// Reads settings.json; `None` when there is none yet.
pub fn read_settings(path: &Path) -> io::Result<Option<Settings>> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<Settings>(&bytes)
            .map(|s| Some(s.clamped()))
            .map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{} is not valid: {e}", path.display()),
                )
            }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn write_settings(path: &Path, s: &Settings) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(s).map_err(io::Error::other)?;
    write_atomic(path, text.as_bytes())
}

impl Host {
    /// Keeps Settings in `path` (settings.json). `legacy` is config.json's old `ntfy`, copied
    /// into Settings when they name no ntfy server yet.
    pub fn with_settings_file(mut self, path: PathBuf, legacy: Option<Ntfy>) -> Host {
        self.settings_file = Some(path);
        self.legacy_ntfy = legacy;
        self
    }

    /// At boot: reads settings.json (writing it the first time) and tells the engine.
    pub(crate) fn load_settings(&mut self) {
        // Without a file (tests) the engine keeps its own default of 30 minutes.
        let Some(path) = self.settings_file.clone() else {
            return;
        };
        let mut s = match read_settings(&path) {
            Ok(Some(s)) => s,
            Ok(None) => self.store.ws.settings.clone(),
            Err(e) => {
                crate::server::log(&format!("{e}; using the default settings"));
                Settings::default()
            }
        };
        if !s.alerts.is_on()
            && let Some(n) = self.legacy_ntfy.take()
        {
            s.alerts = PhoneAlerts {
                ntfy_server: n.server,
                ntfy_topic: n.topic,
                ..s.alerts
            };
        }
        if let Err(e) = write_settings(&path, &s) {
            crate::server::log(&format!("could not save {}: {e}", path.display()));
        }
        if s != self.store.ws.settings {
            self.store.commit(Change::Settings { settings: s });
        }
        self.engine_settings();
    }

    /// Puts Settings to work: the run limit and asking first (the channel agent's), and how long
    /// a session may sit idle (the engine's). A higher limit starts waiting tasks at once.
    fn engine_settings(&mut self) {
        let agents = &self.store.ws.settings.agents;
        self.settings.max_running = agents.max_running.max(1) as usize;
        self.settings.start_tasks_without_asking = agents.start_without_asking;
        self.pump();
        let idle = match self.store.ws.settings.agents.idle_minutes {
            0 => std::time::Duration::MAX, // never
            m => std::time::Duration::from_secs(u64::from(m) * 60),
        };
        self.engine(EngineCmd::IdleAfter(idle));
    }

    /// Asks hoocode for its models (in the home channel's folder); they come back through
    /// [`Host::set_models`].
    pub fn list_models(&mut self) {
        if let Some(home) = self.store.ws.home() {
            self.engine(EngineCmd::ListModels {
                folder: home.folder.clone(),
            });
        }
    }

    pub fn set_models(&mut self, models: Vec<ModelChoice>) {
        if !models.is_empty() && models != self.store.ws.models {
            self.store.commit(Change::Models { models });
        }
    }

    /// The hoocode version the engine saw, for the workstation card.
    pub fn set_hoocode_version(&mut self, version: &str) {
        let Some(w) = &self.store.ws.workstation else {
            return;
        };
        if version.is_empty() || w.hoocode_version == version {
            return;
        }
        let workstation = Workstation {
            hoocode_version: version.to_string(),
            ..w.clone()
        };
        self.store.commit(Change::Workstation { workstation });
    }

    /// Why hoocode can't start on this laptop; `None` once it does.
    pub fn set_hoocode_trouble(&mut self, why: Option<String>) {
        let why = why.unwrap_or_default();
        let Some(w) = self.store.ws.workstation.clone() else {
            return;
        };
        if w.hoocode_trouble != why {
            let workstation = Workstation {
                hoocode_trouble: why,
                ..w
            };
            self.store.commit(Change::Workstation { workstation });
        }
    }

    /// The Settings requests (see [`ClientMessage`]).
    pub(crate) fn settings_message(&mut self, m: ClientMessage) -> Option<HostMessage> {
        match m {
            ClientMessage::SetSettings { settings } => self.set_settings(settings),
            ClientMessage::AddGroup { name, emoji } => self.add_group(&name, &emoji),
            ClientMessage::EditGroup { group } => self.edit_group(group),
            ClientMessage::EditChannel { channel } => self.edit_channel(*channel),
            ClientMessage::ReadInstructions { channel_id } => self.read_instructions(&channel_id),
            ClientMessage::WriteInstructions { channel_id, text } => {
                self.write_instructions(&channel_id, &text)
            }
            _ => None,
        }
    }

    fn set_settings(&mut self, s: Settings) -> Option<HostMessage> {
        let s = s.clamped();
        if s == self.store.ws.settings {
            return None;
        }
        if let Some(path) = &self.settings_file
            && let Err(e) = write_settings(path, &s)
        {
            return refused(format!("Could not save the settings: {e}"));
        }
        self.store.commit(Change::Settings { settings: s });
        self.engine_settings();
        None
    }

    fn add_group(&mut self, name: &str, emoji: &str) -> Option<HostMessage> {
        let name = name.trim();
        if name.is_empty() {
            return refused("A group needs a name.");
        }
        if self
            .store
            .ws
            .groups
            .iter()
            .any(|g| g.name.eq_ignore_ascii_case(name))
        {
            return refused(format!("There is a group called {name} already."));
        }
        let id = self.store.id("g");
        self.store.commit(Change::Group {
            group: Group {
                id,
                name: name.into(),
                emoji: emoji.trim().into(),
                ..Group::default()
            },
        });
        None
    }

    fn edit_group(&mut self, edit: Group) -> Option<HostMessage> {
        let Some(mut g) = self.store.ws.group(&edit.id).cloned() else {
            return refused("That group is gone.");
        };
        let name = edit.name.trim();
        if name.is_empty() {
            return refused("A group needs a name.");
        }
        if self
            .store
            .ws
            .groups
            .iter()
            .any(|o| o.id != g.id && o.name.eq_ignore_ascii_case(name))
        {
            return refused(format!("There is a group called {name} already."));
        }
        if edit.archived && !g.archived && self.store.ws.channels_in(&g.id).next().is_some() {
            return refused(format!(
                "{} still has channels. Archive them or move them to another group first.",
                g.name
            ));
        }
        g.name = name.into();
        g.emoji = edit.emoji.trim().to_string();
        g.archived = edit.archived;
        if Some(&g) != self.store.ws.group(&g.id) {
            self.store.commit(Change::Group { group: g });
        }
        None
    }

    fn edit_channel(&mut self, edit: Channel) -> Option<HostMessage> {
        let Some(old) = self.store.ws.channel(&edit.id).cloned() else {
            return refused("That channel is gone.");
        };
        let mut c = old.clone();
        let name = edit.name.trim();
        if name.is_empty() {
            return refused("A channel needs a name.");
        }
        c.name = name.into();
        c.emoji = edit.emoji.trim().to_string();
        c.description = edit.description.trim().to_string();
        c.model = edit.model.filter(|m| !m.trim().is_empty());
        c.effort = edit.effort.filter(|e| !e.trim().is_empty());
        c.approvals = edit.approvals;
        if !old.home && !old.chat {
            let Some(g) = self.store.ws.group(&edit.group_id) else {
                return refused("Pick a group to move the channel to.");
            };
            if g.archived {
                return refused(format!("{} is archived. Restore it first.", g.name));
            }
            c.group_id = edit.group_id.clone();
            if self.store.ws.channels.iter().any(|o| {
                o.id != c.id
                    && !o.home
                    && !o.chat
                    && o.deleted_at.is_none()
                    && o.group_id == c.group_id
                    && o.name.eq_ignore_ascii_case(name)
            }) {
                return refused(format!("{} has a channel called {name} already.", g.name));
            }
        }
        if edit.archived && !old.archived {
            if old.home {
                return refused("General can't be archived.");
            }
            if let Some(t) = self
                .store
                .ws
                .tasks_in(&old.id)
                .find(|t| t.state == TaskState::Working)
            {
                return refused(format!(
                    "{} is still working in {}. Stop it first, then archive the channel.",
                    t.title, old.name
                ));
            }
        }
        c.archived = edit.archived && !old.home;
        if old.archived && !c.archived {
            // A chat brought back starts its month again.
            c.used_at = self.now();
        }
        let folder = edit.folder.trim();
        if !folder.is_empty() && folder != old.folder {
            let path = crate::config::expand_home(folder);
            if let Err(e) = std::fs::create_dir_all(&path) {
                return refused(format!("Could not use {}: {e}", path.display()));
            }
            c.folder = path.to_string_lossy().into_owned();
        }
        if c.folder != old.folder {
            self.keep_in_folder(&old.id);
        }
        // A new folder, or an archive, ends the channel's own session: the next ask starts one
        // in the right folder. Tasks keep theirs, and a reply reopens them.
        let session_ended = c.folder != old.folder || (c.archived && !old.archived);
        if session_ended {
            self.engine(EngineCmd::Forget {
                task_id: channel_key(&c.id),
            });
            c.session = None;
        }
        if c.archived && !old.archived {
            let tasks: Vec<String> = self
                .store
                .ws
                .tasks_in(&c.id)
                .filter(|t| t.session.is_some())
                .map(|t| t.id.clone())
                .collect();
            for task_id in tasks {
                self.engine(EngineCmd::Forget { task_id });
            }
        }
        let channel_id = c.id.clone();
        if c != old {
            self.store.commit(Change::Channel { channel: c });
        }
        // After the commit above (which carries the old ask): the ended session's ask
        // can no longer be answered, so drop it and settle its item.
        if session_ended {
            self.drop_channel_ask(&channel_id, "The session was closed.");
        }
        None
    }

    fn instructions_path(&self, channel_id: &str) -> Option<PathBuf> {
        self.store
            .ws
            .channel(channel_id)
            .map(|c| Path::new(&c.folder).join(INSTRUCTIONS))
    }

    fn read_instructions(&self, channel_id: &str) -> Option<HostMessage> {
        let Some(path) = self.instructions_path(channel_id) else {
            return refused("That channel is gone.");
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return refused(format!("Could not read {}: {e}", path.display())),
        };
        Some(HostMessage::Instructions {
            channel_id: channel_id.into(),
            path: path.to_string_lossy().into_owned(),
            text,
        })
    }

    fn write_instructions(&mut self, channel_id: &str, text: &str) -> Option<HostMessage> {
        let Some(path) = self.instructions_path(channel_id) else {
            return refused("That channel is gone.");
        };
        if text.len() > MAX_INSTRUCTIONS {
            return refused("Those instructions are too long to save here.");
        }
        let result = if text.trim().is_empty() {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            let mut text = text.to_string();
            if !text.ends_with('\n') {
                text.push('\n');
            }
            path.parent()
                .map(std::fs::create_dir_all)
                .unwrap_or(Ok(()))
                .and_then(|()| write_atomic(&path, text.as_bytes()))
        };
        match result {
            Ok(()) => self.read_instructions(channel_id),
            Err(e) => refused(format!("Could not save {}: {e}", path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use hoomate_protocol::{AskWhen, Task};

    use super::*;
    use crate::alert::Silent;
    use crate::store::Store;

    fn host(dir: &Path) -> (Host, mpsc::Receiver<EngineCmd>) {
        let (tx, rx) = mpsc::channel();
        let mut h = Host::new(Store::in_memory(), tx, Box::new(Silent), Box::new(|| 1))
            .with_dirs(dir.join("channels"), dir.join("tasks"))
            .with_settings_file(
                dir.join("settings.json"),
                Some(Ntfy {
                    server: "https://ntfy.sh".into(),
                    topic: "old-topic".into(),
                }),
            );
        h.boot("laptop");
        (h, rx)
    }

    fn temp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("hoomate-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn reason(m: Option<HostMessage>) -> String {
        match m {
            Some(HostMessage::Refused { reason }) => reason,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn settings_are_written_kept_and_sent_to_the_engine() {
        let dir = temp("save");
        let (mut h, rx) = host(&dir);
        // The old ntfy line moved into Settings.
        assert_eq!(h.store.ws.settings.alerts.ntfy_topic, "old-topic");
        assert!(matches!(rx.try_recv(), Ok(EngineCmd::IdleAfter(d)) if d.as_secs() == 30 * 60));

        let mut s = h.store.ws.settings.clone();
        s.agents.max_running = 99;
        s.agents.idle_minutes = 10;
        s.approvals.ask = AskWhen::Always;
        s.agents.start_without_asking = false;
        assert_eq!(h.client(ClientMessage::SetSettings { settings: s }), None);
        assert_eq!(h.store.ws.settings.agents.max_running, 16, "kept in range");
        // The run limit and asking first reach the channel agent's side.
        assert_eq!(h.settings.max_running, 16);
        assert!(!h.settings.start_tasks_without_asking);
        assert!(matches!(rx.try_recv(), Ok(EngineCmd::IdleAfter(d)) if d.as_secs() == 600));
        let saved = read_settings(&dir.join("settings.json")).unwrap().unwrap();
        assert_eq!(saved, h.store.ws.settings);

        // A new host reads them back.
        let (h2, _rx) = host(&dir);
        assert_eq!(h2.store.ws.settings.approvals.ask, AskWhen::Always);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn groups_and_channels_are_edited() {
        let dir = temp("edit");
        let (mut h, rx) = host(&dir);
        h.client(ClientMessage::AddChannel {
            group: "Personal".into(),
            name: "Garden".into(),
            folder: None,
            emoji: String::new(),
            description: String::new(),
            group_emoji: String::new(),
            group_id: None,
        });
        assert_eq!(
            h.client(ClientMessage::AddGroup {
                name: "Work".into(),
                emoji: "💼".into(),
            }),
            None
        );
        assert!(
            reason(h.client(ClientMessage::AddGroup {
                name: "work".into(),
                emoji: String::new(),
            }))
            .contains("already")
        );
        let work = h
            .store
            .ws
            .groups
            .iter()
            .find(|g| g.name == "Work")
            .unwrap()
            .clone();
        assert_eq!(work.emoji, "💼");
        let mut garden = h
            .store
            .ws
            .channels
            .iter()
            .find(|c| c.name == "Garden")
            .unwrap()
            .clone();
        let personal = garden.group_id.clone();

        garden.name = "Garden plan".into();
        garden.emoji = "🌱".into();
        garden.group_id = work.id.clone();
        garden.model = Some("m-1".into());
        garden.home = true; // ignored: Home is the host's to say
        assert_eq!(
            h.client(ClientMessage::EditChannel {
                channel: Box::new(garden.clone())
            }),
            None
        );
        let now = h.store.ws.channel(&garden.id).unwrap().clone();
        assert_eq!(
            (now.name.as_str(), now.emoji.as_str()),
            ("Garden plan", "🌱")
        );
        assert_eq!(now.group_id, work.id);
        assert!(!now.home);
        assert_eq!(
            h.store.ws.settings.for_channel(&now).model.as_deref(),
            Some("m-1")
        );

        // Personal is empty now and can be archived; Work cannot while Garden plan is in it.
        let mut g = h.store.ws.group(&personal).unwrap().clone();
        g.archived = true;
        g.emoji = "🏡".into();
        assert_eq!(h.client(ClientMessage::EditGroup { group: g }), None);
        assert!(h.store.ws.group(&personal).unwrap().archived);
        let mut w = work.clone();
        w.archived = true;
        assert!(
            reason(h.client(ClientMessage::EditGroup { group: w })).contains("still has channels")
        );

        // A channel can't move into an archived group.
        let mut back = now.clone();
        back.group_id = personal.clone();
        assert!(
            reason(h.client(ClientMessage::EditChannel {
                channel: Box::new(back)
            }))
            .contains("archived")
        );

        // Archiving waits while a task works, then forgets the sessions.
        h.store.commit(Change::Task {
            task: Task {
                work: None,
                took: None,
                id: "t9".into(),
                channel_id: now.id.clone(),
                title: "Plant".into(),
                named_by_you: false,
                past_plans: Vec::new(),
                seen: false,
                after: vec![],
                schedule_id: None,
                state: TaskState::Working,
                summary: String::new(),
                ask: None,
                steps: Vec::new(),
                session: Some(hoomate_protocol::SessionRef {
                    id: "s".into(),
                    cwd: now.folder.clone(),
                    thread: "th".into(),
                }),
                created_at: 1,
                updated_at: 1,
                closed: false,
                queued: false,
                failure: None,
                started_by: None,
                folder: String::new(),
            },
        });
        let mut arch = now.clone();
        arch.archived = true;
        assert!(
            reason(h.client(ClientMessage::EditChannel {
                channel: Box::new(arch.clone())
            }))
            .contains("Stop it first")
        );
        let mut t = h.store.ws.task("t9").unwrap().clone();
        t.state = TaskState::Stopped;
        h.store.commit(Change::Task { task: t });
        while rx.try_recv().is_ok() {}
        assert_eq!(
            h.client(ClientMessage::EditChannel {
                channel: Box::new(arch)
            }),
            None
        );
        assert!(h.store.ws.channel(&now.id).unwrap().archived);
        let forgot: Vec<_> = rx.try_iter().collect();
        assert!(forgot.contains(&EngineCmd::Forget {
            task_id: "t9".into()
        }));
        assert!(forgot.contains(&EngineCmd::Forget {
            task_id: channel_key(&now.id)
        }));

        // Home stays.
        let mut home = h.store.ws.home().unwrap().clone();
        home.archived = true;
        assert!(
            reason(h.client(ClientMessage::EditChannel {
                channel: Box::new(home)
            }))
            .contains("General")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn instructions_are_the_folders_agents_md() {
        let dir = temp("agents");
        let (mut h, _rx) = host(&dir);
        let home = h.store.ws.home().unwrap().clone();
        let read = h.client(ClientMessage::ReadInstructions {
            channel_id: home.id.clone(),
        });
        assert!(matches!(&read, Some(HostMessage::Instructions { text, .. }) if text.is_empty()));
        let wrote = h.client(ClientMessage::WriteInstructions {
            channel_id: home.id.clone(),
            text: "Answer in short sentences.".into(),
        });
        let Some(HostMessage::Instructions { path, text, .. }) = wrote else {
            panic!("expected the saved text back")
        };
        assert!(path.ends_with("AGENTS.md"));
        assert_eq!(text, "Answer in short sentences.\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        h.client(ClientMessage::WriteInstructions {
            channel_id: home.id.clone(),
            text: "  ".into(),
        });
        assert!(
            !Path::new(&path).exists(),
            "empty instructions remove the file"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

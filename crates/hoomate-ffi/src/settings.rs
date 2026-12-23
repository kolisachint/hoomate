//! Settings for the iPhone: the host's settings (Agents, Approvals, phone alerts), the
//! channel and group edits under Settings › Channels, and a channel's AGENTS.md.

use hoomate_core::choices;
use hoomate_protocol::{
    self as model, AskWhen, ClientMessage, FileAccess, PostToChannel, QuietHours, Settings, clock,
    parse_clock,
};

use crate::{HoomateClient, HoomateError};

/// 🛡️ When a task wants to run a command or change files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AskChoice {
    Always,
    Once,
    Risky,
    Never,
}

/// 🛡️ What hoocode's file tools may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FilesChoice {
    ReadOnly,
    ChannelFolder,
    Full,
}

/// The host's settings, as the iPhone pages edit them. Send it back whole with
/// `set_host_settings`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HostSettings {
    // 🤖 Agents
    pub start_without_asking: bool,
    /// Show every step (activity, in-between words, code), not only final answers.
    pub post_every_step: bool,
    /// `None`: hoocode's default.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub max_running: u32,
    /// 0: never.
    pub idle_minutes: u32,
    /// An index into `keep_chats_labels()`.
    pub keep_chats: u32,
    /// An index into `missed_labels()`.
    pub missed: u32,
    // 🛡️ Approvals
    pub ask: AskChoice,
    /// On or off for each line of `always_ask_labels()`, in that order.
    pub always_ask: Vec<bool>,
    pub files: FilesChoice,
    // 🔔 Phone alerts, sent by the host through ntfy
    pub ntfy_server: String,
    pub ntfy_topic: String,
    /// `HH:MM`, both or neither.
    pub quiet_from: Option<String>,
    pub quiet_to: Option<String>,
}

/// One line in a picker: the value to store and the words to show.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

/// One idle time: minutes (0: never) and its words.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IdleChoice {
    pub minutes: u32,
    pub label: String,
}

/// A channel as Settings › Channels edits it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChannelEdit {
    pub id: String,
    pub name: String,
    /// Empty: none picked (the lists show 📁).
    pub emoji: String,
    /// One line under the channel's name, in plain words; may be empty.
    pub description: String,
    pub group_id: String,
    pub folder: String,
    /// The channel's own model and effort; `None`: the host's.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub archived: bool,
}

/// A group as Settings › Channels edits it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GroupEdit {
    pub id: String,
    pub name: String,
    pub emoji: String,
    pub archived: bool,
}

/// The "Always ask before" lines, in the order `HostSettings.always_ask` keeps them.
#[uniffi::export]
pub fn always_ask_labels() -> Vec<String> {
    model::AlwaysAsk::default()
        .items()
        .iter()
        .map(|(w, _)| sentence(w))
        .collect()
}

/// The host's version and the hoocode it runs. Empty: not known yet.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HostVersions {
    pub host: String,
    pub hoocode: String,
}

/// One Settings page the phone shows.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SettingsPage {
    pub id: String,
    pub emoji: String,
    pub name: String,
}

/// The Settings pages the phone shows, in order (the Mac also has General and Keyboard).
#[uniffi::export]
pub fn phone_settings_pages() -> Vec<SettingsPage> {
    choices::SECTIONS
        .iter()
        .filter(|s| s.3 == choices::Shows::Both)
        .map(|(id, emoji, name, _)| SettingsPage {
            id: id.to_string(),
            emoji: emoji.to_string(),
            name: name.to_string(),
        })
        .collect()
}

/// One approvals choice: its words and the line that explains it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AskOptionChoice {
    pub choice: AskChoice,
    pub label: String,
    pub help: String,
}

/// One file access choice and its words.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FilesOptionChoice {
    pub choice: FilesChoice,
    pub label: String,
}

/// "When a task wants to run a command or change files", in order.
#[uniffi::export]
pub fn ask_choices() -> Vec<AskOptionChoice> {
    choices::ASK
        .iter()
        .map(|(a, label)| AskOptionChoice {
            choice: ask_choice(*a),
            label: label.to_string(),
            help: choices::ask_help(*a).to_string(),
        })
        .collect()
}

/// "File access", in order.
#[uniffi::export]
pub fn files_choices() -> Vec<FilesOptionChoice> {
    choices::FILES
        .iter()
        .map(|(f, label)| FilesOptionChoice {
            choice: files_choice(*f),
            label: label.to_string(),
        })
        .collect()
}

fn ask_choice(a: AskWhen) -> AskChoice {
    match a {
        AskWhen::Always => AskChoice::Always,
        AskWhen::Once => AskChoice::Once,
        AskWhen::Risky => AskChoice::Risky,
        AskWhen::Never => AskChoice::Never,
    }
}

fn files_choice(f: FileAccess) -> FilesChoice {
    match f {
        FileAccess::ReadOnly => FilesChoice::ReadOnly,
        FileAccess::ChannelFolder => FilesChoice::ChannelFolder,
        FileAccess::Full => FilesChoice::Full,
    }
}

/// The "Close idle sessions after" choices.
#[uniffi::export]
pub fn idle_choices() -> Vec<IdleChoice> {
    choices::IDLE
        .iter()
        .map(|(minutes, label)| IdleChoice {
            minutes: *minutes,
            label: label.to_string(),
        })
        .collect()
}

/// "A chat archives itself after", in order.
#[uniffi::export]
pub fn keep_chats_labels() -> Vec<String> {
    choices::KEEP_CHATS
        .iter()
        .map(|(_, l)| l.to_string())
        .collect()
}

/// "When the laptop was asleep at a schedule's time", in order.
#[uniffi::export]
pub fn missed_labels() -> Vec<String> {
    choices::MISSED.iter().map(|(_, l)| l.to_string()).collect()
}

/// "On open, show", in order.
#[uniffi::export]
pub fn open_to_labels() -> Vec<String> {
    choices::OPEN_TO.iter().map(|l| l.to_string()).collect()
}

#[uniffi::export]
impl HoomateClient {
    /// The host's settings, as the host last sent them.
    pub fn host_settings(&self) -> HostSettings {
        self.client.with_workspace(|ws| from_settings(&ws.settings))
    }

    /// Saves the host's settings. The host keeps every number in range.
    pub fn set_host_settings(&self, settings: HostSettings) -> Result<(), HoomateError> {
        let base = self.client.with_workspace(|ws| ws.settings.clone());
        let settings = to_settings(base, settings)?;
        self.send(ClientMessage::SetSettings { settings })
    }

    /// The models to pick from: "Host default" (value "") first, then what hoocode offers.
    pub fn model_choices(&self) -> Vec<Choice> {
        self.client.with_workspace(|ws| {
            let mut out = vec![Choice {
                value: String::new(),
                label: "Host default".into(),
            }];
            out.extend(ws.models.iter().map(|m| Choice {
                value: m.id.clone(),
                label: m.name.clone(),
            }));
            out
        })
    }

    /// The words for a model setting (`None`: "Host default").
    pub fn model_label(&self, model: Option<String>) -> String {
        self.client
            .with_workspace(|ws| choices::model_label(&ws.models, model.as_deref()))
    }

    /// The reasoning efforts the model takes.
    pub fn effort_choices(&self, model: Option<String>) -> Vec<Choice> {
        self.client.with_workspace(|ws| {
            choices::efforts_for(&ws.models, model.as_deref())
                .into_iter()
                .map(|e| Choice {
                    label: choices::effort_label(&e),
                    value: e,
                })
                .collect()
        })
    }

    /// Every group, archived ones included, in the host's order.
    pub fn group_edits(&self) -> Vec<GroupEdit> {
        self.client
            .with_workspace(|ws| ws.groups.iter().map(group_edit).collect())
    }

    /// One channel or chat, for its settings page.
    pub fn channel_edit(&self, channel_id: String) -> Option<ChannelEdit> {
        self.client
            .with_workspace(|ws| ws.channel(&channel_id).map(channel_edit))
    }

    /// The archived channels, to restore.
    pub fn archived_channels(&self) -> Vec<ChannelEdit> {
        self.client.with_workspace(|ws| {
            ws.channels
                .iter()
                .filter(|c| c.archived && !c.home && !c.chat && c.deleted_at.is_none())
                .map(channel_edit)
                .collect()
        })
    }

    /// Saves a channel's name, emoji, description, group, model and effort, or archives or
    /// restores it.
    /// The host refuses archiving while one of its tasks is working.
    pub fn edit_channel(&self, edit: ChannelEdit) -> Result<(), HoomateError> {
        let channel = self
            .client
            .with_workspace(|ws| ws.channel(&edit.id).cloned())
            .ok_or_else(|| HoomateError::Send {
                reason: "That channel is gone.".into(),
            })?;
        self.send(ClientMessage::EditChannel {
            channel: Box::new(apply_channel(channel, edit)),
        })
    }

    /// Renames a group, changes its emoji, or archives or restores it.
    pub fn edit_group(&self, edit: GroupEdit) -> Result<(), HoomateError> {
        let group = self
            .client
            .with_workspace(|ws| ws.group(&edit.id).cloned())
            .ok_or_else(|| HoomateError::Send {
                reason: "That group is gone.".into(),
            })?;
        self.send(ClientMessage::EditGroup {
            group: model::Group {
                name: edit.name.trim().to_string(),
                emoji: edit.emoji,
                archived: edit.archived,
                ..group
            },
        })
    }

    /// Asks the host for the channel's AGENTS.md; it comes back through `on_instructions`.
    pub fn read_instructions(&self, channel_id: String) -> Result<(), HoomateError> {
        self.send(ClientMessage::ReadInstructions { channel_id })
    }

    /// Writes the channel's AGENTS.md.
    pub fn write_instructions(&self, channel_id: String, text: String) -> Result<(), HoomateError> {
        self.send(ClientMessage::WriteInstructions { channel_id, text })
    }
}

fn index(at: Option<usize>) -> u32 {
    at.and_then(|i| u32::try_from(i).ok()).unwrap_or(0)
}

fn sentence(w: &str) -> String {
    // "git push" keeps its case; the rest start with a capital.
    if w.starts_with("git") {
        return w.to_string();
    }
    choices::effort_label(w)
}

fn group_edit(g: &model::Group) -> GroupEdit {
    GroupEdit {
        id: g.id.clone(),
        name: g.name.clone(),
        emoji: g.emoji.clone(),
        archived: g.archived,
    }
}

fn channel_edit(c: &model::Channel) -> ChannelEdit {
    ChannelEdit {
        id: c.id.clone(),
        name: c.name.clone(),
        emoji: c.emoji.clone(),
        description: c.description.clone(),
        group_id: c.group_id.clone(),
        folder: c.folder.clone(),
        model: c.model.clone(),
        effort: c.effort.clone(),
        archived: c.archived,
    }
}

fn apply_channel(c: model::Channel, e: ChannelEdit) -> model::Channel {
    let blank = |v: Option<String>| v.filter(|s| !s.trim().is_empty());
    model::Channel {
        name: e.name.trim().to_string(),
        emoji: e.emoji,
        description: e.description.trim().to_string(),
        group_id: e.group_id,
        model: blank(e.model),
        effort: blank(e.effort),
        archived: e.archived,
        ..c
    }
}

pub(crate) fn from_settings(s: &Settings) -> HostSettings {
    let a = &s.agents;
    let p = &s.approvals;
    HostSettings {
        start_without_asking: a.start_without_asking,
        post_every_step: a.post == PostToChannel::Everything,
        model: a.model.clone(),
        effort: a.effort.clone(),
        max_running: a.max_running,
        idle_minutes: a.idle_minutes,
        keep_chats: index(
            choices::KEEP_CHATS
                .iter()
                .position(|(k, _)| *k == a.keep_chats),
        ),
        missed: index(choices::MISSED.iter().position(|(m, _)| *m == a.missed)),
        ask: ask_choice(p.ask),
        always_ask: p.always_ask.items().iter().map(|(_, on)| *on).collect(),
        files: files_choice(p.files),
        ntfy_server: s.alerts.ntfy_server.clone(),
        ntfy_topic: s.alerts.ntfy_topic.clone(),
        quiet_from: s.alerts.quiet.map(|q| clock(q.from)),
        quiet_to: s.alerts.quiet.map(|q| clock(q.to)),
    }
}

/// `base` with the iPhone's values on top. Quiet hours need both times as `HH:MM`.
pub(crate) fn to_settings(mut base: Settings, h: HostSettings) -> Result<Settings, HoomateError> {
    let a = &mut base.agents;
    a.start_without_asking = h.start_without_asking;
    a.post = if h.post_every_step {
        PostToChannel::Everything
    } else {
        PostToChannel::ResultsAndAsks
    };
    a.model = h.model.filter(|m| !m.trim().is_empty());
    a.effort = h.effort.filter(|e| !e.trim().is_empty());
    a.max_running = h.max_running;
    a.idle_minutes = h.idle_minutes;
    if let Some((keep, _)) = choices::KEEP_CHATS.get(h.keep_chats as usize) {
        a.keep_chats = *keep;
    }
    if let Some((missed, _)) = choices::MISSED.get(h.missed as usize) {
        a.missed = *missed;
    }
    let p = &mut base.approvals;
    p.ask = match h.ask {
        AskChoice::Always => AskWhen::Always,
        AskChoice::Once => AskWhen::Once,
        AskChoice::Risky => AskWhen::Risky,
        AskChoice::Never => AskWhen::Never,
    };
    for (i, on) in h.always_ask.iter().enumerate() {
        p.always_ask.set(i, *on);
    }
    p.files = match h.files {
        FilesChoice::ReadOnly => FileAccess::ReadOnly,
        FilesChoice::ChannelFolder => FileAccess::ChannelFolder,
        FilesChoice::Full => FileAccess::Full,
    };
    base.alerts.ntfy_server = h.ntfy_server.trim().to_string();
    base.alerts.ntfy_topic = h.ntfy_topic.trim().to_string();
    base.alerts.quiet = match (h.quiet_from.as_deref(), h.quiet_to.as_deref()) {
        (None, None) => None,
        (Some(from), Some(to)) => match (parse_clock(from), parse_clock(to)) {
            (Some(from), Some(to)) => Some(QuietHours { from, to }),
            _ => {
                return Err(HoomateError::Send {
                    reason: "Write quiet hours as HH:MM, such as 22:00.".into(),
                });
            }
        },
        _ => {
            return Err(HoomateError::Send {
                reason: "Quiet hours need a start and an end.".into(),
            });
        }
    };
    Ok(base.clamped())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_go_there_and_back() {
        let mut s = Settings::default();
        s.alerts.quiet = Some(QuietHours::default());
        s.approvals.always_ask.set(2, false);
        let h = from_settings(&s);
        assert_eq!(h.quiet_from.as_deref(), Some("22:00"));
        assert_eq!(h.always_ask, [true, true, false, true, true]);
        assert_eq!(to_settings(Settings::default(), h).unwrap(), s);
    }

    #[test]
    fn quiet_hours_need_both_times() {
        let mut h = from_settings(&Settings::default());
        h.quiet_from = Some("22:00".into());
        assert!(to_settings(Settings::default(), h.clone()).is_err());
        h.quiet_to = Some("7:5x".into());
        assert!(to_settings(Settings::default(), h.clone()).is_err());
        h.quiet_to = Some("7:00".into());
        let s = to_settings(Settings::default(), h).unwrap();
        assert_eq!(s.alerts.quiet, Some(QuietHours::default()));
    }

    #[test]
    fn numbers_are_clamped_and_blank_models_are_the_default() {
        let mut h = from_settings(&Settings::default());
        h.max_running = 0;
        h.model = Some(" ".into());
        let s = to_settings(Settings::default(), h).unwrap();
        assert_eq!(s.agents.max_running, 1);
        assert_eq!(s.agents.model, None);
    }

    #[test]
    fn a_channel_edit_keeps_what_it_does_not_name() {
        let c = model::Channel {
            id: "c".into(),
            name: "Old".into(),
            folder: "/w/c".into(),
            ..Default::default()
        };
        let mut e = channel_edit(&c);
        e.name = " New ".into();
        e.emoji = "🌱".into();
        e.description = " Bills and forms ".into();
        e.model = Some(String::new());
        let out = apply_channel(c, e);
        assert_eq!(out.name, "New");
        assert_eq!(out.emoji, "🌱");
        assert_eq!(out.description, "Bills and forms");
        assert_eq!(out.folder, "/w/c");
        assert_eq!(out.model, None);
    }

    #[test]
    fn the_always_ask_lines_read_as_sentences() {
        assert_eq!(always_ask_labels()[0], "git push");
        assert_eq!(always_ask_labels()[1], "Deleting files");
    }
}

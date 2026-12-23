//! The host's settings: what every device sees and changes in Settings. Device settings (theme,
//! notifications on this Mac) are not here; each app keeps its own.

use serde::{Deserialize, Serialize};

/// Everything under Settings that lives on the host.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub agents: AgentSettings,
    pub approvals: Approvals,
    pub alerts: PhoneAlerts,
}

/// 🤖 Agents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// The channel agent starts a task on its own and asks only when there are real options.
    pub start_without_asking: bool,
    /// What the channel agent posts to the channel's feed.
    pub post: PostToChannel,
    /// The model new sessions start with. `None`: hoocode's own default.
    pub model: Option<String>,
    /// The reasoning effort new sessions start with (`low`, `medium`, `high`, ...). `None`: the
    /// model's own default.
    pub effort: Option<String>,
    /// Tasks whose worker runs at once on this machine. Tasks that wait on you or are stopped
    /// do not count; the rest wait in line.
    pub max_running: u32,
    /// Idle sessions close after this many minutes; the next message reopens them.
    pub idle_minutes: u32,
    /// A chat archives itself this long after its last message. Channels never do.
    pub keep_chats: KeepChats,
    /// What a schedule does when the machine was asleep at its time.
    pub missed: Missed,
}

/// How long a chat stays in the list after its last message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepChats {
    Week,
    #[default]
    Month,
    ThreeMonths,
    Never,
}

impl KeepChats {
    /// The time in milliseconds; `None` for never.
    pub fn after(self) -> Option<i64> {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        match self {
            KeepChats::Week => Some(7 * DAY),
            KeepChats::Month => Some(30 * DAY),
            KeepChats::ThreeMonths => Some(90 * DAY),
            KeepChats::Never => None,
        }
    }
}

/// A schedule whose time passed while the machine was asleep or the host was off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Missed {
    /// It runs once, as soon as it can.
    #[default]
    Run,
    /// It waits for its next time.
    Skip,
}

impl Default for AgentSettings {
    fn default() -> Self {
        AgentSettings {
            start_without_asking: true,
            post: PostToChannel::ResultsAndAsks,
            model: None,
            effort: Some("medium".into()),
            max_running: 4,
            idle_minutes: 30,
            keep_chats: KeepChats::default(),
            missed: Missed::default(),
        }
    }
}

impl AgentSettings {
    /// The allowed range of [`AgentSettings::max_running`].
    pub const RUNNING: std::ops::RangeInclusive<u32> = 1..=16;
    /// The allowed range of [`AgentSettings::idle_minutes`], besides 0 (never).
    pub const IDLE: std::ops::RangeInclusive<u32> = 5..=24 * 60;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostToChannel {
    /// Results and questions only.
    #[default]
    ResultsAndAsks,
    /// Also each task's start and its steps.
    Everything,
}

/// 🛡️ Approvals: the host's default, and a channel's own when it does not inherit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Approvals {
    /// When a task wants to run a command or change files.
    pub ask: AskWhen,
    /// Steps the agent is told always to ask about first. hoocode does not enforce this list:
    /// it goes into each session's instructions.
    pub always_ask: AlwaysAsk,
    /// What the file tools may write.
    pub files: FileAccess,
}

impl Default for Approvals {
    fn default() -> Self {
        Approvals {
            ask: AskWhen::Risky,
            always_ask: AlwaysAsk::default(),
            files: FileAccess::ChannelFolder,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskWhen {
    /// Before every command and file change (hoocode `untrusted`).
    Always,
    /// Once per task: the first time a step would be asked about, then not again once the
    /// person approves one (hoocode `on-first-request`, 1.0.14 and newer). A change to
    /// hoocode's own project config still asks.
    Once,
    /// Only for risky steps (hoocode `on-request`).
    #[default]
    Risky,
    /// Never (hoocode `never`).
    Never,
}

impl AskWhen {
    /// hoocode's `approvalPolicy`.
    pub fn approval_policy(self) -> &'static str {
        match self {
            AskWhen::Always => "untrusted",
            AskWhen::Once => "on-first-request",
            AskWhen::Risky => "on-request",
            AskWhen::Never => "never",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileAccess {
    /// No file tool writes.
    ReadOnly,
    /// File tools write only in the channel's folder.
    #[default]
    ChannelFolder,
    /// No limit.
    Full,
}

impl FileAccess {
    /// hoocode's `sandbox`. It limits hoocode's file tools, not shell commands.
    pub fn sandbox(self) -> &'static str {
        match self {
            FileAccess::ReadOnly => "read-only",
            FileAccess::ChannelFolder => "workspace-write",
            FileAccess::Full => "danger-full-access",
        }
    }
}

/// Steps to always ask about first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlwaysAsk {
    pub git_push: bool,
    pub delete_files: bool,
    pub send_messages: bool,
    pub spend_money: bool,
    pub install_packages: bool,
}

impl Default for AlwaysAsk {
    fn default() -> Self {
        AlwaysAsk {
            git_push: true,
            delete_files: true,
            send_messages: true,
            spend_money: true,
            install_packages: true,
        }
    }
}

impl AlwaysAsk {
    /// Each step with its words, in the order Settings shows them.
    pub fn items(&self) -> [(&'static str, bool); 5] {
        [
            ("git push", self.git_push),
            ("deleting files", self.delete_files),
            ("sending messages", self.send_messages),
            ("spending money", self.spend_money),
            ("installing packages", self.install_packages),
        ]
    }

    /// Turns step `i` (as in [`AlwaysAsk::items`]) on or off.
    pub fn set(&mut self, i: usize, on: bool) {
        match i {
            0 => self.git_push = on,
            1 => self.delete_files = on,
            2 => self.send_messages = on,
            3 => self.spend_money = on,
            4 => self.install_packages = on,
            _ => {}
        }
    }

    /// The line added to a session's instructions, or `None` when the list is empty.
    pub fn instruction(&self) -> Option<String> {
        let on: Vec<&str> = self
            .items()
            .iter()
            .filter(|(_, on)| *on)
            .map(|(w, _)| *w)
            .collect();
        if on.is_empty() {
            return None;
        }
        Some(format!(
            "Always ask the person first, and wait for their yes, before any of these: {}. \
             Ask even when your tools would let you go ahead.",
            on.join(", ")
        ))
    }
}

/// Phone alerts through ntfy, sent by the host.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PhoneAlerts {
    /// For example `https://ntfy.sh`. Empty: no phone alerts.
    pub ntfy_server: String,
    /// Anyone who knows the topic can read the alerts: pick a long random one.
    pub ntfy_topic: String,
    /// No phone alerts between these times (the host's local time).
    pub quiet: Option<QuietHours>,
}

impl PhoneAlerts {
    pub fn is_on(&self) -> bool {
        !self.ntfy_server.trim().is_empty() && !self.ntfy_topic.trim().is_empty()
    }
}

/// A span of the day, in minutes after midnight. `from` after `to` runs over midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietHours {
    pub from: u16,
    pub to: u16,
}

impl Default for QuietHours {
    fn default() -> Self {
        QuietHours {
            from: 22 * 60,
            to: 7 * 60,
        }
    }
}

impl QuietHours {
    /// Whether `minute` (after midnight) falls in the span.
    pub fn contains(&self, minute: u16) -> bool {
        if self.from <= self.to {
            (self.from..self.to).contains(&minute)
        } else {
            minute >= self.from || minute < self.to
        }
    }
}

/// `HH:MM` for minutes after midnight.
pub fn clock(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60 % 24, minute % 60)
}

/// Minutes after midnight from `HH:MM` (or `H:MM`).
pub fn parse_clock(s: &str) -> Option<u16> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// A model hoocode offers, for the model menus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelChoice {
    pub id: String,
    /// What the menu shows.
    pub name: String,
    /// The reasoning efforts the model takes, lowest first.
    #[serde(default)]
    pub efforts: Vec<String>,
    #[serde(default)]
    pub default_effort: Option<String>,
}

/// What a session runs with: the host's settings, with the channel's own where it has them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Resolved {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub approvals: Approvals,
    /// Whether the person sees every step or only the final answer, so agents know whether to
    /// keep code and commands out of what they say.
    pub post: PostToChannel,
}

impl Settings {
    /// The settings a session in `channel` runs with.
    pub fn for_channel(&self, channel: &crate::Channel) -> Resolved {
        Resolved {
            model: channel.model.clone().or_else(|| self.agents.model.clone()),
            effort: channel
                .effort
                .clone()
                .or_else(|| self.agents.effort.clone()),
            approvals: channel
                .approvals
                .clone()
                .unwrap_or_else(|| self.approvals.clone()),
            post: self.agents.post,
        }
    }

    /// The same settings with every number in range.
    pub fn clamped(mut self) -> Settings {
        let a = &mut self.agents;
        a.max_running = a.max_running.clamp(
            *AgentSettings::RUNNING.start(),
            *AgentSettings::RUNNING.end(),
        );
        // 0 means never.
        if a.idle_minutes != 0 {
            a.idle_minutes = a
                .idle_minutes
                .clamp(*AgentSettings::IDLE.start(), *AgentSettings::IDLE.end());
        }
        for v in [&mut a.model, &mut a.effort] {
            if v.as_deref().is_some_and(|s| s.trim().is_empty()) {
                *v = None;
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_agreed_ones() {
        let s = Settings::default();
        assert!(s.agents.start_without_asking);
        assert_eq!(s.agents.max_running, 4);
        assert_eq!(s.agents.idle_minutes, 30);
        assert_eq!(s.agents.effort.as_deref(), Some("medium"));
        assert_eq!(s.approvals.ask.approval_policy(), "on-request");
        assert_eq!(s.approvals.files.sandbox(), "workspace-write");
        assert!(s.approvals.always_ask.items().iter().all(|(_, on)| *on));
        assert!(!s.alerts.is_on());
    }

    #[test]
    fn missing_fields_read_as_defaults() {
        let s: Settings = serde_json::from_str(r#"{"agents":{"max_running":2}}"#).unwrap();
        assert_eq!(s.agents.max_running, 2);
        assert_eq!(s.agents.idle_minutes, 30);
        assert_eq!(s.approvals, Approvals::default());
    }

    #[test]
    fn numbers_are_kept_in_range() {
        let mut s = Settings::default();
        s.agents.max_running = 0;
        s.agents.idle_minutes = 1;
        s.agents.model = Some("  ".into());
        let s = s.clamped();
        assert_eq!(s.agents.max_running, 1);
        assert_eq!(s.agents.idle_minutes, 5);
        let mut never = Settings::default();
        never.agents.idle_minutes = 0;
        assert_eq!(never.clamped().agents.idle_minutes, 0, "never stays never");
        assert_eq!(s.agents.model, None);
    }

    #[test]
    fn quiet_hours_run_over_midnight() {
        let q = QuietHours::default();
        assert!(q.contains(23 * 60));
        assert!(q.contains(0));
        assert!(q.contains(6 * 60 + 59));
        assert!(!q.contains(7 * 60));
        assert!(!q.contains(12 * 60));
        let day = QuietHours {
            from: 9 * 60,
            to: 17 * 60,
        };
        assert!(day.contains(12 * 60) && !day.contains(18 * 60));
    }

    #[test]
    fn clocks_read_and_write() {
        assert_eq!(clock(22 * 60), "22:00");
        assert_eq!(parse_clock("7:05"), Some(7 * 60 + 5));
        assert_eq!(parse_clock("24:00"), None);
        assert_eq!(parse_clock("nope"), None);
    }

    #[test]
    fn the_always_ask_line_names_what_is_on() {
        let mut a = AlwaysAsk::default();
        a.set(1, false);
        let line = a.instruction().unwrap();
        assert!(line.contains("git push") && !line.contains("deleting files"));
        for i in 0..5 {
            a.set(i, false);
        }
        assert_eq!(a.instruction(), None);
    }

    #[test]
    fn a_channel_inherits_unless_it_has_its_own() {
        let mut s = Settings::default();
        s.agents.model = Some("host-model".into());
        let mut c = crate::Channel {
            id: "c".into(),
            group_id: String::new(),
            name: "x".into(),
            folder: "/w".into(),
            home: false,
            session: None,
            emoji: String::new(),
            archived: false,
            model: None,
            effort: None,
            approvals: None,
            ..Default::default()
        };
        assert_eq!(s.for_channel(&c).model.as_deref(), Some("host-model"));
        c.model = Some("own".into());
        c.approvals = Some(Approvals {
            files: FileAccess::ReadOnly,
            ..Approvals::default()
        });
        let r = s.for_channel(&c);
        assert_eq!(r.model.as_deref(), Some("own"));
        assert_eq!(r.approvals.files, FileAccess::ReadOnly);
    }
}

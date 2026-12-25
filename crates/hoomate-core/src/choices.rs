//! The choices the Settings screens offer, the same on the Mac and the iPhone: idle
//! times, approvals, file access, and the reasoning efforts a model takes.

use hoomate_protocol::{AskMode, AskWhen, FileAccess, KeepChats, Missed, ModelChoice};

/// "When a task wants to run a command or change files", in the order the screens list it.
pub const ASK: [(AskWhen, &str); 4] = [
    (AskWhen::Always, "Ask every time"),
    (AskWhen::Once, "Ask once per task"),
    (AskWhen::Risky, "Ask only for risky steps"),
    (AskWhen::Never, "Don't ask"),
];

/// The line under the approvals choice: what the picked one does.
pub fn ask_help(ask: AskWhen) -> &'static str {
    match ask {
        AskWhen::Always => "Every command and file change waits for your yes.",
        AskWhen::Once => {
            "The first step that would ask waits for your yes; after one yes the task runs on. A change to hoocode's own settings still asks. Needs hoocode 1.0.14 or newer; older hoocode asks for risky steps."
        }
        AskWhen::Risky => "Safe steps run; risky ones wait for your yes.",
        AskWhen::Never => "Nothing waits for you. Changes to hoocode's own settings are blocked.",
    }
}

/// Where a Settings page shows: on both apps, or on the Mac only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    Both,
    Mac,
}

/// The Settings pages, in order: id, emoji, name and where each shows. The ids are the ones the
/// apps' UI tests use.
pub const SECTIONS: [(&str, &str, &str, Shows); 10] = [
    ("general", "⚙️", "General", Shows::Both),
    ("workstation", "🖥️", "Workstation", Shows::Both),
    ("permissions", "🔐", "Permissions", Shows::Both),
    ("channels", "🗂️", "Channels", Shows::Both),
    ("agents", "🤖", "Agents", Shows::Both),
    ("approvals", "🛡️", "Approvals", Shows::Both),
    ("notifications", "🔔", "Notifications", Shows::Both),
    ("appearance", "🎨", "Appearance", Shows::Both),
    ("keyboard", "⌨️", "Keyboard", Shows::Mac),
    ("about", "ℹ️", "About", Shows::Both),
];

/// The keyboard shortcuts of the desktop app, with their words: the macOS keys, the keys
/// elsewhere, and what they do.
pub const KEYS: [(&str, &str, &str); 17] = [
    (
        "⌘1 to ⌘5",
        "Ctrl 1 to Ctrl 5",
        "Home, Chat, Channels, Artefacts, Scheduled",
    ),
    ("⌘6", "Ctrl 6", "Now: what your agents do"),
    ("⌘K", "Ctrl K", "Ask, find or schedule"),
    ("⌘J", "Ctrl J", "Home, and back"),
    ("⌘N", "Ctrl N", "New chat"),
    ("⌘R", "Ctrl R", "Write to the open task or artefact"),
    ("⌘[", "Alt ←", "Back to the place before"),
    ("⌘]", "Alt →", "Forward again"),
    ("⌘.", "Ctrl .", "Focus on what is open, and back"),
    (
        "⌘+ ⌘−",
        "Ctrl + Ctrl −",
        "Larger or smaller text (an open picture: zoom it)",
    ),
    ("⌘0", "Ctrl 0", "Normal size (an open picture: fit it)"),
    ("⌘\\", "Ctrl \\", "Hide or show the sidebar"),
    ("⌘W", "Ctrl W", "Close the pane on the right"),
    ("⌘,", "Ctrl ,", "Settings"),
    ("1 2 3", "1 2 3", "Answer the open card"),
    ("← →", "← →", "The artefact or task before or after"),
    ("Esc", "Esc", "Out one step"),
];

/// What the apps show when they open: Settings › General.
pub const OPEN_TO: [&str; 5] = ["Home", "Chat", "Channels", "Artefacts", "Where you were"];

/// "Who decides", in the box's ＋ menu.
pub const WHO_DECIDES: [(AskMode, &str); 3] = [
    (AskMode::Auto, "Let the agent decide"),
    (AskMode::Answer, "Just answer"),
    (AskMode::Task, "Always start a task"),
];

/// "A chat archives itself after", in the order the screens list it.
pub const KEEP_CHATS: [(KeepChats, &str); 4] = [
    (KeepChats::Week, "A week"),
    (KeepChats::Month, "A month"),
    (KeepChats::ThreeMonths, "Three months"),
    (KeepChats::Never, "Never"),
];

pub fn keep_label(keep: KeepChats) -> &'static str {
    KEEP_CHATS
        .iter()
        .find(|(k, _)| *k == keep)
        .map_or("Never", |(_, w)| w)
}

/// "When the laptop was asleep at a schedule's time".
pub const MISSED: [(Missed, &str); 2] = [
    (Missed::Run, "Run it on wake"),
    (Missed::Skip, "Skip that run"),
];

/// "File access", in the order the screens list it.
pub const FILES: [(FileAccess, &str); 3] = [
    (FileAccess::ReadOnly, "Read only"),
    (FileAccess::ChannelFolder, "Channel folder only"),
    (FileAccess::Full, "Full access"),
];

/// "Close idle sessions after": minutes and words (0: never).
pub const IDLE: [(u32, &str); 4] = [
    (15, "15 min"),
    (30, "30 min"),
    (120, "2 hours"),
    (0, "Never"),
];

/// An effort's words: `medium` reads "Medium".
pub fn effort_label(e: &str) -> String {
    let mut c = e.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// The efforts to offer for `model`: its own, else the first listed model's, else the usual
/// three.
pub fn efforts_for(models: &[ModelChoice], model: Option<&str>) -> Vec<String> {
    let listed = model
        .and_then(|m| models.iter().find(|c| c.id == m))
        .or_else(|| models.first())
        .map(|m| m.efforts.clone())
        .unwrap_or_default();
    if listed.is_empty() {
        vec!["low".into(), "medium".into(), "high".into()]
    } else {
        listed
    }
}

/// The words for the model a setting names: "Host default" for none, the listed name, or the
/// id with "(not listed)" when hoocode no longer offers it.
pub fn model_label(models: &[ModelChoice], model: Option<&str>) -> String {
    match model {
        None => "Host default".into(),
        Some(id) => models
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| format!("{id} (not listed)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_are_unique_and_the_phone_skips_mac_pages() {
        let mut ids: Vec<&str> = SECTIONS.iter().map(|s| s.0).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), SECTIONS.len());
        let phone: Vec<&str> = SECTIONS
            .iter()
            .filter(|s| s.3 == Shows::Both)
            .map(|s| s.0)
            .collect();
        assert!(phone.contains(&"general") && !phone.contains(&"keyboard"));
        assert!(phone.contains(&"workstation"));
    }

    #[test]
    fn every_ask_and_file_choice_is_listed_once() {
        for a in [
            AskWhen::Always,
            AskWhen::Once,
            AskWhen::Risky,
            AskWhen::Never,
        ] {
            assert_eq!(ASK.iter().filter(|(x, _)| *x == a).count(), 1);
            assert!(!ask_help(a).is_empty());
        }
        for f in [
            FileAccess::ReadOnly,
            FileAccess::ChannelFolder,
            FileAccess::Full,
        ] {
            assert_eq!(FILES.iter().filter(|(x, _)| *x == f).count(), 1);
        }
        assert_eq!(ASK[1].1, "Ask once per task");
    }

    fn model(id: &str, efforts: &[&str]) -> ModelChoice {
        ModelChoice {
            id: id.into(),
            name: id.to_uppercase(),
            efforts: efforts.iter().map(|e| e.to_string()).collect(),
            default_effort: None,
        }
    }

    #[test]
    fn efforts_come_from_the_model_or_the_usual_three() {
        let models = [model("a", &["low", "high"]), model("b", &[])];
        assert_eq!(efforts_for(&models, Some("a")), ["low", "high"]);
        assert_eq!(efforts_for(&models, None), ["low", "high"], "first listed");
        assert_eq!(efforts_for(&models, Some("b")), ["low", "medium", "high"]);
        assert_eq!(efforts_for(&[], None), ["low", "medium", "high"]);
        assert_eq!(effort_label("medium"), "Medium");
    }

    #[test]
    fn a_model_reads_by_its_name() {
        let models = [model("a", &[])];
        assert_eq!(model_label(&models, None), "Host default");
        assert_eq!(model_label(&models, Some("a")), "A");
        assert_eq!(model_label(&models, Some("gone")), "gone (not listed)");
    }
}

//! The words both apps show for the same thing. The desktop draws them with GPUI and the iPhone
//! with SwiftUI (through `hoomate-ffi`), but they come from here, so the two never differ.

use hoomate_protocol::{Channel, Workstation};

/// "1 thing", "3 things".
pub fn count_of(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A channel as a line names it: "🌱 Garden plan", or a chat's name alone.
pub fn channel_name(c: &Channel) -> String {
    if c.chat {
        c.name.clone()
    } else {
        format!("{} {}", crate::Workspace::channel_emoji(c), c.name)
    }
}

/// The line under the workstation's name: "host 0.2.4, hoocode 1.0.14", either part left out
/// when the host has not said it, and "This laptop" when it said neither.
pub fn workstation_detail(w: &Workstation) -> String {
    let parts: Vec<String> = [("host", &w.host_version), ("hoocode", &w.hoocode_version)]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(name, v)| format!("{name} {v}"))
        .collect();
    if parts.is_empty() {
        "This laptop".into()
    } else {
        parts.join(", ")
    }
}

/// What the apps and the host say when they speak different protocol versions: no numbers, only
/// the advice to update the older one.
pub const VERSION_WORDS: &str =
    "This app and the host are different versions: update the older one.";

/// A schedule keeps words only.
pub const FILES_CANT_WAIT: &str =
    "Files can't be scheduled. Take the file off, or press the time's ✕ to send it now.";
/// What the box says while the laptop can't be reached.
pub const OFFLINE: &str = "Offline. What you type stays here until the laptop is back.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_has_no_emoji_and_a_channel_always_has_one() {
        let mut c = Channel {
            name: "Garden".into(),
            ..Default::default()
        };
        assert_eq!(channel_name(&c), "📁 Garden");
        c.emoji = "🌱".into();
        assert_eq!(channel_name(&c), "🌱 Garden");
        c.chat = true;
        assert_eq!(channel_name(&c), "Garden");
    }

    #[test]
    fn the_workstation_says_what_it_runs() {
        let mut w = Workstation {
            id: "w".into(),
            name: "Mac".into(),
            host_version: String::new(),
            hoocode_version: String::new(),
            hoocode_trouble: String::new(),
            mac: false,
            folders: Vec::new(),
        };
        assert_eq!(workstation_detail(&w), "This laptop");
        w.host_version = "0.2.4".into();
        w.hoocode_version = "1.0.14".into();
        assert_eq!(workstation_detail(&w), "host 0.2.4, hoocode 1.0.14");
        assert!(!VERSION_WORDS.chars().any(|c| c.is_ascii_digit()));
    }
}

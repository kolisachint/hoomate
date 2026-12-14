//! Phone alerts when a task starts waiting on you: a POST to ntfy, through `curl`, off the core
//! thread. Off until Settings > Notifications names an ntfy server and topic; none in quiet
//! hours (the host's local time).

use hoomate_protocol::PhoneAlerts;

pub trait Alerts: Send {
    /// A task waits on you. `settings` are the host's phone alert settings.
    fn needs_you(&self, settings: &PhoneAlerts, title: &str, question: &str);
}

/// No alerts.
pub struct Silent;

impl Alerts for Silent {
    fn needs_you(&self, _: &PhoneAlerts, _: &str, _: &str) {}
}

/// Alerts through the ntfy server and topic in Settings.
pub struct NtfyAlerts;

/// Minutes after midnight, here and now.
pub fn local_minute() -> u16 {
    let now = jiff::Zoned::now();
    (now.hour() as u16) * 60 + now.minute() as u16
}

/// Whether an alert goes out now.
pub fn should_send(settings: &PhoneAlerts, minute: u16) -> bool {
    settings.is_on() && !settings.quiet.is_some_and(|q| q.contains(minute))
}

impl Alerts for NtfyAlerts {
    fn needs_you(&self, settings: &PhoneAlerts, title: &str, question: &str) {
        if !should_send(settings, local_minute()) {
            return;
        }
        let url = format!(
            "{}/{}",
            settings.ntfy_server.trim().trim_end_matches('/'),
            settings.ntfy_topic.trim()
        );
        let (title, body) = (title.to_string(), question.to_string());
        std::thread::spawn(move || {
            // curl is on every Mac and on Arch; a failed alert only loses the alert.
            let _ = std::process::Command::new("curl")
                .args(["-fsS", "-m", "10", "-H"])
                .arg(format!("Title: {}", one_line(&title)))
                .args(["-H", "Tags: hourglass", "--data-binary"])
                .arg(body)
                .arg(url)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
    }
}

fn one_line(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoomate_protocol::QuietHours;

    #[test]
    fn alerts_need_a_topic_and_stay_quiet_at_night() {
        let mut s = PhoneAlerts::default();
        assert!(!should_send(&s, 12 * 60));
        s.ntfy_server = "https://ntfy.sh".into();
        s.ntfy_topic = "long-random".into();
        assert!(should_send(&s, 12 * 60));
        s.quiet = Some(QuietHours::default());
        assert!(!should_send(&s, 23 * 60));
        assert!(should_send(&s, 12 * 60));
    }
}

//! Phone alerts when a task starts waiting on you: a POST to ntfy, through `curl`, off the core
//! thread. Off unless `ntfy` is set in config.json.

use crate::config::Ntfy;

pub trait Alerts: Send {
    fn needs_you(&self, title: &str, question: &str);
}

/// No alerts.
pub struct Silent;

impl Alerts for Silent {
    fn needs_you(&self, _: &str, _: &str) {}
}

pub struct NtfyAlerts(pub Ntfy);

impl Alerts for NtfyAlerts {
    fn needs_you(&self, title: &str, question: &str) {
        let url = format!("{}/{}", self.0.server.trim_end_matches('/'), self.0.topic);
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

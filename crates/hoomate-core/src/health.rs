//! The host as the apps show it: whether it answers, and why not in words the person can act on.

use hoomate_protocol::Millis;
use serde::{Deserialize, Serialize};

use crate::Workspace;

/// How the background service of a machine stands. The `hoomate` program works it out and the
/// desktop app on the same machine shows it (one line of JSON between them).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    /// The host answers on this machine.
    pub running: bool,
    /// The service is set up: the system starts the host again.
    pub installed: bool,
    /// Why it isn't running, or what it waits for, in one sentence. Empty: all is well.
    pub why: String,
}

/// The host on the machine the app runs on, which that app looks after.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OwnHost {
    /// The app is starting it now.
    pub starting: bool,
    /// What came of the last start.
    pub report: Option<Report>,
}

/// The strip over the page while the host doesn't answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub words: String,
    /// "Try again" helps: the app can start the host itself.
    pub again: bool,
}

/// What an app says while it isn't connected. `own` is the host of the app's own machine; `None`
/// when it is another one, which the app can only wait for. `updating`: the host answers but is of
/// another version.
pub fn trouble(own: Option<&OwnHost>, updating: bool, mac: bool) -> Trouble {
    let wait = |words: &str| Trouble {
        words: words.into(),
        again: false,
    };
    let Some(own) = own else {
        return wait(crate::words::OFFLINE);
    };
    if updating {
        return wait("hoomate finishes its update when the running tasks are done.");
    }
    match &own.report {
        Some(r) if !own.starting && !r.running => Trouble {
            words: if r.why.is_empty() {
                "hoomate isn't running.".into()
            } else {
                r.why.clone()
            },
            again: true,
        },
        _ => wait(&format!("Starting hoomate on {}…", this_machine(mac))),
    }
}

/// The strip while the host answers, when hoocode can't work there: then nothing can be done.
pub fn hoocode_trouble(ws: &Workspace) -> Option<String> {
    let why = ws.workstation.as_ref()?.hoocode_trouble.trim();
    let why = why.trim_end_matches('.').to_string();
    if why.is_empty() || ws.away.is_some() {
        return None;
    }
    Some(format!("{why}."))
}

/// How the laptop, hoocode and the agents are, for Settings › Workstation: a name and a line each.
/// `own`: the background service, when it is this app's machine.
pub fn rows(ws: &Workspace, own: Option<&OwnHost>, now: Millis) -> Vec<(&'static str, String)> {
    let host = match (ws.away, own.and_then(|o| o.report.as_ref())) {
        (Some(at), _) if at > 0 => match crate::time::ago(at, now).as_str() {
            "now" => "Can't be reached".to_string(),
            ago => format!("Can't be reached, last heard {ago} ago"),
        },
        (Some(_), _) => "Can't be reached".into(),
        (None, Some(r)) if r.installed => "Running, and starts by itself".into(),
        (None, _) => "Running".into(),
    };
    let hoocode = match (&ws.workstation, hoocode_trouble(ws)) {
        (_, Some(why)) => why,
        (Some(w), None) if !w.hoocode_version.is_empty() => {
            format!("Ready, version {}", w.hoocode_version)
        }
        _ => "Not known yet".into(),
    };
    vec![
        ("hoomate", host),
        ("hoocode", hoocode),
        ("Agents", crate::live::agents(ws, now)),
    ]
}

/// "this Mac", or "this computer".
pub fn this_machine(mac: bool) -> &'static str {
    if mac { "this Mac" } else { "this computer" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_say_what_answers() {
        let mut ws = Workspace::default();
        ws.workstation = Some(hoomate_protocol::Workstation {
            id: "w".into(),
            name: "Mac".into(),
            host_version: "1".into(),
            hoocode_version: "1.0.29".into(),
            hoocode_trouble: String::new(),
            mac: false,
            folders: Vec::new(),
        });
        let lines = |ws: &Workspace| -> Vec<String> {
            rows(ws, None, 600_000)
                .into_iter()
                .map(|(_, l)| l)
                .collect()
        };
        assert_eq!(
            lines(&ws),
            ["Running", "Ready, version 1.0.29", "None working"]
        );
        ws.workstation.as_mut().unwrap().hoocode_trouble = "hoocode isn't installed".into();
        assert_eq!(hoocode_trouble(&ws).unwrap(), "hoocode isn't installed.");
        ws.away = Some(300_000);
        assert_eq!(hoocode_trouble(&ws), None);
        assert_eq!(lines(&ws)[0], "Can't be reached, last heard 5m ago");
    }

    #[test]
    fn another_machine_is_only_waited_for() {
        let t = trouble(None, false, true);
        assert_eq!(t.words, crate::words::OFFLINE);
        assert!(!t.again);
    }

    #[test]
    fn this_machine_says_why_and_offers_to_try_again() {
        let mut own = OwnHost::default();
        assert_eq!(
            trouble(Some(&own), false, true).words,
            "Starting hoomate on this Mac…"
        );
        own.report = Some(Report {
            why: "macOS didn't let hoomate run in the background.".into(),
            ..Default::default()
        });
        let t = trouble(Some(&own), false, true);
        assert!(t.again && t.words.starts_with("macOS didn't"));
        own.starting = true;
        assert!(!trouble(Some(&own), false, false).again);
        // It runs and the app connects in a moment.
        own.starting = false;
        own.report = Some(Report {
            running: true,
            ..Default::default()
        });
        assert!(!trouble(Some(&own), false, false).again);
        assert!(trouble(Some(&own), true, false).words.contains("update"));
    }
}

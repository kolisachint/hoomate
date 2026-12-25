//! What hoomate still needs from a system, in one list: the first setup, Settings › Permissions and
//! the warnings all show this one.
//!
//! Each system has its own needs. A Mac asks the person about folders, notifications and what runs
//! in the background. Linux asks nothing: there, only what is really missing shows. A phone can say
//! what the laptop needs, and only the person at the laptop can allow it.

use hoomate_protocol::Standing;

use crate::Workspace;
use crate::board::Choice;

/// What a need is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    /// hoomate starts by itself and stays (macOS: Background App Activity; Linux: lingering).
    Background,
    /// Notifications of the desktop app.
    Notifications,
    /// A place the agents work in, by its name.
    Folder(String),
    /// iPhone: the laptop is reached over the same Wi-Fi.
    LocalNetwork,
}

impl About {
    /// The same for one need from one day to the next: what "Skip" remembers.
    pub fn key(&self) -> String {
        match self {
            About::Background => "background".into(),
            About::Notifications => "notifications".into(),
            About::Folder(p) => hoomate_protocol::need_id(p),
            About::LocalNetwork => "local-network".into(),
        }
    }
}

/// What the one button of a need does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// Asks the system, which may ask the person.
    Allow,
    /// Opens the page of the system's settings: after a no, only the person changes it there.
    Settings,
    /// Looks again: the person has to change it outside hoomate.
    Check,
}

impl Fix {
    pub fn label(self) -> &'static str {
        match self {
            Fix::Allow => "Allow",
            Fix::Settings => "Open System Settings",
            Fix::Check => "Check again",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub about: About,
    pub name: String,
    /// What it is for, or what to do: one sentence.
    pub words: String,
    /// "Allowed", "Not allowed yet", "Off", "Allow again".
    pub stands: &'static str,
    pub allowed: bool,
    /// `None` when it is allowed, or when this app can't change it.
    pub fix: Option<Fix>,
    /// Without it, work waits or hoomate stops running: worth a line over the page.
    pub warns: Option<String>,
}

/// How the app's own machine stands, as its system told the app. `None`: it doesn't apply here, or
/// it is not known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machine {
    pub mac: bool,
    /// The host runs here, and this app looks after it.
    pub background: Option<Standing>,
    pub notifications: Option<Standing>,
}

fn stands(s: Standing) -> &'static str {
    match s {
        Standing::Allowed => "Allowed",
        Standing::NotAsked => "Not allowed yet",
        Standing::Refused => "Off",
        Standing::Lost => "Allow again",
    }
}

/// The desktop app's list.
pub fn desktop(ws: &Workspace, here: &Machine) -> Vec<Need> {
    let mut out = Vec::new();
    if let Some(s) = here.background {
        let allowed = s == Standing::Allowed;
        out.push(Need {
            about: About::Background,
            name: "Run in the background".into(),
            words: match (here.mac, allowed) {
                (_, true) => "hoomate starts by itself and keeps your agents running.".into(),
                (true, false) => {
                    "Turn on hoomate under App Background Activity. Without it, hoomate doesn't come \
                     back after a restart."
                        .into()
                }
                (false, false) => {
                    "Keeps your agents running after you sign out, and starts them when the computer \
                     does."
                        .into()
                }
            },
            stands: stands(s),
            allowed,
            fix: (!allowed).then_some(if here.mac { Fix::Settings } else { Fix::Allow }),
            warns: (!allowed).then(|| {
                if here.mac {
                    "hoomate won't come back after a restart: its background switch is off.".into()
                } else {
                    "hoomate stops when you sign out of this computer.".to_string()
                }
            }),
        });
    }
    if let Some(s) = here.notifications {
        let allowed = s == Standing::Allowed;
        out.push(Need {
            about: About::Notifications,
            name: "Notifications".into(),
            words: match (here.mac, s) {
                (_, Standing::Allowed) | (true, Standing::NotAsked) => {
                    "Tells you when a task needs you or may be stuck.".into()
                }
                (true, _) => {
                    "Turned off in System Settings, so hoomate can't tell you when a task needs you."
                        .into()
                }
                (false, _) => "This desktop shows no notifications, so look in hoomate itself.".into(),
            },
            stands: stands(s),
            allowed,
            fix: match (here.mac, s) {
                (_, Standing::Allowed) => None,
                (true, Standing::NotAsked) => Some(Fix::Allow),
                (true, _) => Some(Fix::Settings),
                (false, _) => Some(Fix::Check),
            },
            warns: None,
        });
    }
    out.extend(folders(ws));
    out
}

/// The phone's list: what the phone itself uses, then what the laptop needs. `same_network`: it is
/// paired with an address of the local network. `reached`: the laptop answers.
pub fn phone(ws: &Workspace, same_network: bool, reached: bool) -> Vec<Need> {
    let mut out = Vec::new();
    if same_network {
        out.push(Need {
            about: About::LocalNetwork,
            name: "Local Network".into(),
            words: if reached {
                "Reaches your laptop on the same Wi-Fi.".into()
            } else {
                "Your laptop doesn't answer. If you refused this, turn it on in Settings.".into()
            },
            // iOS doesn't tell an app how this one stands.
            stands: if reached { "Allowed" } else { "Not known" },
            allowed: reached,
            fix: (!reached).then_some(Fix::Settings),
            warns: None,
        });
    }
    out.extend(folders(ws));
    out
}

/// The places on the laptop. Only the app on the laptop has a button for them.
fn folders(ws: &Workspace) -> Vec<Need> {
    let Some(w) = &ws.workstation else {
        return Vec::new();
    };
    let ready = ws.at_laptop && ws.away.is_none();
    w.folders
        .iter()
        .map(|f| {
            let allowed = f.standing == Standing::Allowed;
            Need {
                about: About::Folder(f.place.clone()),
                name: f.place.clone(),
                words: match f.standing {
                    Standing::Allowed => "Your agents can work here.".into(),
                    _ if !ws.at_laptop => format!("Allow it in hoomate on {}.", w.name),
                    Standing::Refused if w.mac => {
                        "Turned off in System Settings. Work in this folder waits until it is on."
                            .into()
                    }
                    Standing::Refused => {
                        "The system refuses it. Let your user read and write there.".into()
                    }
                    Standing::Lost => "hoomate was updated, so your Mac may ask once more.".into(),
                    Standing::NotAsked => {
                        "Your agents work in this folder, so your Mac asks you first.".into()
                    }
                },
                stands: stands(f.standing),
                allowed,
                fix: (!allowed && ready).then_some(match f.standing {
                    Standing::Refused if w.mac => Fix::Settings,
                    Standing::Refused => Fix::Check,
                    _ => Fix::Allow,
                }),
                // Work that waits for it asks for itself, under Your turn.
                warns: (!allowed && !f.waits).then(|| {
                    if w.mac {
                        format!("{} has to let hoomate open {}.", w.name, f.place)
                    } else {
                        format!("hoomate can't open {}.", f.place)
                    }
                }),
            }
        })
        .collect()
}

/// The line over the page: the first need that stops something, unless the person skipped it.
pub fn warning<'a>(needs: &'a [Need], skipped: &[String]) -> Option<(&'a Need, &'a str)> {
    needs
        .iter()
        .filter(|n| !skipped.contains(&n.about.key()))
        .find_map(|n| Some((n, n.warns.as_deref()?)))
}

/// The option of a waiting task that opens System Settings; every other one is for the host.
pub const OPEN_SETTINGS: &str = "settings";

/// The buttons on work that waits for a folder. A phone has none.
pub fn folder_choices(ws: &Workspace, place: &str) -> Vec<Choice> {
    let choice = |id: &str, label: &str| Choice {
        id: id.into(),
        label: label.into(),
        detail: String::new(),
        suggested: false,
        danger: false,
    };
    let need = folders(ws)
        .into_iter()
        .find(|n| n.about == About::Folder(place.to_string()));
    match need.and_then(|n| n.fix) {
        None => Vec::new(),
        Some(Fix::Settings) => vec![
            choice(OPEN_SETTINGS, Fix::Settings.label()),
            choice("check", Fix::Check.label()),
        ],
        Some(f) => vec![choice("allow", f.label())],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoomate_protocol::{FolderNeed, Workstation};

    fn ws(mac: bool, standing: Standing) -> Workspace {
        let mut ws = Workspace::default();
        ws.at_laptop = true;
        ws.workstation = Some(Workstation {
            id: "w".into(),
            name: "MacBook".into(),
            host_version: "1".into(),
            hoocode_version: "1".into(),
            hoocode_trouble: String::new(),
            mac,
            folders: vec![FolderNeed {
                place: "Documents".into(),
                standing,
                waits: false,
            }],
        });
        ws
    }

    fn fixes(needs: &[Need]) -> Vec<Option<Fix>> {
        needs.iter().map(|n| n.fix).collect()
    }

    #[test]
    fn a_mac_asks_once_and_then_only_its_settings_help() {
        let here = |s| Machine {
            mac: true,
            background: Some(s),
            notifications: Some(s),
        };
        let list = |s| desktop(&ws(true, s), &here(s));
        assert_eq!(
            fixes(&list(Standing::NotAsked)),
            [Some(Fix::Settings), Some(Fix::Allow), Some(Fix::Allow)]
        );
        assert_eq!(
            fixes(&list(Standing::Refused)),
            [
                Some(Fix::Settings),
                Some(Fix::Settings),
                Some(Fix::Settings)
            ]
        );
        // What works is never asked for again.
        assert_eq!(fixes(&list(Standing::Allowed)), [None, None, None]);
        assert_eq!(warning(&list(Standing::Allowed), &[]), None);
        assert_eq!(list(Standing::Lost)[2].stands, "Allow again");
    }

    #[test]
    fn linux_hears_nothing_of_a_mac() {
        let here = Machine {
            mac: false,
            background: Some(Standing::NotAsked),
            notifications: Some(Standing::Refused),
        };
        let needs = desktop(&ws(false, Standing::Refused), &here);
        assert_eq!(
            fixes(&needs),
            [Some(Fix::Allow), Some(Fix::Check), Some(Fix::Check)]
        );
        for n in &needs {
            let all = format!("{} {} {:?}", n.name, n.words, n.warns);
            assert!(
                !all.contains("System Settings") && !all.contains("macOS"),
                "{all}"
            );
        }
        // Nothing the agents don't need is listed.
        assert!(desktop(&Workspace::default(), &Machine::default()).is_empty());
    }

    #[test]
    fn a_phone_says_what_the_laptop_needs_and_can_not_allow_it() {
        let mut ws = ws(true, Standing::NotAsked);
        ws.at_laptop = false;
        let needs = phone(&ws, false, true);
        assert_eq!(fixes(&needs), [None]);
        assert_eq!(needs[0].words, "Allow it in hoomate on MacBook.");
        assert!(folder_choices(&ws, "Documents").is_empty());
        // Only a phone on the same Wi-Fi uses the local network.
        assert_eq!(phone(&ws, true, false)[0].fix, Some(Fix::Settings));
        assert_eq!(phone(&ws, true, true)[0].fix, None);
    }

    #[test]
    fn a_skipped_need_warns_no_more_and_stays_in_the_list() {
        let here = Machine {
            mac: true,
            background: Some(Standing::Refused),
            notifications: None,
        };
        let needs = desktop(&ws(true, Standing::Refused), &here);
        let (first, _) = warning(&needs, &[]).unwrap();
        assert_eq!(first.about, About::Background);
        let (next, words) = warning(&needs, &["background".into()]).unwrap();
        assert_eq!(next.about, About::Folder("Documents".into()));
        assert_eq!(words, "MacBook has to let hoomate open Documents.");
        assert_eq!(needs.len(), 2);
    }

    #[test]
    fn waiting_work_has_the_buttons_that_help() {
        let labels = |ws: &Workspace| -> Vec<String> {
            folder_choices(ws, "Documents")
                .into_iter()
                .map(|c| c.label)
                .collect()
        };
        assert_eq!(labels(&ws(true, Standing::NotAsked)), ["Allow"]);
        assert_eq!(
            labels(&ws(true, Standing::Refused)),
            ["Open System Settings", "Check again"]
        );
        assert_eq!(labels(&ws(false, Standing::Refused)), ["Check again"]);
    }
}

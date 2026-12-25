//! What this machine's system lets hoomate do, and the buttons that change it. The list itself is
//! `hoomate_core::needs`, the same for the first setup, Settings › Permissions and the warnings.
//!
//! Looking never asks the person anything. Only [`fix`] can, and only a press of a button that
//! names the permission calls it. The folders are the host's to try, because it is the host's
//! program that opens them.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use hoomate_core::Workspace;
use hoomate_core::needs::{self, About, Fix, Machine, Need};
use hoomate_protocol::{ClientMessage, Standing};

struct State {
    machine: Machine,
    looking: bool,
    looked: Option<Instant>,
    /// The host runs here and is this app's to look after.
    own: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    machine: Machine {
        mac: cfg!(target_os = "macos"),
        background: None,
        notifications: None,
    },
    looking: false,
    looked: None,
    own: false,
});

/// How often the app looks again: a permission can be given or taken away while it runs.
const AGAIN: Duration = Duration::from_secs(5);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

/// How the machine stood at the last look.
pub fn machine() -> Machine {
    state().machine.clone()
}

/// Whether the host runs on this machine.
pub fn at_laptop() -> bool {
    state().own
}

/// The list, for a workspace of this app.
pub fn list(ws: &Workspace) -> Vec<Need> {
    needs::desktop(ws, &machine())
}

/// Looks again when the last look is old. `own`: the host runs here.
pub fn refresh(own: bool) {
    // A window test says nothing about the machine it runs on, and its answer would come at any time.
    if cfg!(test) {
        return;
    }
    let now = {
        let mut s = state();
        if s.own != own {
            s.own = own;
            s.looked = None;
        }
        !s.looking && s.looked.is_none_or(|at| at.elapsed() > AGAIN)
    };
    if now {
        look();
    }
}

fn look() {
    let own = {
        let mut s = state();
        s.looking = true;
        s.own
    };
    let spawned = std::thread::Builder::new()
        .name("hoomate-permissions".into())
        .spawn(move || {
            let background = if own { system::background() } else { None };
            let notifications = system::notifications();
            let mut s = state();
            s.machine.background = background;
            s.machine.notifications = notifications;
            s.looking = false;
            s.looked = Some(Instant::now());
        });
    if spawned.is_err() {
        state().looking = false;
    }
}

/// The person pressed the button of a need. What the host has to do comes back as a message for it.
pub fn fix(about: &About, fix: Fix) -> Option<ClientMessage> {
    match (about, fix) {
        (About::Folder(_), Fix::Settings) => {
            system::open_settings(about);
            None
        }
        (About::Folder(place), _) => Some(ClientMessage::AllowFolder {
            place: place.clone(),
        }),
        (_, Fix::Settings) => {
            system::open_settings(about);
            None
        }
        (_, Fix::Check) => {
            look();
            None
        }
        (_, Fix::Allow) => {
            let about = about.clone();
            let _ = std::thread::Builder::new()
                .name("hoomate-allow".into())
                .spawn(move || {
                    match about {
                        About::Background => system::stay(),
                        About::Notifications => system::ask_notifications(),
                        About::Folder(_) | About::LocalNetwork => {}
                    }
                    look();
                });
            None
        }
    }
}

/// Whether a notification may go out now. On a Mac the first one makes the system ask, so none
/// goes out before the person pressed Allow.
pub fn may_notify() -> bool {
    !cfg!(target_os = "macos") || machine().notifications != Some(Standing::NotAsked)
}

#[cfg(target_os = "macos")]
mod system {
    use std::ptr::NonNull;
    use std::sync::mpsc;
    use std::time::Duration;

    use block2::RcBlock;
    use hoomate_core::needs::About;
    use hoomate_protocol::Standing;
    use objc2::runtime::Bool;
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSBundle, NSError, NSString, NSURL};
    use objc2_service_management::{SMAppService, SMAppServiceStatus};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNAuthorizationStatus, UNNotificationSettings,
        UNUserNotificationCenter,
    };

    /// The system answers in a moment, or this build can't know.
    const ANSWER: Duration = Duration::from_secs(5);

    /// The switch under Login Items & Extensions, App Background Activity.
    pub fn background() -> Option<Standing> {
        let home = std::env::var_os("HOME")?;
        let file = std::path::Path::new(&home).join("Library/LaunchAgents/dev.hoomate.host.plist");
        if !file.is_file() {
            return None;
        }
        let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
        // SAFETY: it only reads how the service at a file URL stands.
        #[allow(unsafe_code)]
        let status = unsafe { SMAppService::statusForLegacyURL(&url) };
        match status {
            SMAppServiceStatus::Enabled => Some(Standing::Allowed),
            SMAppServiceStatus::RequiresApproval => Some(Standing::Refused),
            _ => None,
        }
    }

    /// The person changes that switch themselves.
    pub fn stay() {
        open_settings(&About::Background);
    }

    /// `None` outside an app: the system knows no notifications of a bare program, and asking it
    /// there ends the program.
    fn center() -> Option<objc2::rc::Retained<UNUserNotificationCenter>> {
        NSBundle::mainBundle().bundleIdentifier()?;
        Some(UNUserNotificationCenter::currentNotificationCenter())
    }

    pub fn notifications() -> Option<Standing> {
        let center = center()?;
        let (tx, rx) = mpsc::channel();
        let block = RcBlock::new(move |s: NonNull<UNNotificationSettings>| {
            // SAFETY: the system hands over valid settings for the length of this call.
            #[allow(unsafe_code)]
            let status = unsafe { s.as_ref() }.authorizationStatus();
            let _ = tx.send(status);
        });
        center.getNotificationSettingsWithCompletionHandler(&block);
        Some(match rx.recv_timeout(ANSWER).ok()? {
            UNAuthorizationStatus::NotDetermined => Standing::NotAsked,
            UNAuthorizationStatus::Denied => Standing::Refused,
            _ => Standing::Allowed,
        })
    }

    /// Shows the system's question and waits for the answer.
    pub fn ask_notifications() {
        let Some(center) = center() else { return };
        let (tx, rx) = mpsc::channel();
        let block = RcBlock::new(move |_: Bool, _: *mut NSError| {
            let _ = tx.send(());
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &block,
        );
        let _ = rx.recv_timeout(Duration::from_secs(120));
    }

    pub fn open_settings(about: &About) {
        let page = match about {
            About::Background => "com.apple.LoginItems-Settings.extension",
            About::Notifications => {
                "com.apple.Notifications-Settings.extension?id=dev.hoomate.desktop"
            }
            About::Folder(_) | About::LocalNetwork => {
                "com.apple.preference.security?Privacy_FilesAndFolders"
            }
        };
        let page = NSString::from_str(&format!("x-apple.systempreferences:{page}"));
        if let Some(url) = NSURL::URLWithString(&page) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    use std::process::{Command, Stdio};

    use hoomate_core::needs::About;
    use hoomate_protocol::Standing;

    fn loginctl(args: &[&str]) -> Option<String> {
        let out = Command::new("loginctl")
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// Whether the person's services stay after they sign out ("linger"). `None`: this system has
    /// no such switch.
    pub fn background() -> Option<Standing> {
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .ok()?;
        match loginctl(&["show-user", &user, "--property=Linger", "--value"])?.as_str() {
            "yes" => Some(Standing::Allowed),
            "no" => Some(Standing::NotAsked),
            _ => None,
        }
    }

    pub fn stay() {
        if loginctl(&["enable-linger"]).is_none() {
            eprintln!("hoomate-desktop: loginctl enable-linger was refused");
        }
    }

    /// Whether a program here shows notifications.
    pub fn notifications() -> Option<Standing> {
        Some(match notify_rust::get_capabilities() {
            Ok(_) => Standing::Allowed,
            Err(_) => Standing::Refused,
        })
    }

    pub fn ask_notifications() {}

    pub fn open_settings(_: &About) {}
}

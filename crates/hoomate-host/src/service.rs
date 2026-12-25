//! The host as a background service of this machine: a launchd agent on macOS, a systemd user
//! service on Linux. It comes back after a restart, a crash and an update, and nobody has to
//! keep a window open for it.
//!
//! The desktop app looks after it through `hoomate service start --json`: the program that runs
//! the host also sets it up, so the app needs no part of the host. What the system said is turned
//! into one plain sentence ([`Report::why`]).

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use hoomate_core::health::Report;

use crate::config::{Paths, write_atomic};

/// The launchd label, and the file's name in `~/Library/LaunchAgents`.
pub const LABEL: &str = "dev.hoomate.host";
/// The systemd unit's name.
pub const UNIT: &str = "hoomate.service";
/// Set for the host by the service: only then may it end itself to start again as a newer version
/// (see [`Newer`]), because something starts it again.
pub const UNDER_SERVICE: &str = "HOOMATE_SERVICE";

/// Whether hoomate is signed with a certificate, so that macOS knows it again after an update. An ad
/// hoc signature is another one in each version, and what the person allowed is tied to it.
pub fn keeps_approvals() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let out = Command::new("/usr/bin/codesign")
        .arg("-dv")
        .arg(exe)
        .stdin(Stdio::null())
        .output();
    out.is_ok_and(|o| certified(&String::from_utf8_lossy(&o.stderr)))
}

fn certified(codesign: &str) -> bool {
    codesign.contains("Signature size=") && !codesign.contains("Signature=adhoc")
}

/// How long the host may take to answer after it was started.
const ANSWERS_IN: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 12 });

/// The system that looks after services.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Launchd,
    Systemd,
}

impl System {
    pub fn here() -> System {
        if cfg!(target_os = "macos") {
            System::Launchd
        } else {
            System::Systemd
        }
    }
}

/// Runs a system command: whether it went well, and what it said. `None`: there is no such command.
pub type Run<'a> = &'a mut dyn FnMut(&str, &[&str]) -> Option<(bool, String)>;

/// [`Run`] for real.
pub fn command(name: &str, args: &[&str]) -> Option<(bool, String)> {
    let out = std::process::Command::new(name)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let mut said = String::from_utf8_lossy(&out.stdout).into_owned();
    said.push_str(&String::from_utf8_lossy(&out.stderr));
    Some((out.status.success(), said))
}

/// The service of one person on this machine.
pub struct Service {
    pub system: System,
    /// The person's home folder.
    pub home: PathBuf,
    /// The person's number, for launchd's domain.
    pub uid: String,
    /// The program the service runs.
    pub program: PathBuf,
    /// `HOOMATE_HOME`, when it is set: the service's host uses the same folder.
    pub hoomate_home: Option<PathBuf>,
}

impl Service {
    pub fn here() -> io::Result<Service> {
        let home = std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .ok_or_else(|| io::Error::other("HOME is not set"))?;
        let exe = std::env::current_exe()?;
        Ok(Service {
            system: System::here(),
            home: home.into(),
            uid: command("id", &["-u"])
                .map(|(_, s)| s.trim().to_string())
                .unwrap_or_default(),
            // Homebrew links the command into the app: the service names the app's own file, so
            // macOS files its permissions under hoomate.
            program: exe.canonicalize().unwrap_or(exe),
            hoomate_home: std::env::var_os("HOOMATE_HOME")
                .filter(|h| !h.is_empty())
                .map(PathBuf::from),
        })
    }

    /// Where the system reads the service from.
    pub fn file(&self) -> PathBuf {
        match self.system {
            System::Launchd => self
                .home
                .join("Library/LaunchAgents")
                .join(format!("{LABEL}.plist")),
            System::Systemd => self.home.join(".config/systemd/user").join(UNIT),
        }
    }

    /// Where the host's own lines go on macOS. systemd keeps them in its journal.
    pub fn log(&self) -> PathBuf {
        self.home.join("Library/Logs/hoomate-host.log")
    }

    /// Where agents find their tools: a service starts with nearly nothing in its PATH, and not
    /// with what the person's shell adds.
    fn path(&self) -> String {
        let home = self.home.display();
        format!(
            "{home}/.hoocode/bin:{home}/.local/bin:{home}/.cargo/bin:/opt/homebrew/bin:\
             /usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
        )
    }

    /// The text of [`Service::file`].
    pub fn text(&self) -> String {
        let program = self.program.to_string_lossy();
        let path = self.path();
        match self.system {
            System::Launchd => {
                let own_home = self.hoomate_home.as_ref().map_or_else(String::new, |h| {
                    format!(
                        "\n    <key>HOOMATE_HOME</key><string>{}</string>",
                        xml(&h.to_string_lossy())
                    )
                });
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- Written by hoomate, which keeps it current. -->
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key><array><string>{}</string><string>host</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardErrorPath</key><string>{}</string>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key><string>{}</string>
    <key>{UNDER_SERVICE}</key><string>1</string>{own_home}
  </dict>
</dict>
</plist>
"#,
                    xml(&program),
                    xml(&self.log().to_string_lossy()),
                    xml(&path),
                )
            }
            System::Systemd => {
                let own_home = self.hoomate_home.as_ref().map_or_else(String::new, |h| {
                    format!(
                        "Environment={}\n",
                        unit_word(&format!("HOOMATE_HOME={}", h.to_string_lossy()))
                    )
                });
                format!(
                    "# Written by hoomate, which keeps it current.\n\
                     [Unit]\n\
                     Description=hoomate host\n\
                     \n\
                     [Service]\n\
                     ExecStart={} host\n\
                     Environment={}\n\
                     Environment={UNDER_SERVICE}=1\n\
                     {own_home}\
                     Restart=always\n\
                     RestartSec=5\n\
                     \n\
                     [Install]\n\
                     WantedBy=default.target\n",
                    unit_word(&program),
                    unit_word(&format!("PATH={path}")),
                )
            }
        }
    }

    /// Whether the file is there and says what this version writes.
    pub fn is_current(&self) -> bool {
        std::fs::read_to_string(self.file()).is_ok_and(|now| now == self.text())
    }

    /// Why this program can't be the service's, in one sentence.
    fn no_home(&self) -> Option<&'static str> {
        let p = self.program.to_string_lossy();
        (self.system == System::Launchd
            && (p.contains("/AppTranslocation/") || p.starts_with("/Volumes/")))
        .then_some("Move hoomate to your Applications folder and open it from there. It can't stay on from where it is now.")
    }

    /// Writes the file when it is missing or old. A file somebody else wrote is kept beside the
    /// host's own, under `~/.hoomate`.
    fn write(&self, paths: &Paths) -> io::Result<bool> {
        let file = self.file();
        let now = std::fs::read_to_string(&file).ok();
        let text = self.text();
        if now.as_ref() == Some(&text) {
            return Ok(false);
        }
        if let Some(old) = now.filter(|o| !o.contains("Written by hoomate")) {
            std::fs::create_dir_all(&paths.home)?;
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            write_atomic(&paths.home.join(format!("{name}.before")), old.as_bytes())?;
        }
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if let (System::Launchd, Some(dir)) = (self.system, self.log().parent()) {
            std::fs::create_dir_all(dir)?;
        }
        write_atomic(&file, text.as_bytes())?;
        Ok(true)
    }

    /// Sets the service up when it isn't, and starts the host when it is down. A running host is
    /// left alone, unless its service changed and no task runs.
    pub fn start(&self, paths: &Paths, run: Run) -> Report {
        if let Some(why) = self.no_home() {
            return Report {
                running: answers(paths),
                installed: false,
                why: why.into(),
            };
        }
        let was_current = self.is_current();
        // A new file means a new start, which would end what runs. That can wait.
        if !was_current && any_answers(paths) && busy(paths) {
            return Report {
                running: true,
                installed: self.file().exists(),
                why: "hoomate finishes its update when the running tasks are done.".into(),
            };
        }
        let changed = match self.write(paths) {
            Ok(changed) => changed,
            Err(e) => {
                return Report {
                    running: answers(paths),
                    installed: false,
                    why: format!("hoomate could not be set to start by itself: {e}."),
                };
            }
        };
        let asked = match self.system {
            System::Launchd => self.launchd(changed, run),
            System::Systemd => self.systemd(changed, run),
        };
        if let Err(why) = asked {
            return Report {
                running: answers(paths),
                installed: false,
                why,
            };
        }
        let running = wait(paths);
        Report {
            running,
            installed: true,
            why: if running {
                String::new()
            } else {
                last_error(paths).unwrap_or_else(|| {
                    "hoomate was started on this computer, but it doesn't answer.".into()
                })
            },
        }
    }

    fn launchd(&self, changed: bool, run: Run) -> Result<(), String> {
        let domain = format!("gui/{}", self.uid);
        let target = format!("{domain}/{LABEL}");
        let file = self.file().to_string_lossy().into_owned();
        let missing = || "This Mac has no launchd to keep hoomate on.".to_string();
        let (loaded, said) = run("launchctl", &["print", &target]).ok_or_else(missing)?;
        if loaded && !changed {
            if !said.contains("state = running") {
                run("launchctl", &["kickstart", &target]);
            }
            return Ok(());
        }
        if loaded {
            run("launchctl", &["bootout", &target]);
        }
        // Right after a bootout launchd may still be busy with the old one.
        let mut said = String::new();
        for _ in 0..5 {
            let (done, words) =
                run("launchctl", &["bootstrap", &domain, &file]).ok_or_else(missing)?;
            if done {
                return Ok(());
            }
            said = words;
            std::thread::sleep(Duration::from_millis(500));
        }
        eprintln!("hoomate service: launchctl bootstrap: {}", said.trim());
        Err("macOS didn't let hoomate run in the background.".into())
    }

    fn systemd(&self, changed: bool, run: Run) -> Result<(), String> {
        let missing = || {
            "This Linux has no user services (systemd), so hoomate can't stay on by itself here."
                .to_string()
        };
        if changed {
            let (done, said) =
                run("systemctl", &["--user", "daemon-reload"]).ok_or_else(missing)?;
            if !done {
                eprintln!("hoomate service: systemctl: {}", said.trim());
                return Err(missing());
            }
        }
        let was_on = run("systemctl", &["--user", "is-active", "--quiet", UNIT])
            .ok_or_else(missing)?
            .0;
        let (done, said) =
            run("systemctl", &["--user", "enable", "--now", UNIT]).ok_or_else(missing)?;
        if !done {
            eprintln!("hoomate service: systemctl: {}", said.trim());
            return Err("This Linux didn't let hoomate run in the background.".into());
        }
        if changed && was_on {
            run("systemctl", &["--user", "restart", UNIT]);
        }
        Ok(())
    }

    /// How it stands, with nothing changed.
    pub fn status(&self, paths: &Paths) -> Report {
        let running = any_answers(paths);
        Report {
            running,
            installed: self.file().exists(),
            why: if running {
                String::new()
            } else {
                last_error(paths).unwrap_or_else(|| "hoomate isn't running.".into())
            },
        }
    }

    /// Stops the host and takes the service away. What hoomate keeps stays.
    pub fn remove(&self, run: Run) -> io::Result<()> {
        match self.system {
            System::Launchd => {
                run(
                    "launchctl",
                    &["bootout", &format!("gui/{}/{LABEL}", self.uid)],
                );
            }
            System::Systemd => {
                run("systemctl", &["--user", "disable", "--now", UNIT]);
            }
        }
        match std::fs::remove_file(self.file()) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A word in a unit file: quoted, with systemd's own signs doubled.
fn unit_word(s: &str) -> String {
    let s = s
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!("\"{s}\"")
}

/// Whether a host answers on this machine.
fn answers(paths: &Paths) -> bool {
    paths
        .load_config()
        .is_ok_and(|cfg| reaches(&cfg.on_this_machine()))
}

/// The same, or an older one that answers only on the address for the other devices.
fn any_answers(paths: &Paths) -> bool {
    answers(paths) || paths.load_config().is_ok_and(|cfg| reaches(&cfg.listen))
}

fn reaches(addr: &str) -> bool {
    addr.parse().is_ok_and(|addr| {
        std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_ok()
    })
}

fn wait(paths: &Paths) -> bool {
    let start = Instant::now();
    loop {
        if answers(paths) {
            return true;
        }
        if start.elapsed() > ANSWERS_IN {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Whether a task runs or waits for an answer: both end with the host. Read from what the host
/// saved, because a host of another version may not answer this one.
fn busy(paths: &Paths) -> bool {
    let Some(state) = std::fs::read(paths.state())
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
    else {
        return false;
    };
    let tasks = state["snapshot"]["tasks"]
        .as_array()
        .or(state["tasks"].as_array());
    tasks.is_some_and(|all| {
        all.iter().any(|t| match t["state"].as_str() {
            Some("working") => !t["queued"].as_bool().unwrap_or_default(),
            Some("needs_you") => !t["ask"].is_null(),
            _ => false,
        })
    })
}

/// What the host said when it could not start (see [`note_error`]).
fn last_error(paths: &Paths) -> Option<String> {
    let said = std::fs::read_to_string(paths.last_error()).ok()?;
    let said = said.trim();
    (!said.is_empty()).then(|| said.to_string())
}

/// Keeps why the host could not start, for the app to show; `None` once it runs.
pub fn note_error(paths: &Paths, why: Option<&str>) {
    let _ = match why {
        Some(why) => std::fs::write(paths.last_error(), why),
        None => std::fs::remove_file(paths.last_error()),
    };
}

/// Sees when an update put a newer program in this one's place.
pub struct Newer {
    file: PathBuf,
    /// The program that runs now.
    ours: Option<Stamp>,
    /// What was there at the last look: a program still being copied changes between two looks.
    seen: Option<Stamp>,
}

type Stamp = (u64, std::time::SystemTime);

impl Newer {
    pub fn of(file: PathBuf) -> Newer {
        let ours = stamp(&file);
        Newer {
            seen: ours,
            ours,
            file,
        }
    }

    /// Whether a whole, different program is there now. Call it now and then.
    pub fn is_there(&mut self) -> bool {
        let now = stamp(&self.file);
        let same = now == self.seen;
        self.seen = now;
        same && now.is_some() && now != self.ours
    }
}

fn stamp(file: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(file).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// The one host of a `~/.hoomate`: two would write over each other's state. The lock goes with the
/// process, also when it is killed.
pub fn only_one(paths: &Paths) -> io::Result<std::fs::File> {
    std::fs::create_dir_all(&paths.home)?;
    let file = std::fs::File::create(paths.home.join("host.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err(io::Error::other("hoomate is already running here"))
        }
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Lab {
        dir: PathBuf,
        service: Service,
        paths: Paths,
        /// A host that answers on this machine.
        _host: Option<std::net::TcpListener>,
    }

    impl Lab {
        fn new(name: &str, system: System, host: bool) -> Lab {
            let dir =
                std::env::temp_dir().join(format!("hoomate-service-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join(".hoomate")).unwrap();
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let paths = Paths::at(dir.join(".hoomate"));
            // The laptop's address for other devices is not there: this machine needs none.
            std::fs::write(
                paths.config(),
                format!(r#"{{"listen": "100.64.0.1:{port}"}}"#),
            )
            .unwrap();
            Lab {
                service: Service {
                    system,
                    home: dir.clone(),
                    uid: "501".into(),
                    program: "/Applications/Hoomate.app/Contents/MacOS/hoomate".into(),
                    hoomate_home: None,
                },
                paths,
                dir,
                _host: host.then_some(listener),
            }
        }

        fn start(&self, loaded: bool, works: bool) -> (Report, Vec<String>) {
            let mut ran = Vec::new();
            let report = self.service.start(&self.paths, &mut |name, args| {
                ran.push(format!("{name} {}", args.join(" ")));
                Some(match args {
                    ["print", _] | ["--user", "is-active", ..] => {
                        (loaded, "state = running".to_string())
                    }
                    ["bootstrap", ..] | ["--user", "enable", ..] => (works, "5: I/O error".into()),
                    _ => (true, String::new()),
                })
            });
            (report, ran)
        }

        fn task(&self, state: &str) {
            let text = format!(r#"{{"snapshot": {{"tasks": [{{"state": "{state}"}}]}}}}"#);
            std::fs::write(self.paths.state(), text).unwrap();
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_first_start_writes_the_service_and_a_second_one_leaves_it_alone() {
        let lab = Lab::new("first", System::Launchd, true);
        let (report, ran) = lab.start(false, true);
        assert_eq!((report.running, report.why.as_str()), (true, ""));
        assert!(
            ran.iter()
                .any(|r| r.starts_with("launchctl bootstrap gui/501 "))
        );
        assert!(lab.service.is_current());
        let (_, ran) = lab.start(true, true);
        assert_eq!(ran, ["launchctl print gui/501/dev.hoomate.host"]);
    }

    #[test]
    fn a_changed_service_waits_for_the_tasks_and_keeps_the_old_file() {
        let lab = Lab::new("changed", System::Launchd, true);
        std::fs::create_dir_all(lab.service.file().parent().unwrap()).unwrap();
        std::fs::write(lab.service.file(), "by hand").unwrap();
        for state in ["working", "needs_you"] {
            lab.task(state);
            let text = std::fs::read_to_string(lab.paths.state()).unwrap();
            // A question that waits goes with the host too.
            let text = text.replace("}]", r#", "ask": {}}]"#);
            std::fs::write(lab.paths.state(), text).unwrap();
            let (report, ran) = lab.start(true, true);
            assert!(report.why.contains("when the running tasks are done"));
            assert!(ran.is_empty(), "{ran:?}");
        }
        lab.task("done");
        let (report, ran) = lab.start(true, true);
        assert_eq!(report.why, "");
        assert!(ran.iter().any(|r| r.contains("bootout")));
        let kept = lab.paths.home.join("dev.hoomate.host.plist.before");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), "by hand");
    }

    #[test]
    fn it_says_why_it_can_not() {
        let lab = Lab::new("refused", System::Launchd, false);
        let (report, _) = lab.start(false, false);
        assert!(!report.running && !report.installed);
        assert_eq!(
            report.why,
            "macOS didn't let hoomate run in the background."
        );

        let lab = Lab::new("linux", System::Systemd, false);
        let report = lab.service.start(&lab.paths, &mut |_, _| None);
        assert!(report.why.contains("no user services"), "{}", report.why);

        // Opened from the disk image: a service there is gone after the next restart.
        let mut lab = Lab::new("image", System::Launchd, false);
        lab.service.program = "/Volumes/Hoomate/Hoomate.app/Contents/MacOS/hoomate".into();
        let (report, ran) = lab.start(false, true);
        assert!(report.why.contains("Applications folder"));
        assert!(ran.is_empty() && !lab.service.file().exists());
    }

    #[test]
    fn a_linux_service_starts_again_after_a_change() {
        let lab = Lab::new("unit", System::Systemd, true);
        let (_, ran) = lab.start(true, true);
        assert_eq!(
            ran.last().unwrap(),
            "systemctl --user restart hoomate.service"
        );
        let text = lab.service.text();
        assert!(text.contains("Restart=always"));
        assert!(text.contains("/.hoocode/bin:"));
    }

    #[test]
    fn the_files_take_any_folder_name() {
        let mut lab = Lab::new("names", System::Launchd, false);
        lab.service.program = "/Apps & <more>/100% \"x\"/hoomate".into();
        assert!(lab.service.text().contains("/Apps &amp; &lt;more&gt;/100%"));
        lab.service.system = System::Systemd;
        assert!(
            lab.service
                .text()
                .contains(r#"ExecStart="/Apps & <more>/100%% \"x\"/hoomate" host"#)
        );
    }

    #[test]
    fn a_newer_program_counts_once_it_is_whole() {
        let lab = Lab::new("newer", System::Systemd, false);
        let file = lab.dir.join("hoomate");
        std::fs::write(&file, "one").unwrap();
        let mut newer = Newer::of(file.clone());
        assert!(!newer.is_there());
        std::fs::remove_file(&file).unwrap();
        assert!(!newer.is_there() && !newer.is_there());
        std::fs::write(&file, "half").unwrap();
        assert!(!newer.is_there());
        std::fs::write(&file, "whole two").unwrap();
        assert!(!newer.is_there());
        assert!(newer.is_there());
    }

    #[test]
    fn only_a_certificate_keeps_what_was_allowed() {
        let ad_hoc = "Identifier=dev.hoomate.host\nSignature=adhoc\nTeamIdentifier=not set\n";
        assert!(!certified(ad_hoc));
        assert!(!certified("code object is not signed at all"));
        assert!(certified(
            "Identifier=x\nSignature size=4797\nTeamIdentifier=not set\n"
        ));
    }

    #[test]
    fn only_one_host_runs_in_a_folder() {
        let lab = Lab::new("one", System::Systemd, false);
        let first = only_one(&lab.paths).unwrap();
        assert!(only_one(&lab.paths).is_err());
        drop(first);
        assert!(only_one(&lab.paths).is_ok());
    }
}

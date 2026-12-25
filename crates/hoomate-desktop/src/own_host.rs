//! The host on this machine, which this app looks after: it sets the background service up and
//! starts it when it is down, through the `hoomate` program beside the app. The window only looks
//! at what came of it ([`look`]). Closing the app leaves the host running.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use hoomate_core::health::{OwnHost, Report};

struct State {
    host: OwnHost,
    /// When the last start ended.
    ended: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    host: OwnHost {
        starting: false,
        report: None,
    },
    ended: None,
});

/// How long the app waits before it tries by itself again, after a start that failed. One that ran
/// and went away starts at once.
const AGAIN: Duration = Duration::from_secs(30);
const AT_ONCE: Duration = Duration::from_secs(3);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn look() -> OwnHost {
    state().host.clone()
}

/// The same, or `None` when this app looks after no host: it is paired with another machine.
pub fn watched() -> Option<OwnHost> {
    let s = state();
    (s.host != OwnHost::default()).then(|| s.host.clone())
}

/// Sets the service up and starts the host, in the background. A host that runs is left alone.
pub fn start() {
    {
        let mut s = state();
        if s.host.starting {
            return;
        }
        s.host.starting = true;
    }
    let spawned = std::thread::Builder::new()
        .name("hoomate-own-host".into())
        .spawn(|| {
            let report = ask();
            let mut s = state();
            s.host = OwnHost {
                starting: false,
                report: Some(report),
            };
            s.ended = Some(Instant::now());
        });
    if spawned.is_err() {
        state().host.starting = false;
    }
}

/// [`start`], unless one just ended: for a host that went away while the app is open.
pub fn start_again() {
    let due = {
        let s = state();
        let ran = s.host.report.as_ref().is_some_and(|r| r.running);
        let wait = if ran { AT_ONCE } else { AGAIN };
        s.ended.is_none_or(|at| at.elapsed() > wait)
    };
    if due {
        start();
    }
}

fn ask() -> Report {
    let failed = |why: String| Report {
        why,
        ..Default::default()
    };
    let Some(program) = program() else {
        return failed(
            "A part of hoomate is missing on this computer. Install hoomate again.".into(),
        );
    };
    let out = Command::new(program)
        .args(["service", "start", "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output();
    match out {
        Ok(out) => serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
            failed("hoomate couldn't be started on this computer. Install hoomate again.".into())
        }),
        Err(e) => failed(format!(
            "hoomate couldn't be started on this computer: {e}."
        )),
    }
}

/// The `hoomate` program: beside this one, in the app and in the Linux archive alike.
fn program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    Some(exe.with_file_name("hoomate")).filter(|p| p.is_file())
}
